//! 輕量全域快捷鍵監聽器（Windows / macOS，支援 F8 / F9 / Esc）。

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

/// 全域快捷鍵事件。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotkeyEvent {
    ManualSolve,
    ToggleAuto,
    EmergencyStop,
}

/// 啟動背景全域熱鍵監聽執行緒（邊緣觸發，避免長按連發）。
pub fn start_hotkey_listener(
    tx: Sender<HotkeyEvent>,
    stop_flag: Arc<AtomicBool>,
    repaint_ctx: egui::Context,
) {
    thread::spawn(move || {
        #[cfg(windows)]
        {
            use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
                GetAsyncKeyState, VK_ESCAPE, VK_F8, VK_F9,
            };

            let mut prev_f8 = false;
            let mut prev_f9 = false;
            let mut prev_esc = false;

            while !stop_flag.load(Ordering::Relaxed) {
                let f8_down = unsafe { (GetAsyncKeyState(VK_F8 as i32) as u16 & 0x8000) != 0 };
                let f9_down = unsafe { (GetAsyncKeyState(VK_F9 as i32) as u16 & 0x8000) != 0 };
                let esc_down =
                    unsafe { (GetAsyncKeyState(VK_ESCAPE as i32) as u16 & 0x8000) != 0 };

                if f8_down && !prev_f8 {
                    let _ = tx.send(HotkeyEvent::ManualSolve);
                    repaint_ctx.request_repaint();
                }
                if f9_down && !prev_f9 {
                    let _ = tx.send(HotkeyEvent::ToggleAuto);
                    repaint_ctx.request_repaint();
                }
                if esc_down && !prev_esc {
                    let _ = tx.send(HotkeyEvent::EmergencyStop);
                    repaint_ctx.request_repaint();
                }

                prev_f8 = f8_down;
                prev_f9 = f9_down;
                prev_esc = esc_down;
                thread::sleep(Duration::from_millis(50));
            }
        }

        #[cfg(target_os = "macos")]
        {
            #[link(name = "CoreGraphics", kind = "framework")]
            extern "C" {
                fn CGEventSourceKeyState(state_id: u32, key: u16) -> bool;
            }

            const K_CG_EVENT_SOURCE_STATE_COMBINED_SESSION: u32 = 0;
            const KEY_F8: u16 = 100;
            const KEY_F9: u16 = 101;
            const KEY_ESC: u16 = 53;

            let mut prev_f8 = false;
            let mut prev_f9 = false;
            let mut prev_esc = false;

            while !stop_flag.load(Ordering::Relaxed) {
                let f8_down =
                    unsafe { CGEventSourceKeyState(K_CG_EVENT_SOURCE_STATE_COMBINED_SESSION, KEY_F8) };
                let f9_down =
                    unsafe { CGEventSourceKeyState(K_CG_EVENT_SOURCE_STATE_COMBINED_SESSION, KEY_F9) };
                let esc_down = unsafe {
                    CGEventSourceKeyState(K_CG_EVENT_SOURCE_STATE_COMBINED_SESSION, KEY_ESC)
                };

                if f8_down && !prev_f8 {
                    let _ = tx.send(HotkeyEvent::ManualSolve);
                    repaint_ctx.request_repaint();
                }
                if f9_down && !prev_f9 {
                    let _ = tx.send(HotkeyEvent::ToggleAuto);
                    repaint_ctx.request_repaint();
                }
                if esc_down && !prev_esc {
                    let _ = tx.send(HotkeyEvent::EmergencyStop);
                    repaint_ctx.request_repaint();
                }

                prev_f8 = f8_down;
                prev_f9 = f9_down;
                prev_esc = esc_down;
                thread::sleep(Duration::from_millis(50));
            }
        }

        #[cfg(not(any(windows, target_os = "macos")))]
        {
            let _ = (tx, stop_flag, repaint_ctx);
        }
    });
}
