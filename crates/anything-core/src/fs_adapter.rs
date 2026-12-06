use std::fs;
use std::path::{Path, PathBuf};

use crate::CoreError;

/// Cross-platform filesystem adapter handling safe storage directories and disk checks.
pub struct FileSystemAdapter;

impl FileSystemAdapter {
    pub fn default_download_dir() -> PathBuf {
        if let Some(user_profile) = std::env::var_os("USERPROFILE") {
            return PathBuf::from(user_profile).join("Downloads").join("Anything");
        }
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home).join("Downloads").join("Anything");
        }
        std::env::temp_dir().join("AnythingDownloads")
    }

    pub fn default_data_dir() -> PathBuf {
        if let Some(app_data) = std::env::var_os("APPDATA") {
            return PathBuf::from(app_data).join("Anything");
        }
        if let Some(xdg) = std::env::var_os("XDG_DATA_HOME") {
            return PathBuf::from(xdg).join("anything");
        }
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home).join(".local").join("share").join("anything");
        }
        std::env::temp_dir().join("AnythingData")
    }

    pub fn ensure_writable_dir(path: &Path) -> Result<u64, CoreError> {
        fs::create_dir_all(path)?;
        let avail = fs2::available_space(path)?;
        Ok(avail)
    }
}
