//! 跨平台滑鼠事件合成驅動器（macOS `CGEvent` / Windows `SetCursorPos` + `mouse_event`）。

/// 跨平台滑鼠事件控制介面。
pub struct MouseDriver {
    #[cfg(target_os = "macos")]
    source: *const std::ffi::c_void,
}

#[cfg(target_os = "macos")]
#[repr(C)]
#[derive(Clone, Copy)]
struct CGPoint {
    x: f64,
    y: f64,
}

#[cfg(target_os = "macos")]
#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFRelease(cf: *const std::ffi::c_void);
}

#[cfg(target_os = "macos")]
#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGEventSourceCreate(state_id: u32) -> *const std::ffi::c_void;
    fn CGEventCreateMouseEvent(
        source: *const std::ffi::c_void,
        mouse_type: u32,
        mouse_cursor_position: CGPoint,
        mouse_button: u32,
    ) -> *const std::ffi::c_void;
    fn CGEventSetIntegerValueField(event: *const std::ffi::c_void, field: u32, value: i64);
    fn CGEventPost(tap: u32, event: *const std::ffi::c_void);
    fn CGWarpMouseCursorPosition(new_cursor_position: CGPoint) -> i32;
}

#[cfg(target_os = "macos")]
impl MouseDriver {
    const K_CG_EVENT_SOURCE_STATE_HID: u32 = 1;
    const K_CG_HID_EVENT_TAP: u32 = 0;
    const K_CG_EVENT_LEFT_MOUSE_DOWN: u32 = 1;
    const K_CG_EVENT_LEFT_MOUSE_UP: u32 = 2;
    const K_CG_EVENT_MOUSE_MOVED: u32 = 5;
    const K_CG_EVENT_LEFT_MOUSE_DRAGGED: u32 = 6;
    const K_CG_MOUSE_BUTTON_LEFT: u32 = 0;
    const K_CG_MOUSE_EVENT_CLICK_STATE: u32 = 1;
    const K_CG_MOUSE_EVENT_DELTA_X: u32 = 4;
    const K_CG_MOUSE_EVENT_DELTA_Y: u32 = 5;

    pub fn new() -> Result<Self, String> {
        let source = unsafe { CGEventSourceCreate(Self::K_CG_EVENT_SOURCE_STATE_HID) };
        if source.is_null() {
            return Err("無法建立 macOS 滑鼠事件來源，請確認「輔助使用」權限已開啟".to_string());
        }
        Ok(Self { source })
    }

    fn post(&self, event_type: u32, x: f64, y: f64, dx: i64, dy: i64, click_state: i64) {
        unsafe {
            let ev = CGEventCreateMouseEvent(
                self.source,
                event_type,
                CGPoint { x, y },
                Self::K_CG_MOUSE_BUTTON_LEFT,
            );
            if !ev.is_null() {
                if click_state > 0 {
                    CGEventSetIntegerValueField(ev, Self::K_CG_MOUSE_EVENT_CLICK_STATE, click_state);
                }
                if dx != 0 || dy != 0 {
                    CGEventSetIntegerValueField(ev, Self::K_CG_MOUSE_EVENT_DELTA_X, dx);
                    CGEventSetIntegerValueField(ev, Self::K_CG_MOUSE_EVENT_DELTA_Y, dy);
                }
                CGEventPost(Self::K_CG_HID_EVENT_TAP, ev);
                CFRelease(ev);
            }
        }
    }

    pub fn warp_and_move(&self, x: f64, y: f64) {
        unsafe {
            let _ = CGWarpMouseCursorPosition(CGPoint { x, y });
        }
        self.post(Self::K_CG_EVENT_MOUSE_MOVED, x, y, 0, 0, 0);
    }

    pub fn left_down(&self, x: f64, y: f64) {
        self.post(Self::K_CG_EVENT_LEFT_MOUSE_DOWN, x, y, 0, 0, 1);
    }

    pub fn left_drag(&self, x: f64, y: f64, dx: i64, dy: i64) {
        self.post(Self::K_CG_EVENT_LEFT_MOUSE_DRAGGED, x, y, dx, dy, 1);
    }

    pub fn left_up(&self, x: f64, y: f64) {
        self.post(Self::K_CG_EVENT_LEFT_MOUSE_UP, x, y, 0, 0, 1);
    }
}

#[cfg(target_os = "macos")]
impl Drop for MouseDriver {
    fn drop(&mut self) {
        if !self.source.is_null() {
            unsafe {
                CFRelease(self.source);
            }
        }
    }
}

#[cfg(windows)]
impl MouseDriver {
    pub fn new() -> Result<Self, String> {
        Ok(Self {})
    }

    pub fn warp_and_move(&self, x: f64, y: f64) {
        use windows_sys::Win32::UI::WindowsAndMessaging::SetCursorPos;
        unsafe {
            let _ = SetCursorPos(x.round() as i32, y.round() as i32);
        }
    }

    pub fn left_down(&self, x: f64, y: f64) {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{mouse_event, MOUSEEVENTF_LEFTDOWN};
        self.warp_and_move(x, y);
        unsafe {
            mouse_event(MOUSEEVENTF_LEFTDOWN, 0, 0, 0, 0);
        }
    }

    pub fn left_drag(&self, x: f64, y: f64, _dx: i64, _dy: i64) {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{mouse_event, MOUSEEVENTF_MOVE};
        self.warp_and_move(x, y);
        unsafe {
            mouse_event(MOUSEEVENTF_MOVE, 0, 0, 0, 0);
        }
    }

    pub fn left_up(&self, x: f64, y: f64) {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{mouse_event, MOUSEEVENTF_LEFTUP};
        self.warp_and_move(x, y);
        unsafe {
            mouse_event(MOUSEEVENTF_LEFTUP, 0, 0, 0, 0);
        }
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
impl MouseDriver {
    pub fn new() -> Result<Self, String> {
        Err("目前平台不支援自動拖曳".to_string())
    }

    pub fn warp_and_move(&self, _x: f64, _y: f64) {}

    pub fn left_down(&self, _x: f64, _y: f64) {}

    pub fn left_drag(&self, _x: f64, _y: f64, _dx: i64, _dy: i64) {}

    pub fn left_up(&self, _x: f64, _y: f64) {}
}
