use api_core::storage::{AppConfig, HistoryEntry, HistoryStore};
use gpui_kit::{App, Global};
use std::path::PathBuf;

/// Application-wide configuration and history service persisted off the UI thread.
pub struct AppServices {
    pub config: AppConfig,
    pub history_store: HistoryStore,
    pub history: Vec<HistoryEntry>,
}

impl Global for AppServices {}

impl AppServices {
    pub fn load_default() -> Self {
        let config = AppConfig::load();
        let history_store = HistoryStore::new(HistoryStore::default_path());
        let history = history_store.load_recent(200);
        Self {
            config,
            history_store,
            history,
        }
    }

    pub fn persist_config(&self, cx: &App) {
        let config = self.config.clone();
        cx.background_executor()
            .spawn(async move {
                config.save();
            })
            .detach();
    }

    pub fn update_config(&mut self, cx: &App, mutate: impl FnOnce(&mut AppConfig)) {
        mutate(&mut self.config);
        self.persist_config(cx);
    }

    pub fn record_history(&mut self, entry: HistoryEntry, cx: &App) {
        self.history.insert(0, entry.clone());
        if self.history.len() > 200 {
            self.history.truncate(200);
        }
        let store = self.history_store.clone();
        cx.background_executor()
            .spawn(async move {
                let _ = store.append(&entry);
            })
            .detach();
    }

    pub fn set_last_opened_folder(&mut self, folder: Option<PathBuf>, cx: &App) {
        self.update_config(cx, |cfg| {
            cfg.last_opened_folder = folder;
        });
    }
}
