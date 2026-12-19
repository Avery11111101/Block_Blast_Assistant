//! macOS 螢幕錄製與輔助使用權限檢查與請求工具。

/// macOS 所需系統權限狀態。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MacPermissionStatus {
    pub screen_recording: bool,
    pub accessibility: bool,
}

impl MacPermissionStatus {
    /// 是否已取得全部必要權限。
    pub fn all_granted(self) -> bool {
        self.screen_recording && self.accessibility
    }
}

/// 檢查目前是否已取得 macOS 螢幕錄製與輔助使用權限（不會主動彈出系統視窗）。
#[cfg(target_os = "macos")]
pub fn check_mac_permissions() -> MacPermissionStatus {
    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGPreflightScreenCaptureAccess() -> bool;
    }

    #[link(name = "ApplicationServices", kind = "framework")]
    extern "C" {
        fn AXIsProcessTrusted() -> bool;
    }

    let screen_recording = unsafe { CGPreflightScreenCaptureAccess() };
    let accessibility = unsafe { AXIsProcessTrusted() };
    MacPermissionStatus {
        screen_recording,
        accessibility,
    }
}

#[cfg(not(target_os = "macos"))]
pub fn check_mac_permissions() -> MacPermissionStatus {
    MacPermissionStatus {
        screen_recording: true,
        accessibility: true,
    }
}

/// 主動請求 macOS 螢幕錄製權限。
#[cfg(target_os = "macos")]
pub fn request_screen_recording_permission() -> bool {
    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGRequestScreenCaptureAccess() -> bool;
    }

    unsafe { CGRequestScreenCaptureAccess() }
}

#[cfg(not(target_os = "macos"))]
pub fn request_screen_recording_permission() -> bool {
    true
}

/// 主動彈出 macOS 輔助使用權限提示視窗。
#[cfg(target_os = "macos")]
pub fn request_accessibility_permission() -> bool {
    use std::ffi::c_void;
    use std::ptr::null;

    #[link(name = "ApplicationServices", kind = "framework")]
    extern "C" {
        static kAXTrustedCheckOptionPrompt: *const c_void;
        fn AXIsProcessTrustedWithOptions(options: *const c_void) -> bool;
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        static kCFBooleanTrue: *const c_void;
        static kCFTypeDictionaryKeyCallBacks: u8;
        static kCFTypeDictionaryValueCallBacks: u8;
        fn CFDictionaryCreate(
            allocator: *const c_void,
            keys: *const *const c_void,
            values: *const *const c_void,
            num_values: isize,
            key_callbacks: *const c_void,
            value_callbacks: *const c_void,
        ) -> *const c_void;
        fn CFRelease(cf: *const c_void);
    }

    unsafe {
        let keys = [kAXTrustedCheckOptionPrompt];
        let values = [kCFBooleanTrue];
        let dict = CFDictionaryCreate(
            null(),
            keys.as_ptr(),
            values.as_ptr(),
            1,
            &kCFTypeDictionaryKeyCallBacks as *const u8 as *const c_void,
            &kCFTypeDictionaryValueCallBacks as *const u8 as *const c_void,
        );
        let trusted = AXIsProcessTrustedWithOptions(dict);
        if !dict.is_null() {
            CFRelease(dict);
        }
        trusted
    }
}

#[cfg(not(target_os = "macos"))]
pub fn request_accessibility_permission() -> bool {
    true
}

/// 開啟 macOS「系統設定 → 隱私權與安全性 → 螢幕錄製」。
#[cfg(target_os = "macos")]
pub fn open_screen_recording_settings() {
    let _ = std::process::Command::new("open")
        .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture")
        .spawn();
}

#[cfg(not(target_os = "macos"))]
pub fn open_screen_recording_settings() {}

/// 開啟 macOS「系統設定 → 隱私權與安全性 → 輔助使用」。
#[cfg(target_os = "macos")]
pub fn open_accessibility_settings() {
    let _ = std::process::Command::new("open")
        .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility")
        .spawn();
}

#[cfg(not(target_os = "macos"))]
pub fn open_accessibility_settings() {}
