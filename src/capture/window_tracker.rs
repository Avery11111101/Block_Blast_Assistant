//! Windows 視窗枚舉與位置追蹤（支援 scrcpy、手機投影與模擬器）。

use crate::models::Region;

/// 可見視窗的標題與螢幕座標資訊。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowInfo {
    pub hwnd: usize,
    pub title: String,
    pub region: Region,
}

/// 列出目前畫面上可見、非最小化且具標題的視窗。
#[cfg(windows)]
pub fn list_visible_windows() -> Vec<WindowInfo> {
    use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM, RECT};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowRect, GetWindowTextLengthW, GetWindowTextW, IsIconic, IsWindowVisible,
    };

    unsafe extern "system" fn enum_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        if IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 {
            return 1;
        }
        let len = GetWindowTextLengthW(hwnd);
        if len <= 0 {
            return 1;
        }
        let mut buf = vec![0u16; (len + 1) as usize];
        let written = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
        if written <= 0 {
            return 1;
        }
        let title = String::from_utf16_lossy(&buf[..written as usize])
            .trim()
            .to_string();
        if title.is_empty() {
            return 1;
        }

        let mut rect = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        if GetWindowRect(hwnd, &mut rect) == 0 {
            return 1;
        }
        let w = rect.right - rect.left;
        let h = rect.bottom - rect.top;
        if w < 120 || h < 120 {
            return 1;
        }

        let results = &mut *(lparam as *mut Vec<WindowInfo>);
        results.push(WindowInfo {
            hwnd: hwnd as usize,
            title,
            region: Region::new(rect.left, rect.top, w, h),
        });
        1
    }

    let mut results: Vec<WindowInfo> = Vec::new();
    unsafe {
        EnumWindows(Some(enum_cb), &mut results as *mut Vec<WindowInfo> as LPARAM);
    }
    results.sort_by(|a, b| a.title.to_lowercase().cmp(&b.title.to_lowercase()));
    results
}

#[cfg(not(windows))]
pub fn list_visible_windows() -> Vec<WindowInfo> {
    Vec::new()
}

/// 依標題完整或子字串查找可見視窗。
pub fn find_window_by_title(title_keyword: &str) -> Option<WindowInfo> {
    if title_keyword.is_empty() {
        return None;
    }
    let windows = list_visible_windows();
    let keyword_lower = title_keyword.to_lowercase();
    // 優先精準匹配
    if let Some(exact) = windows
        .iter()
        .find(|w| w.title.to_lowercase() == keyword_lower)
    {
        return Some(exact.clone());
    }
    // 次優先子字串匹配
    windows
        .into_iter()
        .find(|w| w.title.to_lowercase().contains(&keyword_lower))
}
