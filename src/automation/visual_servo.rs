//! 視覺閉迴路拖曳控制器與 2 塊自動校正流程。
//!
//! 全自動從下方槽位抓取方塊、推進至棋盤邊緣後進行微幅晃動量測位移倍率，
//! 再逐格視覺逼近目標格，連續 2 幀對齊（誤差 ≤ 0.25 格）才放開並做落地驗證。

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use crate::automation::drag_debug::{analyze_board_delta, DragStepDebugRecord};
use crate::automation::mouse_drag::AutoDragConfig;
use crate::automation::mouse_driver::MouseDriver;
use crate::automation::visual_tracker::{
    fit_servo_samples, track_dragged_block_with_prior, ServoSample,
};
use crate::models::{BlockShape, BoardDetection, CalibrationProfile, PlacementStep, Region};
use crate::solver::bitboard::apply_move;

/// 將視覺閉迴路拖曳的游標座標嚴格限制在合法操作範圍內：
/// - 水平方向：嚴格限制於棋盤左右邊界內（內縮 2px），絕不再跑出棋盤外嘗試。
/// - 垂直方向：不可超過棋盤頂緣；下緣容許至槽位底緣（因抓取偏移 `offset_cells_y` 存在，
///   放置於最下排時游標可能位於棋盤底線下方的槽位區）。
pub fn clamp_cursor_to_board_for_servo(
    nx: f64,
    ny: f64,
    board_region: Region,
    tray_region: Region,
) -> (f64, f64) {
    let pad = 2.0_f64;
    let min_x = board_region.left as f64 + pad;
    let max_x = (board_region.left as f64 + board_region.width.max(1) as f64 - pad).max(min_x);
    let min_y = board_region.top as f64 + pad;
    let tray_bottom = tray_region.top as f64 + tray_region.height.max(1) as f64;
    let max_y = (tray_bottom - pad).max(min_y);
    (nx.clamp(min_x, max_x), ny.clamp(min_y, max_y))
}

/// 計算不超出棋盤邊界的 3 個微幅晃動量測點 `(x, y, is_x_axis)`。
/// 若往正方向會貼近或撞上邊界，則自動反轉往安全方向晃動。
pub fn compute_clamped_wiggle_targets(
    base_x: f64,
    base_y: f64,
    wiggle_px: f64,
    board_region: Region,
    tray_region: Region,
) -> [(f64, f64, bool); 3] {
    let (p1x, p1y) =
        clamp_cursor_to_board_for_servo(base_x + wiggle_px, base_y, board_region, tray_region);
    let first_x = if (p1x - base_x).abs() >= wiggle_px * 0.45 {
        (p1x, p1y, true)
    } else {
        let (rx, ry) =
            clamp_cursor_to_board_for_servo(base_x - wiggle_px, base_y, board_region, tray_region);
        (rx, ry, true)
    };

    let (p2x, p2y) =
        clamp_cursor_to_board_for_servo(base_x - wiggle_px, base_y, board_region, tray_region);
    let second_x = if (p2x - base_x).abs() >= wiggle_px * 0.45 && (p2x - first_x.0).abs() > 4.0 {
        (p2x, p2y, true)
    } else {
        let (rx, ry) =
            clamp_cursor_to_board_for_servo(base_x + wiggle_px, base_y, board_region, tray_region);
        (rx, ry, true)
    };

    let (p3x, p3y) =
        clamp_cursor_to_board_for_servo(base_x, base_y - wiggle_px, board_region, tray_region);
    let third_y = if (p3y - base_y).abs() >= wiggle_px * 0.45 {
        (p3x, p3y, false)
    } else {
        let (rx, ry) =
            clamp_cursor_to_board_for_servo(base_x, base_y + wiggle_px, board_region, tray_region);
        (rx, ry, false)
    };

    [first_x, second_x, third_y]
}

/// 計算單步閉迴路阻尼逼近位移 `(step_dx, step_dy)`，確保穩定往目標靠近而不震盪。
pub fn compute_servo_step_delta(
    err_x: f64,
    err_y: f64,
    local_gx: f64,
    local_gy: f64,
    max_step_px: f64,
) -> (f64, f64) {
    let gx = local_gx.clamp(0.8, 2.2);
    let gy = local_gy.clamp(0.8, 2.2);
    let raw_dx = (err_x / gx) * 0.72;
    let raw_dy = (err_y / gy) * 0.72;
    let move_len = (raw_dx * raw_dx + raw_dy * raw_dy).sqrt();
    if move_len > max_step_px && move_len > 1e-6 {
        let s = max_step_px / move_len;
        (raw_dx * s, raw_dy * s)
    } else {
        (raw_dx, raw_dy)
    }
}

/// 依據使用者手動調整的移動速度（`duration_ms`，越大越慢）換算閉迴路各階段等待時間。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ServoTimings {
    pub sub_step_ms: u64,
    pub probe_wait_ms: u64,
    pub wiggle_wait_ms: u64,
    pub track_wait_ms: u64,
    pub timeout_ms: u64,
}

pub fn compute_servo_timings(duration_ms: u64) -> ServoTimings {
    let clamped = duration_ms.clamp(100, 1500);
    let scale = clamped as f64 / 260.0;
    let sub_step_ms = (12.0 * scale).round().clamp(5.0, 60.0) as u64;
    let track_wait_ms = (90.0 * scale).round().clamp(45.0, 320.0) as u64;
    let probe_wait_ms = (80.0 * scale).round().clamp(40.0, 280.0) as u64;
    let wiggle_wait_ms = (100.0 * scale).round().clamp(50.0, 340.0) as u64;
    let timeout_ms = (8000 + clamped * 10).clamp(8000, 24000);
    ServoTimings {
        sub_step_ms,
        probe_wait_ms,
        wiggle_wait_ms,
        track_wait_ms,
        timeout_ms,
    }
}

/// 判斷新追蹤到的方塊中心是否與預測位置差距過大（例如被整排消行預覽亮光誤導而瞬移）。
pub fn is_tracking_jump_outlier(
    new_cx: f64,
    new_cy: f64,
    pred_cx: f64,
    pred_cy: f64,
    cell_w: f64,
    cell_h: f64,
    max_jump_cells: f64,
) -> bool {
    let dx = (new_cx - pred_cx) / cell_w.max(1.0);
    let dy = (new_cy - pred_cy) / cell_h.max(1.0);
    (dx * dx + dy * dy).sqrt() > max_jump_cells
}

/// 單次視覺自動校正挑選的目標位置。
#[derive(Debug, Clone)]
pub struct CalibrationTarget {
    pub slot_index: usize,
    pub shape: BlockShape,
    pub target_row: usize,
    pub target_col: usize,
    pub board_region: Region,
    pub tray_region: Region,
    /// 所屬棋盤象限 `(is_bottom_half, is_right_half)`，用於確保兩次校正分散在不同象限。
    pub quadrant: (bool, bool),
}

impl CalibrationTarget {
    pub fn to_placement_step(&self) -> PlacementStep {
        PlacementStep {
            slot_index: self.slot_index as i32,
            shape: self.shape.clone(),
            row: self.target_row,
            col: self.target_col,
            cleared_rows: Vec::new(),
            cleared_cols: Vec::new(),
            board_before: 0,
            board_after: 0,
        }
    }
}

/// 拖曳期間回傳給 UI 8×8 棋盤即時繪製的追蹤覆蓋層快照。
#[derive(Debug, Clone)]
pub struct VisualTrackOverlay {
    /// 目前追蹤到的方塊左上角浮點列座標。
    pub row_f: f64,
    /// 目前追蹤到的方塊左上角浮點欄座標。
    pub col_f: f64,
    /// 追蹤到的包圍盒（棋盤格座標 `(r_min, c_min, r_max, c_max)`）。
    pub bbox_cells: (f64, f64, f64, f64),
    /// 實測浮空方塊相對於棋盤格的縮放倍率。
    pub detected_scale: f64,
    /// 目標放置格左上角列。
    pub target_row: usize,
    /// 目標放置格左上角欄。
    pub target_col: usize,
    /// 已知正在拖曳的方塊形狀。
    pub shape: BlockShape,
    /// 連續對齊幀數（0..=2）。
    pub aligned_streak: usize,
    /// 距離目標的誤差（格）：`(err_row, err_col)`。
    pub err_cells: (f64, f64),
    /// 即時狀態短文字。
    pub status_text: String,
}

/// 視覺自動校正回傳給 UI 的即時事件。
#[derive(Debug, Clone)]
pub enum VisualCalibEvent {
    TargetSelected {
        index: usize,
        total: usize,
        target: CalibrationTarget,
    },
    PhaseUpdate {
        index: usize,
        total: usize,
        message: String,
    },
    TrackUpdate(VisualTrackOverlay),
    StepSucceeded {
        completed: usize,
        total: usize,
        detail: String,
    },
    Completed {
        config: AutoDragConfig,
        samples_count: usize,
        summary: String,
    },
    Failed {
        reason: String,
    },
}

/// 單塊視覺閉迴路拖曳的執行結果。
pub struct VisualServoStepResult {
    pub debug_record: DragStepDebugRecord,
    pub samples: Vec<ServoSample>,
    pub matched_expected: bool,
    pub failure_reason: Option<String>,
}

fn compute_piece_mask(shape: &BlockShape, row: usize, col: usize) -> u64 {
    let mut mask = 0u64;
    for &(dr, dc) in &shape.cells {
        let rr = row as i32 + dr;
        let cc = col as i32 + dc;
        if (0..8).contains(&rr) && (0..8).contains(&cc) {
            mask |= 1u64 << (rr as usize * 8 + cc as usize);
        }
    }
    mask
}

/// 比對落地後盤面是否符合預期（支援觸發橫直消行後新增格數少於方塊總格數的情境）。
/// 回傳 `(matched, cleared_lines, expected_post_bits)`。
pub fn post_matches_expected_placement(
    pre_det: &BoardDetection,
    post_det: &BoardDetection,
    target_row: usize,
    target_col: usize,
    shape: &BlockShape,
    tray_emptied: bool,
) -> (bool, usize, u64) {
    if shape.cells.is_empty() {
        return (false, 0, pre_det.to_bitboard());
    }
    let pre_bits = pre_det.to_bitboard();
    let piece_mask = compute_piece_mask(shape, target_row, target_col);
    let (expected_post_bits, cleared_rows, cleared_cols) = apply_move(pre_bits, piece_mask);
    let cleared_lines = cleared_rows.len() + cleared_cols.len();
    let post_bits = post_det.to_bitboard();

    let matched = if cleared_lines > 0 {
        tray_emptied
            && (post_bits == expected_post_bits
                || ((post_bits & !expected_post_bits) == 0
                    && (expected_post_bits & !post_bits).count_ones() <= 1))
    } else {
        let (added, dr, dc) =
            analyze_board_delta(pre_det, post_det, target_row, target_col, shape);
        (added.len() == shape.cells.len()
            && dr.is_some_and(|r| r.abs() < 0.05)
            && dc.is_some_and(|c| c.abs() < 0.05))
            || ((pre_bits & piece_mask) == 0 && post_bits == expected_post_bits)
    };

    (matched, cleared_lines, expected_post_bits)
}

/// 挑選最適合視覺自動校正的合法位置（優先不消排，並強制與上一塊不同象限）。
pub fn pick_calibration_target(
    detection: &BoardDetection,
    tray_shapes: &[Option<BlockShape>; 3],
    board_region: Region,
    tray_region: Region,
    excluded_slots: &[usize],
    prev_quadrant: Option<(bool, bool)>,
) -> Option<CalibrationTarget> {
    use crate::solver::bitboard::{apply_move, can_place, shape_placements};

    let board_bits = detection.to_bitboard();
    let mut best: Option<(i32, CalibrationTarget)> = None;

    for slot_idx in 0..3 {
        if excluded_slots.contains(&slot_idx) {
            continue;
        }
        let Some(ref shape) = tray_shapes[slot_idx] else {
            continue;
        };
        if shape.size() == 0 {
            continue;
        }
        let sh = shape.height().max(1) as f64;
        let sw = shape.width().max(1) as f64;

        for (row, col, mask) in shape_placements(shape) {
            if !can_place(board_bits, mask) {
                continue;
            }
            let (_, cleared_r, cleared_c) = apply_move(board_bits, mask);
            let clears = (cleared_r.len() + cleared_c.len()) as i32;

            let center_r = row as f64 + sh * 0.5;
            let center_c = col as f64 + sw * 0.5;
            let quadrant = (center_r >= 4.0, center_c >= 4.0);

            let quadrant_bonus = match prev_quadrant {
                None => 0,
                Some((pr, pc)) if quadrant.0 != pr && quadrant.1 != pc => 400,
                Some((pr, pc)) if quadrant.0 != pr || quadrant.1 != pc => 200,
                Some(_) => -200,
            };

            // 偏好距離中心適中、非最貼邊（預留晃動空間）的格子
            let dist_center = ((center_r - 4.0).abs() + (center_c - 4.0).abs()) * 12.0;
            let ideal_dist_bonus = (36.0 - (dist_center - 28.0).abs()) as i32;
            let score = -(clears * 1000) + quadrant_bonus + ideal_dist_bonus;

            let candidate = CalibrationTarget {
                slot_index: slot_idx,
                shape: shape.clone(),
                target_row: row,
                target_col: col,
                board_region,
                tray_region,
                quadrant,
            };

            if best.as_ref().is_none_or(|(s, _)| score > *s) {
                best = Some((score, candidate));
            }
        }
    }

    best.map(|(_, t)| t)
}

/// 執行單塊「視覺閉迴路」自動拖曳：
/// 抓取 → 推進棋盤 → 邊緣晃動量測 gain → 逐格逼近 → 連續 2 幀誤差 ≤ 0.25 格才放開 → 落地驗證。
#[allow(clippy::too_many_arguments)]
pub fn execute_visual_servo_drag_step(
    profile: &CalibrationProfile,
    board_region: Region,
    tray_region: Region,
    step_index: usize,
    step: &PlacementStep,
    config: AutoDragConfig,
    pre_focus_click: bool,
    abort: &AtomicBool,
    mut on_phase: impl FnMut(&str),
    mut on_track: impl FnMut(VisualTrackOverlay),
) -> VisualServoStepResult {
    use crate::automation::drag_debug::compute_tray_slot_energy;
    use crate::capture::screen_capture::ScreenCapturer;
    use crate::vision::board_detector::BoardDetector;

    let slot_idx = step.slot_index.clamp(0, 2) as usize;
    let slot_w = tray_region.width.max(1) as f64 / 3.0;
    let start_x = tray_region.left as f64 + (slot_idx as f64 + 0.5) * slot_w;
    let start_y = tray_region.top as f64 + tray_region.height.max(1) as f64 * 0.5;
    let cell_w = board_region.width.max(1) as f64 / 8.0;
    let cell_h = board_region.height.max(1) as f64 / 8.0;
    let shape_w = step.shape.width().max(1) as f64;
    let shape_h = step.shape.height().max(1) as f64;
    let goal_cx = board_region.left as f64 + (step.col as f64 + shape_w * 0.5) * cell_w;
    let goal_cy = board_region.top as f64 + (step.row as f64 + shape_h * 0.5) * cell_h;

    let make_empty_record = |tx: f64, ty: f64, aborted: bool| DragStepDebugRecord {
        step_index,
        slot_index: slot_idx,
        shape_name: step.shape.name.clone(),
        target_row: step.row,
        target_col: step.col,
        start_x,
        start_y,
        target_x: tx,
        target_y: ty,
        pre_focus_clicked: pre_focus_click,
        move_ms: 0,
        down_hold_ms: 0,
        drag_ms: 0,
        settle_ms: 0,
        drag_steps: 0,
        aborted,
        pre_tray_slot_energy: None,
        post_tray_slot_energy: None,
        tray_emptied: None,
        pre_board_occupied: None,
        post_board_occupied: None,
        added_board_cells: Vec::new(),
        estimated_delta_row: None,
        estimated_delta_col: None,
        failure_reason: None,
    };

    let mouse = match MouseDriver::new() {
        Ok(m) => m,
        Err(reason) => {
            let mut rec = make_empty_record(start_x, start_y, true);
            rec.failure_reason = Some(reason.clone());
            return VisualServoStepResult {
                debug_record: rec,
                samples: Vec::new(),
                matched_expected: false,
                failure_reason: Some(reason),
            };
        }
    };

    let sleep_chk = |ms: u64| -> bool {
        let mut elapsed = 0u64;
        while elapsed < ms {
            if abort.load(Ordering::Relaxed) {
                return false;
            }
            let chunk = (ms - elapsed).min(20);
            thread::sleep(Duration::from_millis(chunk));
            elapsed += chunk;
        }
        !abort.load(Ordering::Relaxed)
    };

    let capturer = ScreenCapturer::new();
    let detector = BoardDetector::default();

    on_phase("擷取基準棋盤...");
    let Ok((baseline_board, baseline_tray)) = capturer.capture_game_pair(profile, 1) else {
        let reason = "無法擷取拖曳前基準畫面".to_string();
        let mut rec = make_empty_record(start_x, start_y, true);
        rec.failure_reason = Some(reason.clone());
        return VisualServoStepResult {
            debug_record: rec,
            samples: Vec::new(),
            matched_expected: false,
            failure_reason: Some(reason),
        };
    };
    let pre_det = detector.detect(&baseline_board, &profile.colors);
    let pre_energy = compute_tray_slot_energy(&baseline_tray, slot_idx);

    if pre_focus_click {
        let fx = board_region.left as f64 + board_region.width as f64 * 0.5;
        let fy = (board_region.top as f64 - 8.0).max(4.0);
        mouse.warp_and_move(fx, fy);
        let _ = sleep_chk(25);
        mouse.left_down(fx, fy);
        let _ = sleep_chk(25);
        mouse.left_up(fx, fy);
        let _ = sleep_chk(90);
    }

    // 1. 移至槽位中心並長壓抓取
    on_phase("前往槽位抓取方塊...");
    let t_move = Instant::now();
    mouse.warp_and_move(start_x, start_y);
    let _ = sleep_chk(40);
    let move_ms = t_move.elapsed().as_millis() as u64;

    let t_hold = Instant::now();
    mouse.left_down(start_x, start_y);
    if !sleep_chk(config.hold_ms.max(60)) {
        mouse.left_up(start_x, start_y);
        let reason = "使用者已取消".to_string();
        let mut rec = make_empty_record(start_x, start_y, true);
        rec.failure_reason = Some(reason.clone());
        return VisualServoStepResult {
            debug_record: rec,
            samples: Vec::new(),
            matched_expected: false,
            failure_reason: Some(reason),
        };
    }
    let down_hold_ms = t_hold.elapsed().as_millis() as u64;

    let mut cur_x = start_x;
    let mut cur_y = start_y;
    let mut prev_ix = cur_x.round() as i64;
    let mut prev_iy = cur_y.round() as i64;
    let mut drag_steps = 0usize;
    let mut samples = Vec::new();
    let timings = compute_servo_timings(config.duration_ms);
    let t_drag = Instant::now();
    let timeout = Duration::from_millis(timings.timeout_ms);

    let drag_to = |nx: f64,
                   ny: f64,
                   cur_x: &mut f64,
                   cur_y: &mut f64,
                   prev_ix: &mut i64,
                   prev_iy: &mut i64,
                   drag_steps: &mut usize| {
        // 嚴格限制游標於棋盤安全範圍內（水平絕不超出棋盤，垂直不超過棋盤頂緣）
        let (clamped_x, clamped_y) =
            clamp_cursor_to_board_for_servo(nx, ny, board_region, tray_region);
        let sub_steps = 3usize;
        for s in 1..=sub_steps {
            let t = s as f64 / sub_steps as f64;
            let px = *cur_x + (clamped_x - *cur_x) * t;
            let py = *cur_y + (clamped_y - *cur_y) * t;
            let ix = px.round() as i64;
            let iy = py.round() as i64;
            mouse.left_drag(px, py, ix - *prev_ix, iy - *prev_iy);
            *prev_ix = ix;
            *prev_iy = iy;
            *drag_steps += 1;
            thread::sleep(Duration::from_millis(timings.sub_step_ms));
        }
        *cur_x = clamped_x;
        *cur_y = clamped_y;
    };

    // 2. 緩步推進往棋盤邊緣，直到偵測到浮空方塊入盤
    on_phase("推進至棋盤邊緣偵測浮空方塊...");
    let mut found_state = None;
    let probe_step_y = -(cell_h * 0.35).max(10.0);
    let max_probe_y = board_region.top as f64 + board_region.height as f64 * 0.2;

    while t_drag.elapsed() < timeout && !abort.load(Ordering::Relaxed) {
        drag_to(
            cur_x,
            cur_y + probe_step_y,
            &mut cur_x,
            &mut cur_y,
            &mut prev_ix,
            &mut prev_iy,
            &mut drag_steps,
        );
        if !sleep_chk(timings.probe_wait_ms) {
            break;
        }
        if let Ok(curr_b) = capturer.capture_region(board_region) {
            if let Some(st) =
                track_dragged_block_with_prior(&baseline_board, &curr_b, &step.shape, &profile.colors, None)
            {
                found_state = Some(st);
                let (bcx, bcy) = st.screen_center(board_region);
                on_track(VisualTrackOverlay {
                    row_f: st.row_f,
                    col_f: st.col_f,
                    bbox_cells: st.bbox_cells,
                    detected_scale: st.detected_scale,
                    target_row: step.row,
                    target_col: step.col,
                    shape: step.shape.clone(),
                    aligned_streak: 0,
                    err_cells: ((goal_cy - bcy) / cell_h, (goal_cx - bcx) / cell_w),
                    status_text: format!("已偵測入盤｜縮放 {:.2}x", st.detected_scale),
                });
                samples.push(ServoSample {
                    start_x,
                    start_y,
                    cursor_x: cur_x,
                    cursor_y: cur_y,
                    block_center_x: bcx,
                    block_center_y: bcy,
                    cell_h,
                    weight: 0.8,
                });
                break;
            }
        }
        if cur_y <= max_probe_y {
            break;
        }
    }

    let Some(mut last_state) = found_state else {
        mouse.left_up(cur_x, cur_y);
        let reason = if abort.load(Ordering::Relaxed) {
            "使用者已取消".to_string()
        } else {
            "推進至棋盤上方仍未偵測到浮空方塊（可能未抓起或辨識門檻過高）".to_string()
        };
        let mut rec = make_empty_record(cur_x, cur_y, true);
        rec.failure_reason = Some(reason.clone());
        return VisualServoStepResult {
            debug_record: rec,
            samples,
            matched_expected: false,
            failure_reason: Some(reason),
        };
    };

    // 3. 棋盤內微幅晃動探測（預先限制在棋盤邊界內，不撞出邊界）
    on_phase("棋盤邊微幅晃動量測移動倍率...");
    let mut local_gx = config.gain_x.clamp(0.8, 2.2) as f64;
    let mut local_gy = config.gain_y.clamp(0.8, 2.2) as f64;
    let wiggle_px = 14.0_f64;
    let (base_cx, base_cy) = last_state.screen_center(board_region);
    let base_cursor_x = cur_x;
    let base_cursor_y = cur_y;

    for (wx, wy, is_x) in
        compute_clamped_wiggle_targets(base_cursor_x, base_cursor_y, wiggle_px, board_region, tray_region)
    {
        if abort.load(Ordering::Relaxed) || t_drag.elapsed() >= timeout {
            break;
        }
        let prev_cx_local = last_state.center_x_px;
        let prev_cy_local = last_state.center_y_px;
        let prev_cur_x = cur_x;
        let prev_cur_y = cur_y;
        drag_to(
            wx,
            wy,
            &mut cur_x,
            &mut cur_y,
            &mut prev_ix,
            &mut prev_iy,
            &mut drag_steps,
        );
        if !sleep_chk(timings.wiggle_wait_ms) {
            break;
        }
        let pred_local = (
            prev_cx_local + (cur_x - prev_cur_x) * local_gx,
            prev_cy_local + (cur_y - prev_cur_y) * local_gy,
        );
        if let Ok(curr_b) = capturer.capture_region(board_region) {
            if let Some(st) = track_dragged_block_with_prior(
                &baseline_board,
                &curr_b,
                &step.shape,
                &profile.colors,
                Some(pred_local),
            ) {
                let (ncx, ncy) = st.screen_center(board_region);
                if is_tracking_jump_outlier(
                    st.center_x_px,
                    st.center_y_px,
                    pred_local.0,
                    pred_local.1,
                    cell_w,
                    cell_h,
                    2.2,
                ) {
                    continue;
                }
                on_track(VisualTrackOverlay {
                    row_f: st.row_f,
                    col_f: st.col_f,
                    bbox_cells: st.bbox_cells,
                    detected_scale: st.detected_scale,
                    target_row: step.row,
                    target_col: step.col,
                    shape: step.shape.clone(),
                    aligned_streak: 0,
                    err_cells: ((goal_cy - ncy) / cell_h, (goal_cx - ncx) / cell_w),
                    status_text: format!("晃動量測倍率｜縮放 {:.2}x", st.detected_scale),
                });
                samples.push(ServoSample {
                    start_x,
                    start_y,
                    cursor_x: cur_x,
                    cursor_y: cur_y,
                    block_center_x: ncx,
                    block_center_y: ncy,
                    cell_h,
                    weight: 1.0,
                });
                if is_x && (cur_x - base_cursor_x).abs() >= 6.0 {
                    let est = (ncx - base_cx) / (cur_x - base_cursor_x);
                    if est.is_finite() && (0.7..=2.5).contains(&est) {
                        local_gx = local_gx * 0.5 + est.clamp(0.8, 2.2) * 0.5;
                    }
                } else if !is_x && (cur_y - base_cursor_y).abs() >= 6.0 {
                    let est = (ncy - base_cy) / (cur_y - base_cursor_y);
                    if est.is_finite() && (0.7..=2.5).contains(&est) {
                        local_gy = local_gy * 0.5 + est.clamp(0.8, 2.2) * 0.5;
                    }
                }
                last_state = st;
            }
        }
    }

    // 4. 逐格閉迴路逼近（連續 2 幀誤差 ≤ 0.25 格才放開，含先驗連續追蹤與邊界防空轉）
    on_phase("逐格閉迴路對齊目標格...");
    let mut aligned_streak = 0usize;
    let mut lost_streak = 0usize;
    let mut boundary_stuck_streak = 0usize;
    let max_step_px = 0.85_f64 * cell_h.max(cell_w);
    let mut failed_reason: Option<String> = None;

    while t_drag.elapsed() < timeout && !abort.load(Ordering::Relaxed) {
        let (bcx, bcy) = last_state.screen_center(board_region);
        let err_x = goal_cx - bcx;
        let err_y = goal_cy - bcy;
        let err_col = err_x / cell_w;
        let err_row = err_y / cell_h;

        let rounded_row = last_state.row_f.round() as i32;
        let rounded_col = last_state.col_f.round() as i32;
        let on_target_cell = rounded_row == step.row as i32 && rounded_col == step.col as i32;
        let is_aligned_now = on_target_cell && err_row.abs() <= 0.25 && err_col.abs() <= 0.25;

        if is_aligned_now {
            aligned_streak += 1;
        } else {
            aligned_streak = 0;
        }

        // 先更新 aligned_streak 再回報 UI，避免畫面出現「誤差大但對齊 1/2」的矛盾狀態
        on_track(VisualTrackOverlay {
            row_f: last_state.row_f,
            col_f: last_state.col_f,
            bbox_cells: last_state.bbox_cells,
            detected_scale: last_state.detected_scale,
            target_row: step.row,
            target_col: step.col,
            shape: step.shape.clone(),
            aligned_streak,
            err_cells: (err_row, err_col),
            status_text: format!(
                "追蹤中｜縮放 {:.2}x｜Δr={:+.2} Δc={:+.2}｜對齊 {}/2",
                last_state.detected_scale, err_row, err_col, aligned_streak
            ),
        });

        let prev_cur_x = cur_x;
        let prev_cur_y = cur_y;
        let prev_cx_local = last_state.center_x_px;
        let prev_cy_local = last_state.center_y_px;

        if is_aligned_now {
            on_phase(&format!("已對齊目標格 ({aligned_streak}/2 幀確認)..."));
            if aligned_streak >= 2 {
                break;
            }
            if !sleep_chk(45) {
                break;
            }
        } else {
            let (step_dx, step_dy) =
                compute_servo_step_delta(err_x, err_y, local_gx, local_gy, max_step_px);

            drag_to(
                cur_x + step_dx,
                cur_y + step_dy,
                &mut cur_x,
                &mut cur_y,
                &mut prev_ix,
                &mut prev_iy,
                &mut drag_steps,
            );

            let actual_move = ((cur_x - prev_cur_x).powi(2) + (cur_y - prev_cur_y).powi(2)).sqrt();
            let dist_cells = (err_row.powi(2) + err_col.powi(2)).sqrt();
            if actual_move < 0.8 && dist_cells > 0.55 {
                boundary_stuck_streak += 1;
                if boundary_stuck_streak >= 3 {
                    failed_reason = Some("已抵達棋盤安全邊界，無法繼續往目標方向移動".to_string());
                    break;
                }
            } else {
                boundary_stuck_streak = 0;
            }

            if !sleep_chk(timings.track_wait_ms) {
                break;
            }
        }

        let pred_local = (
            prev_cx_local + (cur_x - prev_cur_x) * local_gx,
            prev_cy_local + (cur_y - prev_cur_y) * local_gy,
        );
        if let Ok(curr_b) = capturer.capture_region(board_region) {
            if let Some(st) = track_dragged_block_with_prior(
                &baseline_board,
                &curr_b,
                &step.shape,
                &profile.colors,
                Some(pred_local),
            ) {
                if is_tracking_jump_outlier(
                    st.center_x_px,
                    st.center_y_px,
                    pred_local.0,
                    pred_local.1,
                    cell_w,
                    cell_h,
                    2.2,
                ) {
                    // 視為消行預覽或瞬間雜訊干擾，忽略本次突變幀
                    lost_streak += 1;
                    if lost_streak >= 5 {
                        failed_reason = Some("追蹤連續異常跳變（可能受消行預覽干擾）".to_string());
                        break;
                    }
                    continue;
                }
                lost_streak = 0;
                let (ncx, ncy) = st.screen_center(board_region);
                samples.push(ServoSample {
                    start_x,
                    start_y,
                    cursor_x: cur_x,
                    cursor_y: cur_y,
                    block_center_x: ncx,
                    block_center_y: ncy,
                    cell_h,
                    weight: 0.9,
                });
                last_state = st;
            } else {
                lost_streak += 1;
                if lost_streak >= 5 {
                    failed_reason = Some("拖曳途中連續 5 幀遺失浮空方塊（可能已掉落或受預覽遮蔽）".to_string());
                    break;
                }
            }
        }
    }

    let drag_ms = t_drag.elapsed().as_millis() as u64;
    if abort.load(Ordering::Relaxed) && failed_reason.is_none() {
        failed_reason = Some("使用者已取消".to_string());
    } else if aligned_streak < 2 && failed_reason.is_none() {
        failed_reason = Some(format!(
            "對齊逾時（{:.0} 秒內未能連續 2 幀對齊目標格）",
            timings.timeout_ms as f64 / 1000.0
        ));
    }

    let aborted = failed_reason.is_some();
    let t_settle = Instant::now();
    if !aborted {
        let _ = sleep_chk(config.settle_ms.clamp(20, 300));
    }
    mouse.left_up(cur_x, cur_y);
    let settle_ms = t_settle.elapsed().as_millis() as u64;

    if let Some(reason) = failed_reason {
        let mut rec = make_empty_record(cur_x, cur_y, true);
        rec.move_ms = move_ms;
        rec.down_hold_ms = down_hold_ms;
        rec.drag_ms = drag_ms;
        rec.settle_ms = settle_ms;
        rec.drag_steps = drag_steps;
        rec.pre_tray_slot_energy = Some(pre_energy);
        rec.pre_board_occupied = Some(pre_det.occupied_count());
        rec.failure_reason = Some(reason.clone());
        return VisualServoStepResult {
            debug_record: rec,
            samples,
            matched_expected: false,
            failure_reason: Some(reason),
        };
    }

    // 5. 落地驗證（比對預期盤面，含橫直同步消除後之預期結果）
    on_phase("驗證落地結果是否與預想一致...");
    let _ = sleep_chk(260);
    let Ok((post_b, post_t)) = capturer.capture_game_pair(profile, 1) else {
        let reason = "無法擷取落地後確認畫面".to_string();
        let mut rec = make_empty_record(cur_x, cur_y, false);
        rec.move_ms = move_ms;
        rec.down_hold_ms = down_hold_ms;
        rec.drag_ms = drag_ms;
        rec.settle_ms = settle_ms;
        rec.drag_steps = drag_steps;
        rec.pre_tray_slot_energy = Some(pre_energy);
        rec.pre_board_occupied = Some(pre_det.occupied_count());
        rec.failure_reason = Some(reason.clone());
        return VisualServoStepResult {
            debug_record: rec,
            samples,
            matched_expected: false,
            failure_reason: Some(reason),
        };
    };

    let mut post_det = detector.detect(&post_b, &profile.colors);
    let mut post_energy = compute_tray_slot_energy(&post_t, slot_idx);
    let mut tray_emptied = pre_energy > 0.03 && post_energy < (pre_energy * 0.45);
    let (mut matched, mut cleared_lines, mut expected_post_bits) =
        post_matches_expected_placement(
            &pre_det,
            &post_det,
            step.row,
            step.col,
            &step.shape,
            tray_emptied,
        );

    // 若觸發消行但初次截圖尚未穩定，多等 280ms 重擷取確認（避免消行動畫閃爍格干擾）
    if cleared_lines > 0 && !matched {
        let _ = sleep_chk(280);
        if let Ok((retry_b, retry_t)) = capturer.capture_game_pair(profile, 1) {
            post_det = detector.detect(&retry_b, &profile.colors);
            post_energy = compute_tray_slot_energy(&retry_t, slot_idx);
            tray_emptied = pre_energy > 0.03 && post_energy < (pre_energy * 0.45);
            let retry_res = post_matches_expected_placement(
                &pre_det,
                &post_det,
                step.row,
                step.col,
                &step.shape,
                tray_emptied,
            );
            matched = retry_res.0;
            cleared_lines = retry_res.1;
            expected_post_bits = retry_res.2;
        }
    }

    let (added_cells, d_row, d_col) =
        analyze_board_delta(&pre_det, &post_det, step.row, step.col, &step.shape);
    if matched {
        samples.push(ServoSample {
            start_x,
            start_y,
            cursor_x: cur_x,
            cursor_y: cur_y,
            block_center_x: goal_cx,
            block_center_y: goal_cy,
            cell_h,
            weight: 3.0,
        });
    }

    let post_occ = post_det.occupied_count();
    let failure_reason = if matched {
        None
    } else if cleared_lines > 0 {
        Some(format!(
            "落地位置與預想不符（觸發 {cleared_lines} 條消行，tray_emptied={tray_emptied}, 預期格數={}, 實測格數={post_occ}, 偏差 d_row={d_row:?}, d_col={d_col:?}）",
            expected_post_bits.count_ones()
        ))
    } else {
        Some(format!(
            "落地位置與預想不符（未觸發消行，新增格數={}/{}, 偏差 d_row={d_row:?}, d_col={d_col:?}）",
            added_cells.len(),
            step.shape.cells.len()
        ))
    };

    VisualServoStepResult {
        debug_record: DragStepDebugRecord {
            step_index,
            slot_index: slot_idx,
            shape_name: step.shape.name.clone(),
            target_row: step.row,
            target_col: step.col,
            start_x,
            start_y,
            target_x: cur_x,
            target_y: cur_y,
            pre_focus_clicked: pre_focus_click,
            move_ms,
            down_hold_ms,
            drag_ms,
            settle_ms,
            drag_steps,
            aborted: false,
            pre_tray_slot_energy: Some(pre_energy),
            post_tray_slot_energy: Some(post_energy),
            tray_emptied: Some(tray_emptied),
            pre_board_occupied: Some(pre_det.occupied_count()),
            post_board_occupied: Some(post_occ),
            added_board_cells: added_cells,
            estimated_delta_row: d_row,
            estimated_delta_col: d_col,
            failure_reason: failure_reason.clone(),
        },
        samples,
        matched_expected: matched,
        failure_reason,
    }
}

/// 啟動 2 塊不同象限「視覺自動校正」背景執行緒。
pub fn spawn_visual_auto_calibration(
    profile: CalibrationProfile,
    board_region: Region,
    tray_region: Region,
    base_config: AutoDragConfig,
    cancel: Arc<AtomicBool>,
    tx: Sender<VisualCalibEvent>,
) {
    thread::spawn(move || {
        use crate::capture::screen_capture::ScreenCapturer;
        use crate::vision::block_detector::BlockDetector;
        use crate::vision::board_detector::BoardDetector;
        use crate::vision::color_model::adaptive_calibrate_colors;

        let total = 2usize;
        let capturer = ScreenCapturer::new();
        let board_det = BoardDetector::default();
        let block_det = BlockDetector::default();

        let mut all_samples = Vec::new();
        let mut prev_quadrant = None;
        let mut excluded_slots = Vec::new();
        let mut last_colors = Some(profile.colors);
        let mut completed = 0usize;

        while completed < total {
            if cancel.load(Ordering::Relaxed) {
                let _ = tx.send(VisualCalibEvent::Failed {
                    reason: "已取消視覺自動校正".to_string(),
                });
                return;
            }

            let Ok((board_img, tray_img)) = capturer.capture_game_pair(&profile, 2) else {
                let _ = tx.send(VisualCalibEvent::Failed {
                    reason: "無法擷取棋盤與槽位畫面".to_string(),
                });
                return;
            };
            let colors =
                adaptive_calibrate_colors(&board_img, &tray_img, last_colors.as_ref());
            last_colors = Some(colors);
            let detection = board_det.detect(&board_img, &colors);
            let tray_shapes = block_det.detect_tray(
                &tray_img,
                &colors,
                Some(board_region.width as f32 / 8.0),
            );

            let Some(target) = pick_calibration_target(
                &detection,
                &tray_shapes,
                board_region,
                tray_region,
                &excluded_slots,
                prev_quadrant,
            ) else {
                let _ = tx.send(VisualCalibEvent::Failed {
                    reason: "找不到合法的校正方塊（盤面可能已滿或槽位辨識為空）".to_string(),
                });
                return;
            };

            let _ = tx.send(VisualCalibEvent::TargetSelected {
                index: completed + 1,
                total,
                target: target.clone(),
            });

            let mut step_profile = profile.clone();
            step_profile.colors = colors;
            let step = target.to_placement_step();

            let res = execute_visual_servo_drag_step(
                &step_profile,
                board_region,
                tray_region,
                completed,
                &step,
                base_config,
                base_config.pre_focus_click && completed == 0,
                &cancel,
                |msg| {
                    let _ = tx.send(VisualCalibEvent::PhaseUpdate {
                        index: completed + 1,
                        total,
                        message: msg.to_string(),
                    });
                },
                |ov| {
                    let _ = tx.send(VisualCalibEvent::TrackUpdate(ov));
                },
            );

            all_samples.extend(res.samples);

            if !res.matched_expected {
                let reason = res
                    .failure_reason
                    .unwrap_or_else(|| "視覺校正步驟未通過落地驗證".to_string());
                let _ = tx.send(VisualCalibEvent::Failed { reason });
                return;
            }

            completed += 1;
            prev_quadrant = Some(target.quadrant);
            excluded_slots.push(target.slot_index);

            let _ = tx.send(VisualCalibEvent::StepSucceeded {
                completed,
                total,
                detail: format!(
                    "第 {completed}/{total} 塊 ({}) 精準落地於 ({}, {})",
                    target.shape.name,
                    target.target_row + 1,
                    target.target_col + 1
                ),
            });

            if completed < total {
                thread::sleep(Duration::from_millis(base_config.step_pause_ms.max(260)));
            }
        }

        if let Some(fitted) = fit_servo_samples(&all_samples, base_config) {
            let summary = format!(
                "已擬合 {} 筆樣本 → gain=({:.2}, {:.2}), offset_y={:+.2} 格",
                all_samples.len(),
                fitted.gain_x,
                fitted.gain_y,
                fitted.offset_cells_y
            );
            let _ = tx.send(VisualCalibEvent::Completed {
                config: fitted,
                samples_count: all_samples.len(),
                summary,
            });
        } else {
            let _ = tx.send(VisualCalibEvent::Failed {
                reason: "樣本數不足，無法擬合校正參數".to_string(),
            });
        }
    });
}
