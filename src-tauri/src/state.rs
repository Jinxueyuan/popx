use crate::config::Config;
use parking_lot::RwLock;
use std::path::PathBuf;

pub struct AppState {
    pub config: RwLock<std::sync::Arc<Config>>,
    pub config_path: PathBuf,
    /// 预留：后续里程碑（欢迎引导）使用
    #[allow(dead_code)]
    pub first_run: bool,
}

impl AppState {
    pub fn config(&self) -> std::sync::Arc<Config> {
        self.config.read().clone()
    }
}
