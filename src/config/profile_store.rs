//! 校準設定檔 JSON 讀寫工具（與既有 profiles/default.json 格式完全相容）。

use std::fs;
use std::path::{Path, PathBuf};

use crate::models::CalibrationProfile;

/// 預設校準設定檔路徑。
pub fn default_profile_path() -> PathBuf {
    PathBuf::from("profiles").join("default.json")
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
    let text = fs::read_to_string(target).ok()?;
    let mut profile: CalibrationProfile = serde_json::from_str(&text).ok()?;
    profile.detect_hz = profile.detect_hz.clamp(0.5, 10.0);
    Some(profile)
}
