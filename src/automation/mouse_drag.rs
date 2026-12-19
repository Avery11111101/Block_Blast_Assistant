//! macOS 滑鼠事件合成：支援長壓方塊放大等待、平滑拖曳與格位偏移校準。

#[cfg(target_os = "macos")]
use std::sync::atomic::Ordering;
use std::sync::atomic::AtomicBool;
#[cfg(target_os = "macos")]
use std::thread;
#[cfg(target_os = "macos")]
use std::time::Duration;

use crate::models::{PlacementStep, Region, SolutionPlan};

/// 自動拖曳參數（專為 iPhone 鏡像操作設計）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AutoDragConfig {
    /// 長壓方塊等待放大至與棋盤相同比例的時間（毫秒）。
    pub hold_ms: u64,
    /// 從下方槽位拖曳至棋盤目標格的時間（毫秒）。
    pub duration_ms: u64,
    /// 拖曳時方塊相對於游標的垂直偏移（以棋盤格為單位，負值代表方塊浮在游標上方）。
    pub offset_cells_y: f32,
    /// 每放完一塊後的停頓時間（毫秒），等待消除動畫完成。
    pub step_pause_ms: u64,
}

impl Default for AutoDragConfig {
    fn default() -> Self {
        Self {
            hold_ms: 160,
            duration_ms: 260,
            offset_cells_y: -1.8,
            step_pause_ms: 340,
        }
    }
}

/// 計算單一步驟在螢幕上的「起點（槽位中心）」與「終點（補償長壓放大與手指偏移後的游標目標）」。
pub fn compute_drag_points(
    board_region: Region,
    tray_region: Region,
    step: &PlacementStep,
    offset_cells_y: f32,
) -> ((f64, f64), (f64, f64)) {
    let slot_idx = step.slot_index.clamp(0, 2) as f64;
    let slot_w = tray_region.width.max(1) as f64 / 3.0;
    let start_x = tray_region.left as f64 + (slot_idx + 0.5) * slot_w;
    let start_y = tray_region.top as f64 + tray_region.height.max(1) as f64 * 0.5;

    let cell_w = board_region.width.max(1) as f64 / 8.0;
    let cell_h = board_region.height.max(1) as f64 / 8.0;

    // 方塊長壓放大後，單格尺寸與棋盤一致；計算放置後包圍盒的中心座標。
    let shape_w = step.shape.width().max(1) as f64;
    let shape_h = step.shape.height().max(1) as f64;
    let block_center_x = board_region.left as f64 + (step.col as f64 + shape_w * 0.5) * cell_w;
    let block_center_y = board_region.top as f64 + (step.row as f64 + shape_h * 0.5) * cell_h;

    // 若方塊浮在游標上方 offset_cells_y（例如 -1.8 格），游標需停在目標中心下方 1.8 格處。
    let target_x = block_center_x;
    let target_y = block_center_y - (offset_cells_y as f64) * cell_h;

    ((start_x, start_y), (target_x, target_y))
}

#[cfg(target_os = "macos")]
fn sleep_interruptible(total_ms: u64, abort: &AtomicBool) -> bool {
    let mut elapsed = 0u64;
    while elapsed < total_ms {
        if abort.load(Ordering::Relaxed) {
            return false;
        }
        let chunk = (total_ms - elapsed).min(20);
        thread::sleep(Duration::from_millis(chunk));
        elapsed += chunk;
    }
    !abort.load(Ordering::Relaxed)
}

/// 依序自動拖曳本輪所有步驟（按 Esc 或取消可立即中斷）。
#[cfg(target_os = "macos")]
pub fn execute_plan_drag(
    board_region: Region,
    tray_region: Region,
    plan: &SolutionPlan,
    config: AutoDragConfig,
    abort: &AtomicBool,
) -> Result<usize, String> {
    use std::ffi::c_void;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CGPoint {
        x: f64,
        y: f64,
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFRelease(cf: *const c_void);
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGEventSourceCreate(state_id: u32) -> *const c_void;
        fn CGEventCreateMouseEvent(
            source: *const c_void,
            mouse_type: u32,
            mouse_cursor_position: CGPoint,
            mouse_button: u32,
        ) -> *const c_void;
        fn CGEventPost(tap: u32, event: *const c_void);
    }

    const K_CG_EVENT_SOURCE_STATE_HID: u32 = 1;
    const K_CG_HID_EVENT_TAP: u32 = 0;
    const K_CG_EVENT_LEFT_MOUSE_DOWN: u32 = 1;
    const K_CG_EVENT_LEFT_MOUSE_UP: u32 = 2;
    const K_CG_EVENT_MOUSE_MOVED: u32 = 5;
    const K_CG_EVENT_LEFT_MOUSE_DRAGGED: u32 = 6;
    const K_CG_MOUSE_BUTTON_LEFT: u32 = 0;

    let source = unsafe { CGEventSourceCreate(K_CG_EVENT_SOURCE_STATE_HID) };
    if source.is_null() {
        return Err("無法建立 macOS 滑鼠事件來源，請確認「輔助使用」權限已開啟".to_string());
    }

    let post_mouse = |event_type: u32, x: f64, y: f64| unsafe {
        let ev = CGEventCreateMouseEvent(
            source,
            event_type,
            CGPoint { x, y },
            K_CG_MOUSE_BUTTON_LEFT,
        );
        if !ev.is_null() {
            CGEventPost(K_CG_HID_EVENT_TAP, ev);
            CFRelease(ev);
        }
    };

    let mut completed = 0usize;
    for (idx, step) in plan.steps.iter().enumerate() {
        if abort.load(Ordering::Relaxed) {
            break;
        }

        let ((sx, sy), (tx, ty)) =
            compute_drag_points(board_region, tray_region, step, config.offset_cells_y);

        // 1. 移動到槽位中心並按下左鍵
        post_mouse(K_CG_EVENT_MOUSE_MOVED, sx, sy);
        if !sleep_interruptible(30, abort) {
            break;
        }
        post_mouse(K_CG_EVENT_LEFT_MOUSE_DOWN, sx, sy);

        // 2. 長壓等待方塊放大至與棋盤同比例
        if !sleep_interruptible(config.hold_ms.max(40), abort) {
            post_mouse(K_CG_EVENT_LEFT_MOUSE_UP, sx, sy);
            break;
        }

        // 3. 平滑拖曳至目標格位（採用 ease-out 曲線減緩末端抖動）
        let steps_n = 18usize;
        let step_ms = (config.duration_ms.max(80) / steps_n as u64).max(8);
        let mut last_x = sx;
        let mut last_y = sy;
        let mut aborted = false;

        for i in 1..=steps_n {
            if abort.load(Ordering::Relaxed) {
                aborted = true;
                break;
            }
            let t = i as f64 / steps_n as f64;
            let ease = 1.0 - (1.0 - t) * (1.0 - t);
            last_x = sx + (tx - sx) * ease;
            last_y = sy + (ty - sy) * ease;
            post_mouse(K_CG_EVENT_LEFT_MOUSE_DRAGGED, last_x, last_y);
            if !sleep_interruptible(step_ms, abort) {
                aborted = true;
                break;
            }
        }

        if aborted {
            post_mouse(K_CG_EVENT_LEFT_MOUSE_UP, last_x, last_y);
            break;
        }

        // 4. 末端微停頓對齊後放開
        let _ = sleep_interruptible(55, abort);
        post_mouse(K_CG_EVENT_LEFT_MOUSE_UP, tx, ty);
        completed += 1;

        if idx + 1 < plan.steps.len() && !sleep_interruptible(config.step_pause_ms, abort) {
            break;
        }
    }

    unsafe {
        CFRelease(source);
    }

    Ok(completed)
}

#[cfg(not(target_os = "macos"))]
pub fn execute_plan_drag(
    _board_region: Region,
    _tray_region: Region,
    _plan: &SolutionPlan,
    _config: AutoDragConfig,
    _abort: &AtomicBool,
) -> Result<usize, String> {
    Err("自動拖曳目前僅支援 macOS（iPhone 鏡像）".to_string())
}
