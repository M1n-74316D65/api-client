use anyhow::{Context, Result, bail};
use git2::{
    DiffFormat, DiffOptions, IndexAddOption, Repository, Signature, Status, StatusOptions,
    build::CheckoutBuilder,
};
use std::path::{Path, PathBuf};

/// Wrapper around a libgit2 repository for workspace status, staging, commits, diffs, and branches.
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

#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitFileChange {
    pub path: PathBuf,
    pub status: FileStatus,
    pub is_staged: bool,
}

impl GitFileChange {
    pub fn new(path: PathBuf, status: FileStatus, is_staged: bool) -> Self {
        Self {
            path,
            status,
            is_staged,
        }
    }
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
                changes.push(GitFileChange::new(
                    path.clone(),
                    Self::map_index_status(status),
                    true,
                ));
            }

            if status.intersects(
                Status::WT_NEW
                    | Status::WT_MODIFIED
                    | Status::WT_DELETED
                    | Status::WT_RENAMED
                    | Status::WT_TYPECHANGE,
            ) {
                changes.push(GitFileChange::new(
                    path,
                    Self::map_wt_status(status),
                    false,
                ));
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

    /// Generate a unified Git patch string for `path` (staged index vs HEAD, or workdir vs index).
    pub fn unified_diff(&self, path: &Path, staged: bool) -> Result<String> {
        let path_str = path.to_str().context("Invalid non-UTF8 path")?;
        let mut opts = DiffOptions::new();
        opts.pathspec(path_str)
            .include_untracked(true)
            .recurse_untracked_dirs(true)
            .show_untracked_content(true);

        let diff = if staged {
            let head_tree = self
                .repo
                .head()
                .ok()
                .and_then(|h| h.peel_to_tree().ok());
            self.repo
                .diff_tree_to_index(head_tree.as_ref(), None, Some(&mut opts))?
        } else {
            self.repo.diff_index_to_workdir(None, Some(&mut opts))?
        };

        let mut out = String::new();
        diff.print(DiffFormat::Patch, |_delta, _hunk, line| {
            let origin = line.origin();
            if matches!(origin, '+' | '-' | ' ') {
                out.push(origin);
            }
            if let Ok(text) = std::str::from_utf8(line.content()) {
                out.push_str(text);
            }
            true
        })?;

        Ok(out)
    }

    /// Discard working-tree changes for `path` (restores from index/HEAD, or deletes untracked file).
    pub fn discard_file(&self, path: &Path) -> Result<()> {
        let workdir = self
            .repo
            .workdir()
            .context("Bare repository is not supported")?;
        let status = self.repo.status_file(path).unwrap_or(Status::empty());

        if status.contains(Status::WT_NEW) {
            let abs = workdir.join(path);
            if abs.exists() {
                std::fs::remove_file(&abs)
                    .with_context(|| format!("Failed to remove untracked {}", abs.display()))?;
            }
            return Ok(());
        }

        let path_str = path.to_str().context("Invalid non-UTF8 path")?;
        let mut checkout = CheckoutBuilder::new();
        checkout.path(path_str).force().remove_untracked(true);
        self.repo.checkout_index(None, Some(&mut checkout))?;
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

    pub fn list_branches(&self) -> Result<Vec<String>> {
        let mut names = Vec::new();
        for branch in self.repo.branches(Some(git2::BranchType::Local))? {
            let (b, _) = branch?;
            if let Some(name) = b.name()? {
                names.push(name.to_string());
            }
        }
        names.sort();
        Ok(names)
    }

    pub fn checkout_branch(&self, name: &str) -> Result<()> {
        let refname = format!("refs/heads/{name}");
        let obj = self.repo.revparse_single(&refname)?;
        self.repo.checkout_tree(&obj, None)?;
        self.repo.set_head(&refname)?;
        Ok(())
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
    fn git_unified_diff_discard_and_branch_switch() {
        let (dir, git) = init_test_repo();
        let file_a = dir.path().join("req.json");
        std::fs::write(&file_a, "{\n  \"v\": 1\n}\n").unwrap();
        git.stage_all().unwrap();
        git.commit("Initial commit").unwrap();

        // Modify file and inspect unified diff
        std::fs::write(&file_a, "{\n  \"v\": 2\n}\n").unwrap();
        let patch = git.unified_diff(Path::new("req.json"), false).unwrap();
        assert!(patch.contains("@@"));
        assert!(patch.contains("-\"v\": 1") || patch.contains("-  \"v\": 1"));
        assert!(patch.contains("+  \"v\": 2"));

        // Stage and inspect staged diff
        git.stage_file(Path::new("req.json")).unwrap();
        let staged_patch = git.unified_diff(Path::new("req.json"), true).unwrap();
        assert!(staged_patch.contains("+  \"v\": 2"));
        git.unstage_file(Path::new("req.json")).unwrap();

        // Discard restores initial content
        git.discard_file(Path::new("req.json")).unwrap();
        assert_eq!(
            std::fs::read_to_string(&file_a).unwrap(),
            "{\n  \"v\": 1\n}\n"
        );

        // Create and switch branch
        let head_commit = git.repo.head().unwrap().peel_to_commit().unwrap();
        git.repo.branch("feature", &head_commit, false).unwrap();
        assert_eq!(
            git.list_branches().unwrap(),
            vec!["feature".to_string(), "main".to_string()]
        );
        git.checkout_branch("feature").unwrap();
        assert_eq!(git.get_current_branch().unwrap(), "feature");
    }
}
