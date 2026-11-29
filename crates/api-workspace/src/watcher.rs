use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::path::Path;
use tokio::sync::mpsc::{self, UnboundedReceiver};

/// Watches a workspace directory recursively and signals changes over an async channel.
pub struct FolderWatcher {
    _watcher: RecommendedWatcher,
}

impl FolderWatcher {
    pub fn start(folder: &Path) -> Result<(Self, UnboundedReceiver<()>), notify::Error> {
        let (tx, rx) = mpsc::unbounded_channel();
        let mut watcher = notify::recommended_watcher(move |res: Result<Event, notify::Error>| {
            if let Ok(event) = res {
                let relevant = matches!(
                    event.kind,
                    EventKind::Create(_) | EventKind::Modify(_) | EventKind::Remove(_)
                ) && event.paths.iter().any(|p| {
                    let s = p.to_string_lossy();
                    !s.contains("/.git/") && !s.contains("\\.git\\") && !s.ends_with(".tmp")
                });
                if relevant {
                    let _ = tx.send(());
                }
            }
        })?;
        watcher.watch(folder, RecursiveMode::Recursive)?;
        Ok((Self { _watcher: watcher }, rx))
    }
}
