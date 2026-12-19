//! 校準設定檔 JSON 讀寫工具（與既有 profiles/default.json 格式完全相容）。

use std::fs;
use std::path::{Path, PathBuf};

use crate::models::CalibrationProfile;

/// 取得可寫入的應用程式資料根目錄。
///
/// macOS 上從 `.app` Bundle 或唯讀 DMG 啟動時，目前工作目錄通常為 `/` 或唯讀路徑，
/// 直接寫入相對路徑 `profiles/` 會觸發 `os error 30 (Read-only file system)`，
/// 因此於 macOS 改存至 `~/Library/Application Support/BlockBlastAssistant`。
pub fn app_data_dir() -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home)
                .join("Library")
                .join("Application Support")
                .join("BlockBlastAssistant");
        }
        return std::env::temp_dir().join("BlockBlastAssistant");
    }

    #[cfg(not(target_os = "macos"))]
    {
        PathBuf::from(".")
    }
}

/// 取得設定檔與內部紀錄所屬的 `profiles` 目錄。
pub fn app_profiles_dir() -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        app_data_dir().join("profiles")
    }

    #[cfg(not(target_os = "macos"))]
    {
        PathBuf::from("profiles")
    }
}

/// 取得使用者容易存取的報告匯出目錄（macOS 優先使用 `~/Downloads`，失敗時退回 `~/Library/Logs/BlockBlastAssistant`）。
pub fn writable_export_dir() -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        if let Some(home) = std::env::var_os("HOME") {
            let downloads = PathBuf::from(&home).join("Downloads");
            if downloads.is_dir() {
                return downloads;
            }
            return PathBuf::from(home)
                .join("Library")
                .join("Logs")
                .join("BlockBlastAssistant");
        }
        return std::env::temp_dir().join("BlockBlastAssistant");
    }

    #[cfg(not(target_os = "macos"))]
    {
        app_profiles_dir()
    }
}

/// 預設校準設定檔路徑。
pub fn default_profile_path() -> PathBuf {
    app_profiles_dir().join("default.json")
}

/// 儲存校準設定至 JSON 檔案。
pub fn save_profile(profile: &CalibrationProfile, path: Option<&Path>) -> Result<(), String> {
    let target = path
        .map(PathBuf::from)
        .unwrap_or_else(default_profile_path);
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("建立設定目錄失敗：{e}"))?;
    }
    let json = serde_json::to_string_pretty(profile)
        .map_err(|e| format!("序列化校準設定失敗：{e}"))?;
    fs::write(&target, json).map_err(|e| format!("寫入設定檔失敗：{e}"))
}

/// 載入校準設定；若檔案不存在或格式損毀則回傳 None。
pub fn load_profile(path: Option<&Path>) -> Option<CalibrationProfile> {
    let target = path
        .map(PathBuf::from)
        .unwrap_or_else(default_profile_path);
    let text = match fs::read_to_string(&target) {
        Ok(s) => s,
        Err(_) if path.is_none() => {
            let legacy = PathBuf::from("profiles").join("default.json");
            fs::read_to_string(legacy).ok()?
        }
        Err(_) => return None,
    };
    let mut profile: CalibrationProfile = serde_json::from_str(&text).ok()?;
    profile.detect_hz = profile.detect_hz.clamp(0.5, 10.0);
    Some(profile)
}
