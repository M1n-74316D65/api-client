use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// Thread-safe dirty signal flipped by `notify` without waking GPUI local executors from OS threads.
#[derive(Clone, Debug)]
pub struct WatchSignal {
    dirty: Arc<AtomicBool>,
}

impl WatchSignal {
    pub fn take_dirty(&self) -> bool {
        self.dirty.swap(false, Ordering::AcqRel)
    }
}

/// Watches a workspace directory recursively and records filesystem changes.
pub struct FolderWatcher {
    _watcher: RecommendedWatcher,
    signal: WatchSignal,
}

impl FolderWatcher {
    pub fn start(folder: &Path) -> Result<(Self, WatchSignal), notify::Error> {
        let dirty = Arc::new(AtomicBool::new(false));
        let dirty_ref = dirty.clone();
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
                    dirty_ref.store(true, Ordering::Release);
                }
            }
        })?;
        watcher.watch(folder, RecursiveMode::Recursive)?;
        let signal = WatchSignal { dirty };
        Ok((
            Self {
                _watcher: watcher,
                signal: signal.clone(),
            },
            signal,
        ))
    }

    pub fn signal(&self) -> &WatchSignal {
        &self.signal
    }
}
