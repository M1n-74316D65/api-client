use anyhow::{Context, Result, bail};
use git2::{IndexAddOption, Repository, Signature, Status, StatusOptions};
use std::path::{Path, PathBuf};

/// Wrapper around a libgit2 repository for workspace status, staging, and commits.
pub struct GitService {
    repo: Repository,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileStatus {
    New,
    Modified,
    Deleted,
    Renamed,
    Typechange,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitFileChange {
    pub path: PathBuf,
    pub status: FileStatus,
    pub is_staged: bool,
}

impl GitService {
    pub fn new(path: &Path) -> Result<Self> {
        let repo = Repository::discover(path).context("Failed to open git repository")?;
        Ok(Self { repo })
    }

    pub fn get_status(&self) -> Result<Vec<GitFileChange>> {
        let mut changes = Vec::new();
        let mut opts = StatusOptions::new();
        opts.include_untracked(true).recurse_untracked_dirs(true);

        let statuses = self.repo.statuses(Some(&mut opts))?;

        for entry in statuses.iter() {
            let path = PathBuf::from(entry.path().unwrap_or(""));
            let status = entry.status();

            if status.intersects(
                Status::INDEX_NEW
                    | Status::INDEX_MODIFIED
                    | Status::INDEX_DELETED
                    | Status::INDEX_RENAMED
                    | Status::INDEX_TYPECHANGE,
            ) {
                changes.push(GitFileChange {
                    path: path.clone(),
                    status: Self::map_index_status(status),
                    is_staged: true,
                });
            }

            if status.intersects(
                Status::WT_NEW
                    | Status::WT_MODIFIED
                    | Status::WT_DELETED
                    | Status::WT_RENAMED
                    | Status::WT_TYPECHANGE,
            ) {
                changes.push(GitFileChange {
                    path,
                    status: Self::map_wt_status(status),
                    is_staged: false,
                });
            }
        }

        changes.sort_by(|a, b| {
            a.path
                .cmp(&b.path)
                .then_with(|| b.is_staged.cmp(&a.is_staged))
        });
        Ok(changes)
    }

    fn map_index_status(status: Status) -> FileStatus {
        if status.contains(Status::INDEX_NEW) {
            FileStatus::New
        } else if status.contains(Status::INDEX_MODIFIED) {
            FileStatus::Modified
        } else if status.contains(Status::INDEX_DELETED) {
            FileStatus::Deleted
        } else if status.contains(Status::INDEX_RENAMED) {
            FileStatus::Renamed
        } else if status.contains(Status::INDEX_TYPECHANGE) {
            FileStatus::Typechange
        } else {
            FileStatus::Unknown
        }
    }

    fn map_wt_status(status: Status) -> FileStatus {
        if status.contains(Status::WT_NEW) {
            FileStatus::New
        } else if status.contains(Status::WT_MODIFIED) {
            FileStatus::Modified
        } else if status.contains(Status::WT_DELETED) {
            FileStatus::Deleted
        } else if status.contains(Status::WT_RENAMED) {
            FileStatus::Renamed
        } else if status.contains(Status::WT_TYPECHANGE) {
            FileStatus::Typechange
        } else {
            FileStatus::Unknown
        }
    }

    pub fn stage_file(&self, path: &Path) -> Result<()> {
        let workdir = self
            .repo
            .workdir()
            .context("Bare repository is not supported")?;
        let mut index = self.repo.index()?;

        if workdir.join(path).exists() {
            index.add_path(path)?;
        } else {
            index.remove_path(path)?;
        }
        index.write()?;
        Ok(())
    }

    pub fn stage_all(&self) -> Result<()> {
        let mut index = self.repo.index()?;
        index.add_all(["*"], IndexAddOption::DEFAULT, None)?;
        index.update_all(["*"], None)?;
        index.write()?;
        Ok(())
    }

    pub fn unstage_file(&self, path: &Path) -> Result<()> {
        if let Ok(head) = self.repo.head()
            && let Ok(commit) = head.peel_to_commit()
        {
            let path_str = path.to_str().context("Invalid path")?;
            self.repo
                .reset_default(Some(commit.as_object()), [path_str])?;
            return Ok(());
        }

        // Unborn HEAD: remove entry directly from index.
        let mut index = self.repo.index()?;
        index.remove_path(path)?;
        index.write()?;
        Ok(())
    }

    pub fn unstage_all(&self) -> Result<()> {
        if let Ok(head) = self.repo.head()
            && let Ok(commit) = head.peel_to_commit()
        {
            self.repo.reset_default(Some(commit.as_object()), ["*"])?;
            return Ok(());
        }

        let mut index = self.repo.index()?;
        index.clear()?;
        index.write()?;
        Ok(())
    }

    pub fn commit(&self, message: &str) -> Result<()> {
        let trimmed = message.trim();
        if trimmed.is_empty() {
            bail!("Commit message cannot be empty");
        }

        let has_staged = self.get_status()?.iter().any(|c| c.is_staged);
        if !has_staged {
            bail!("No staged changes to commit");
        }

        let mut index = self.repo.index()?;
        let oid = index.write_tree()?;
        let tree = self.repo.find_tree(oid)?;

        let signature = self
            .repo
            .signature()
            .or_else(|_| Signature::now("API Client", "api-client@local"))?;

        let parent_commit = self
            .repo
            .head()
            .ok()
            .and_then(|head| head.peel_to_commit().ok());

        let parents: Vec<&git2::Commit<'_>> = parent_commit.iter().collect();

        self.repo.commit(
            Some("HEAD"),
            &signature,
            &signature,
            trimmed,
            &tree,
            &parents,
        )?;

        Ok(())
    }

    pub fn get_current_branch(&self) -> Result<String> {
        if let Ok(head) = self.repo.head() {
            return Ok(head.shorthand().unwrap_or("HEAD").to_string());
        }

        if let Ok(head_ref) = self.repo.find_reference("HEAD")
            && let Ok(Some(target)) = head_ref.symbolic_target()
        {
            let branch = target.strip_prefix("refs/heads/").unwrap_or(target);
            return Ok(format!("{branch} (unborn)"));
        }

        Ok("HEAD".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use git2::RepositoryInitOptions;

    fn init_test_repo() -> (tempfile::TempDir, GitService) {
        let dir = tempfile::tempdir().expect("temp dir");
        let mut opts = RepositoryInitOptions::new();
        opts.initial_head("main");
        let repo = Repository::init_opts(dir.path(), &opts).expect("init repo");
        {
            let mut cfg = repo.config().expect("config");
            cfg.set_str("user.name", "Test User").expect("set name");
            cfg.set_str("user.email", "test@example.com")
                .expect("set email");
        }
        let service = GitService::new(dir.path()).expect("git service");
        (dir, service)
    }

    #[test]
    fn git_lifecycle_unborn_stage_unstage_commit_and_delete() {
        let (dir, git) = init_test_repo();
        assert_eq!(git.get_current_branch().unwrap(), "main (unborn)");

        let file_a = dir.path().join("hello.json");
        std::fs::write(&file_a, "{}").unwrap();

        let changes = git.get_status().unwrap();
        assert_eq!(changes.len(), 1);
        assert!(!changes[0].is_staged);
        assert_eq!(changes[0].status, FileStatus::New);

        git.stage_file(Path::new("hello.json")).unwrap();
        let changes = git.get_status().unwrap();
        assert_eq!(changes.len(), 1);
        assert!(changes[0].is_staged);

        // Unstage on unborn HEAD
        git.unstage_file(Path::new("hello.json")).unwrap();
        let changes = git.get_status().unwrap();
        assert_eq!(changes.len(), 1);
        assert!(!changes[0].is_staged);

        // Re-stage and make initial commit
        git.stage_all().unwrap();
        git.commit("Initial commit").unwrap();
        assert_eq!(git.get_current_branch().unwrap(), "main");
        assert!(git.get_status().unwrap().is_empty());

        // Modify and delete lifecycle
        std::fs::remove_file(&file_a).unwrap();
        let changes = git.get_status().unwrap();
        assert_eq!(changes[0].status, FileStatus::Deleted);
        assert!(!changes[0].is_staged);

        git.stage_file(Path::new("hello.json")).unwrap();
        let changes = git.get_status().unwrap();
        assert!(changes[0].is_staged);
        assert_eq!(changes[0].status, FileStatus::Deleted);

        git.unstage_file(Path::new("hello.json")).unwrap();
        let changes = git.get_status().unwrap();
        assert!(!changes[0].is_staged);
    }
}
