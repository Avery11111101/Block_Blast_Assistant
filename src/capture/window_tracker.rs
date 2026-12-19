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

#[cfg(target_os = "macos")]
pub fn list_visible_windows() -> Vec<WindowInfo> {
    use std::ffi::{c_char, c_void, CStr, CString};
    use std::ptr::null;

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct CGPoint {
        x: f64,
        y: f64,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct CGSize {
        width: f64,
        height: f64,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct CGRect {
        origin: CGPoint,
        size: CGSize,
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFRelease(cf: *const c_void);
        fn CFArrayGetCount(the_array: *const c_void) -> isize;
        fn CFArrayGetValueAtIndex(the_array: *const c_void, idx: isize) -> *const c_void;
        fn CFDictionaryGetValue(the_dict: *const c_void, key: *const c_void) -> *const c_void;
        fn CFStringCreateWithCString(
            alloc: *const c_void,
            c_str: *const c_char,
            encoding: u32,
        ) -> *const c_void;
        fn CFStringGetCString(
            the_string: *const c_void,
            buffer: *mut c_char,
            buffer_size: isize,
            encoding: u32,
        ) -> u8;
        fn CFNumberGetValue(
            number: *const c_void,
            the_type: isize,
            value_ptr: *mut c_void,
        ) -> u8;
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGWindowListCopyWindowInfo(option: u32, relative_to_window: u32) -> *const c_void;
        fn CGRectMakeWithDictionaryRepresentation(
            dict: *const c_void,
            rect: *mut CGRect,
        ) -> bool;
    }

    const UTF8: u32 = 0x0800_0100;
    const CF_NUMBER_SINT32: isize = 3;
    const CF_NUMBER_SINT64: isize = 4;
    const K_CG_WINDOW_LIST_ON_SCREEN_ONLY: u32 = 1 << 0;
    const K_CG_WINDOW_LIST_EXCLUDE_DESKTOP: u32 = 1 << 4;

    unsafe fn cfstr(s: &str) -> *const c_void {
        let c = CString::new(s).unwrap_or_default();
        CFStringCreateWithCString(null(), c.as_ptr(), UTF8)
    }

    unsafe fn read_cf_string(val: *const c_void) -> Option<String> {
        if val.is_null() {
            return None;
        }
        let mut buf = [0i8; 512];
        if CFStringGetCString(val, buf.as_mut_ptr(), buf.len() as isize, UTF8) != 0 {
            let s = CStr::from_ptr(buf.as_ptr()).to_string_lossy().trim().to_string();
            if !s.is_empty() {
                return Some(s);
            }
        }
        None
    }

    unsafe {
        let arr = CGWindowListCopyWindowInfo(
            K_CG_WINDOW_LIST_ON_SCREEN_ONLY | K_CG_WINDOW_LIST_EXCLUDE_DESKTOP,
            0,
        );
        if arr.is_null() {
            return Vec::new();
        }

        let k_owner = cfstr("kCGWindowOwnerName");
        let k_name = cfstr("kCGWindowName");
        let k_bounds = cfstr("kCGWindowBounds");
        let k_layer = cfstr("kCGWindowLayer");
        let k_num = cfstr("kCGWindowNumber");

        let count = CFArrayGetCount(arr);
        let mut results = Vec::new();

        for i in 0..count {
            let dict = CFArrayGetValueAtIndex(arr, i);
            if dict.is_null() {
                continue;
            }

            let mut layer: i32 = 0;
            let layer_ref = CFDictionaryGetValue(dict, k_layer);
            if !layer_ref.is_null() {
                CFNumberGetValue(
                    layer_ref,
                    CF_NUMBER_SINT32,
                    &mut layer as *mut i32 as *mut c_void,
                );
            }
            if layer != 0 {
                continue;
            }

            let mut rect = CGRect::default();
            let bounds_ref = CFDictionaryGetValue(dict, k_bounds);
            if bounds_ref.is_null() || !CGRectMakeWithDictionaryRepresentation(bounds_ref, &mut rect)
            {
                continue;
            }
            let w = rect.size.width.round() as i32;
            let h = rect.size.height.round() as i32;
            if w < 120 || h < 120 {
                continue;
            }

            let owner = read_cf_string(CFDictionaryGetValue(dict, k_owner));
            let name = read_cf_string(CFDictionaryGetValue(dict, k_name));
            let title = match (owner, name) {
                (Some(o), Some(n)) if o != n => format!("{o} - {n}"),
                (Some(o), _) => o,
                (None, Some(n)) => n,
                (None, None) => continue,
            };

            let mut win_id: i64 = 0;
            let num_ref = CFDictionaryGetValue(dict, k_num);
            if !num_ref.is_null() {
                CFNumberGetValue(
                    num_ref,
                    CF_NUMBER_SINT64,
                    &mut win_id as *mut i64 as *mut c_void,
                );
            }

            results.push(WindowInfo {
                hwnd: win_id.max(0) as usize,
                title,
                region: Region::new(rect.origin.x.round() as i32, rect.origin.y.round() as i32, w, h),
            });
        }

        for k in [k_owner, k_name, k_bounds, k_layer, k_num] {
            if !k.is_null() {
                CFRelease(k);
            }
        }
        CFRelease(arr);

        results.sort_by(|a, b| a.title.to_lowercase().cmp(&b.title.to_lowercase()));
        results
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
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
