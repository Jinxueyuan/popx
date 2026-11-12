use std::path::PathBuf;

/// %APPDATA%/popx
pub fn config_dir() -> PathBuf {
    dirs::config_dir().expect("no config dir").join("popx")
}
/// %APPDATA%/popx/config.json
pub fn config_file() -> PathBuf {
    config_dir().join("config.json")
}
/// %LOCALAPPDATA%/popx/logs
pub fn log_dir() -> PathBuf {
    dirs::data_local_dir()
        .expect("no local data dir")
        .join("popx")
        .join("logs")
}
/// %APPDATA%/popx/extensions（M5 扩展系统使用）
#[allow(dead_code)]
pub fn extensions_dir() -> PathBuf {
    config_dir().join("extensions")
}
