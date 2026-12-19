//! macOS 滑鼠事件合成：支援長壓方塊放大等待、平滑拖曳、格位偏移校準與訓練 Debug 紀錄。

use std::sync::atomic::AtomicBool;
#[cfg(target_os = "macos")]
use std::sync::atomic::Ordering;
#[cfg(target_os = "macos")]
use std::thread;
#[cfg(target_os = "macos")]
use std::time::{Duration, Instant};

#[cfg(target_os = "macos")]
use crate::automation::drag_debug::{
    analyze_board_delta, compute_tray_slot_energy, DragStepDebugRecord,
};
use crate::automation::drag_debug::{
    now_millis, AutoDragConfigSnapshot, DragOutcomeTag, DragSessionDebugRecord,
};
#[cfg(target_os = "macos")]
use crate::capture::screen_capture::ScreenCapturer;
use crate::models::{CalibrationProfile, PlacementStep, Region, SolutionPlan};
#[cfg(target_os = "macos")]
use crate::vision::board_detector::BoardDetector;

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
    /// 開始拖曳前先輕點視窗邊緣確保取得焦點（避免 iPhone 鏡像首次拖曳被吃掉）。
    pub pre_focus_click: bool,
    /// 平滑拖曳插值步數。
    pub drag_steps: usize,
    /// 到達目標座標後放開左鍵前的穩定停頓時間（毫秒）。
    pub settle_ms: u64,
}

impl Default for AutoDragConfig {
    fn default() -> Self {
        Self {
            hold_ms: 160,
            duration_ms: 260,
            offset_cells_y: -1.8,
            step_pause_ms: 340,
            pre_focus_click: true,
            drag_steps: 24,
            settle_ms: 90,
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
    let dummy_profile = CalibrationProfile {
        board_region,
        tray_region,
        relative_to_window: false,
        window_title: None,
        colors: Default::default(),
        detect_hz: 5.0,
        recalc_interval_sec: 3.0,
        drag_hold_ms: config.hold_ms,
        drag_duration_ms: config.duration_ms,
        drag_offset_cells_y: config.offset_cells_y,
    };
    let session = execute_plan_drag_with_debug(
        &dummy_profile,
        board_region,
        tray_region,
        plan,
        config,
        false,
        false,
        abort,
    )?;
    Ok(session.completed_steps)
}

/// 執行自動拖曳並產出完整訓練 Debug 紀錄（含步驟耗時與視覺驗證比對）。
#[cfg(target_os = "macos")]
#[allow(clippy::too_many_arguments)]
pub fn execute_plan_drag_with_debug(
    profile: &CalibrationProfile,
    board_region: Region,
    tray_region: Region,
    plan: &SolutionPlan,
    config: AutoDragConfig,
    single_step_only: bool,
    verify_capture: bool,
    abort: &AtomicBool,
) -> Result<DragSessionDebugRecord, String> {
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

    let session_id = now_millis();
    let total_planned_steps = if single_step_only {
        plan.steps.len().min(1)
    } else {
        plan.steps.len()
    };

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

    let capturer = ScreenCapturer::new();
    let detector = BoardDetector::default();
    let mut pre_focus_done = false;
    let mut completed = 0usize;
    let mut step_records = Vec::new();

    for (idx, step) in plan.steps.iter().take(total_planned_steps).enumerate() {
        if abort.load(Ordering::Relaxed) {
            break;
        }

        // 若啟用預先喚醒視窗，在第一步驟前輕點棋盤上方 8px 安全空白處
        let mut did_focus_click = false;
        if config.pre_focus_click && !pre_focus_done {
            let fx = board_region.left as f64 + board_region.width as f64 * 0.5;
            let fy = (board_region.top as f64 - 8.0).max(4.0);
            post_mouse(K_CG_EVENT_MOUSE_MOVED, fx, fy);
            let _ = sleep_interruptible(25, abort);
            post_mouse(K_CG_EVENT_LEFT_MOUSE_DOWN, fx, fy);
            let _ = sleep_interruptible(25, abort);
            post_mouse(K_CG_EVENT_LEFT_MOUSE_UP, fx, fy);
            let _ = sleep_interruptible(90, abort);
            pre_focus_done = true;
            did_focus_click = true;
        }

        let slot_idx = step.slot_index.clamp(0, 2) as usize;
        let pre_snap = if verify_capture {
            capturer.capture_game_pair(profile, 1).ok().map(|(b, t)| {
                let det = detector.detect(&b, &profile.colors);
                let energy = compute_tray_slot_energy(&t, slot_idx);
                (det, energy)
            })
        } else {
            None
        };

        let ((sx, sy), (tx, ty)) =
            compute_drag_points(board_region, tray_region, step, config.offset_cells_y);

        // 1. 移動到槽位中心並按下左鍵
        let t_move_start = Instant::now();
        post_mouse(K_CG_EVENT_MOUSE_MOVED, sx, sy);
        if !sleep_interruptible(35, abort) {
            break;
        }
        let move_ms = t_move_start.elapsed().as_millis() as u64;

        let t_hold_start = Instant::now();
        post_mouse(K_CG_EVENT_LEFT_MOUSE_DOWN, sx, sy);

        // 2. 長壓等待方塊放大至與棋盤同比例
        if !sleep_interruptible(config.hold_ms.max(40), abort) {
            post_mouse(K_CG_EVENT_LEFT_MOUSE_UP, sx, sy);
            break;
        }
        let down_hold_ms = t_hold_start.elapsed().as_millis() as u64;

        // 3. 平滑拖曳至目標格位（採用 ease-out 曲線減緩末端抖動）
        let steps_n = config.drag_steps.clamp(8, 60);
        let step_ms = (config.duration_ms.max(80) / steps_n as u64).max(6);
        let mut last_x = sx;
        let mut last_y = sy;
        let mut aborted = false;

        let t_drag_start = Instant::now();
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
        let drag_ms = t_drag_start.elapsed().as_millis() as u64;

        if aborted {
            post_mouse(K_CG_EVENT_LEFT_MOUSE_UP, last_x, last_y);
            step_records.push(DragStepDebugRecord {
                step_index: idx,
                slot_index: slot_idx,
                shape_name: step.shape.name.clone(),
                target_row: step.row,
                target_col: step.col,
                start_x: sx,
                start_y: sy,
                target_x: tx,
                target_y: ty,
                pre_focus_clicked: did_focus_click,
                move_ms,
                down_hold_ms,
                drag_ms,
                settle_ms: 0,
                drag_steps: steps_n,
                aborted: true,
                pre_tray_slot_energy: pre_snap.as_ref().map(|(_, e)| *e),
                post_tray_slot_energy: None,
                tray_emptied: None,
                pre_board_occupied: pre_snap.as_ref().map(|(d, _)| d.occupied_count()),
                post_board_occupied: None,
                added_board_cells: Vec::new(),
                estimated_delta_row: None,
                estimated_delta_col: None,
            });
            break;
        }

        // 4. 末端微停頓對齊後放開
        let t_settle_start = Instant::now();
        let _ = sleep_interruptible(config.settle_ms.clamp(20, 300), abort);
        post_mouse(K_CG_EVENT_LEFT_MOUSE_UP, tx, ty);
        let settle_ms = t_settle_start.elapsed().as_millis() as u64;
        completed += 1;

        // 5. 若啟用視覺驗證，等待落子/消除動畫後再擷取比對
        let (post_tray_energy, tray_emptied, post_occ, added_cells, d_row, d_col) =
            if verify_capture {
                let _ = sleep_interruptible(260, abort);
                if let (Some((pre_det, pre_energy)), Ok((post_b, post_t))) =
                    (&pre_snap, capturer.capture_game_pair(profile, 1))
                {
                    let post_det = detector.detect(&post_b, &profile.colors);
                    let post_energy = compute_tray_slot_energy(&post_t, slot_idx);
                    let emptied = *pre_energy > 0.03 && post_energy < (*pre_energy * 0.45);
                    let (added, dr, dc) =
                        analyze_board_delta(pre_det, &post_det, step.row, step.col, &step.shape);
                    (
                        Some(post_energy),
                        Some(emptied),
                        Some(post_det.occupied_count()),
                        added,
                        dr,
                        dc,
                    )
                } else {
                    (None, None, None, Vec::new(), None, None)
                }
            } else {
                (None, None, None, Vec::new(), None, None)
            };

        step_records.push(DragStepDebugRecord {
            step_index: idx,
            slot_index: slot_idx,
            shape_name: step.shape.name.clone(),
            target_row: step.row,
            target_col: step.col,
            start_x: sx,
            start_y: sy,
            target_x: tx,
            target_y: ty,
            pre_focus_clicked: did_focus_click,
            move_ms,
            down_hold_ms,
            drag_ms,
            settle_ms,
            drag_steps: steps_n,
            aborted: false,
            pre_tray_slot_energy: pre_snap.as_ref().map(|(_, e)| *e),
            post_tray_slot_energy: post_tray_energy,
            tray_emptied,
            pre_board_occupied: pre_snap.as_ref().map(|(d, _)| d.occupied_count()),
            post_board_occupied: post_occ,
            added_board_cells: added_cells,
            estimated_delta_row: d_row,
            estimated_delta_col: d_col,
        });

        if idx + 1 < total_planned_steps && !sleep_interruptible(config.step_pause_ms, abort) {
            break;
        }
    }

    unsafe {
        CFRelease(source);
    }

    Ok(DragSessionDebugRecord {
        session_id,
        os: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
        window_title: profile.window_title.clone(),
        relative_to_window: profile.relative_to_window,
        board_region,
        tray_region,
        config: AutoDragConfigSnapshot::from_config(config, single_step_only),
        completed_steps: completed,
        total_planned_steps,
        error: None,
        user_tag: DragOutcomeTag::Untagged,
        user_note: String::new(),
        steps: step_records,
    })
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

#[cfg(not(target_os = "macos"))]
#[allow(clippy::too_many_arguments)]
pub fn execute_plan_drag_with_debug(
    profile: &CalibrationProfile,
    board_region: Region,
    tray_region: Region,
    plan: &SolutionPlan,
    config: AutoDragConfig,
    single_step_only: bool,
    _verify_capture: bool,
    _abort: &AtomicBool,
) -> Result<DragSessionDebugRecord, String> {
    Ok(DragSessionDebugRecord {
        session_id: now_millis(),
        os: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
        window_title: profile.window_title.clone(),
        relative_to_window: profile.relative_to_window,
        board_region,
        tray_region,
        config: AutoDragConfigSnapshot::from_config(config, single_step_only),
        completed_steps: 0,
        total_planned_steps: plan.steps.len(),
        error: Some("自動拖曳目前僅支援 macOS（iPhone 鏡像）".to_string()),
        user_tag: DragOutcomeTag::Untagged,
        user_note: String::new(),
        steps: Vec::new(),
    })
}
