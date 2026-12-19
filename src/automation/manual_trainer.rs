//! 人工拖曳訓練校正模組：指定棋盤目標位置，觀察使用者人工拖曳幾次並自動推算最佳拖曳參數。

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use crate::automation::drag_debug::compute_tray_slot_energy;
use crate::automation::mouse_drag::AutoDragConfig;
use crate::capture::screen_capture::ScreenCapturer;
use crate::models::{BlockShape, BoardDetection, CalibrationProfile, Region};
use crate::solver::bitboard::{apply_move, can_place, shape_placements};
use crate::vision::board_detector::BoardDetector;

/// 單次人工拖曳訓練的指定目標。
#[derive(Debug, Clone)]
pub struct ManualTrainingTarget {
    pub slot_index: usize,
    pub shape: BlockShape,
    pub target_row: usize,
    pub target_col: usize,
    pub board_region: Region,
    pub tray_region: Region,
    pub expected_block_center_x: f64,
    pub expected_block_center_y: f64,
}

/// 單次人工拖曳量測到的真實樣本。
#[derive(Debug, Clone)]
pub struct ManualDragSample {
    pub slot_index: usize,
    pub shape_name: String,
    pub target_row: usize,
    pub target_col: usize,
    pub hold_ms: u64,
    pub duration_ms: u64,
    pub offset_cells_y: f32,
    pub used_actual_cells: bool,
    pub actual_block_center_x: f64,
    pub actual_block_center_y: f64,
    pub cell_h: f64,
    pub down_pos: (f64, f64),
    pub up_pos: (f64, f64),
}

/// 背景人工拖曳監聽回傳事件。
#[derive(Debug, Clone)]
pub enum ManualTrainEvent {
    SampleRecorded(ManualDragSample),
    RetryNeeded(String),
}

/// 依當前棋盤與槽位方塊，挑選一個最適合人工拖曳訓練的目標位置。
///
/// 優先選擇「放入後不會觸發消除」且靠近棋盤中央的合法位置，方便精準量測實際落點。
pub fn pick_training_target(
    detection: &BoardDetection,
    tray_shapes: &[Option<BlockShape>; 3],
    board_region: Region,
    tray_region: Region,
    preferred_slot: Option<usize>,
) -> Option<ManualTrainingTarget> {
    let board_bits = detection.to_bitboard();
    let cell_w = board_region.width.max(1) as f64 / 8.0;
    let cell_h = board_region.height.max(1) as f64 / 8.0;

    let slot_order: [usize; 3] = match preferred_slot {
        Some(0) => [1, 2, 0],
        Some(1) => [2, 0, 1],
        _ => [0, 1, 2],
    };

    let mut best: Option<(i32, ManualTrainingTarget)> = None;

    for &slot_idx in &slot_order {
        let Some(ref shape) = tray_shapes[slot_idx] else {
            continue;
        };
        if shape.size() == 0 {
            continue;
        }
        let shape_w = shape.width().max(1) as f64;
        let shape_h = shape.height().max(1) as f64;

        for (row, col, mask) in shape_placements(shape) {
            if !can_place(board_bits, mask) {
                continue;
            }
            let (_, cleared_r, cleared_c) = apply_move(board_bits, mask);
            let clears = (cleared_r.len() + cleared_c.len()) as i32;

            // 偏好不消排（方便精確比對新增格位），且靠近棋盤中段
            let center_r = row as f64 + shape_h * 0.5;
            let center_c = col as f64 + shape_w * 0.5;
            let dist_center = ((center_r - 4.0).abs() + (center_c - 4.0).abs()) * 10.0;
            let slot_bonus = if Some(slot_idx) == preferred_slot { 5 } else { 0 };
            let score = -(clears * 1000) - (dist_center as i32) - slot_bonus;

            let expected_block_center_x = board_region.left as f64 + center_c * cell_w;
            let expected_block_center_y = board_region.top as f64 + center_r * cell_h;

            let candidate = ManualTrainingTarget {
                slot_index: slot_idx,
                shape: shape.clone(),
                target_row: row,
                target_col: col,
                board_region,
                tray_region,
                expected_block_center_x,
                expected_block_center_y,
            };

            if best.as_ref().is_none_or(|(s, _)| score > *s) {
                best = Some((score, candidate));
            }
        }
    }

    best.map(|(_, target)| target)
}

/// 依據釋放座標與前後棋盤變化，計算單次人工拖曳的垂直偏移與時間樣本。
pub fn compute_sample_from_release(
    target: &ManualTrainingTarget,
    pre_board: &BoardDetection,
    post_board: &BoardDetection,
    tray_emptied: Option<bool>,
    down_pos: (f64, f64),
    up_pos: (f64, f64),
    hold_ms: u64,
    duration_ms: u64,
) -> Result<ManualDragSample, String> {
    let mut added = Vec::new();
    for r in 0..8 {
        for c in 0..8 {
            if !pre_board.grid[r][c] && post_board.grid[r][c] {
                added.push((r, c));
            }
        }
    }

    let cell_w = target.board_region.width.max(1) as f64 / 8.0;
    let cell_h = target.board_region.height.max(1) as f64 / 8.0;

    let (block_center_x, block_center_y, used_actual_cells) =
        if added.len() == target.shape.cells.len() {
            let min_r = added.iter().map(|&(r, _)| r).min().unwrap_or(0);
            let max_r = added.iter().map(|&(r, _)| r).max().unwrap_or(0);
            let min_c = added.iter().map(|&(_, c)| c).min().unwrap_or(0);
            let max_c = added.iter().map(|&(_, c)| c).max().unwrap_or(0);
            let span_h = (max_r - min_r + 1) as f64;
            let span_w = (max_c - min_c + 1) as f64;
            let center_x =
                target.board_region.left as f64 + (min_c as f64 + span_w * 0.5) * cell_w;
            let center_y =
                target.board_region.top as f64 + (min_r as f64 + span_h * 0.5) * cell_h;
            (center_x, center_y, true)
        } else if post_board.occupied_count() < pre_board.occupied_count()
            || tray_emptied == Some(true)
        {
            // 若剛好觸發消行導致部分格子消失，退回使用指定目標的理論中心
            (
                target.expected_block_center_x,
                target.expected_block_center_y,
                false,
            )
        } else {
            return Err("未偵測到方塊成功放入棋盤（可能沒抓起或放回原位），請再試一次".to_string());
        };

    let raw_offset_y = ((block_center_y - up_pos.1) / cell_h) as f32;
    let offset_cells_y = raw_offset_y.clamp(-4.5, 2.0);

    Ok(ManualDragSample {
        slot_index: target.slot_index,
        shape_name: target.shape.name.clone(),
        target_row: target.target_row,
        target_col: target.target_col,
        hold_ms: hold_ms.clamp(60, 600),
        duration_ms: duration_ms.clamp(100, 1200),
        offset_cells_y,
        used_actual_cells,
        actual_block_center_x: block_center_x,
        actual_block_center_y: block_center_y,
        cell_h,
        down_pos,
        up_pos,
    })
}

fn median_f32(values: &mut [f32]) -> f32 {
    values.sort_by(|a, b| a.total_cmp(b));
    let mid = values.len() / 2;
    if values.len() % 2 == 1 {
        values[mid]
    } else {
        (values[mid - 1] + values[mid]) * 0.5
    }
}

fn median_u64(values: &mut [u64]) -> u64 {
    values.sort_unstable();
    let mid = values.len() / 2;
    if values.len() % 2 == 1 {
        values[mid]
    } else {
        (values[mid - 1] + values[mid]) / 2
    }
}

/// 彙總多次人工拖曳樣本：使用最小平方法擬合 `gain_x`、`gain_y` 與 `offset_cells_y`，
/// 樣本數不足或跨度太小時自動退回穩健估計，產出校準後的 `AutoDragConfig` 與說明。
pub fn summarize_training_samples(
    samples: &[ManualDragSample],
    current: AutoDragConfig,
) -> Option<(AutoDragConfig, String)> {
    if samples.is_empty() {
        return None;
    }

    let mut holds: Vec<u64> = samples.iter().map(|s| s.hold_ms).collect();
    let mut durations: Vec<u64> = samples.iter().map(|s| s.duration_ms).collect();
    let avg_cell_h = (samples.iter().map(|s| s.cell_h).sum::<f64>() / samples.len() as f64).max(1.0);

    // 1. 垂直方向：dy_block = lift_px + gain_y * dy_cursor
    //    其中 dy_cursor = up_y - down_y, dy_block = actual_by - down_y
    let n = samples.len() as f64;
    let dy_pairs: Vec<(f64, f64)> = samples
        .iter()
        .map(|s| (s.up_pos.1 - s.down_pos.1, s.actual_block_center_y - s.down_pos.1))
        .collect();
    let mean_x = dy_pairs.iter().map(|&(x, _)| x).sum::<f64>() / n;
    let mean_y = dy_pairs.iter().map(|&(_, y)| y).sum::<f64>() / n;
    let var_x = dy_pairs.iter().map(|&(x, _)| (x - mean_x).powi(2)).sum::<f64>();
    let cov_xy = dy_pairs
        .iter()
        .map(|&(x, y)| (x - mean_x) * (y - mean_y))
        .sum::<f64>();

    let (gain_y, offset_cells_y) = if samples.len() >= 2 && var_x >= (0.8 * avg_cell_h).powi(2) {
        let fitted_gy = (cov_xy / var_x).clamp(0.8, 2.2);
        let fitted_lift_px = mean_y - fitted_gy * mean_x;
        let fitted_off = (fitted_lift_px / avg_cell_h) as f32;
        (fitted_gy as f32, fitted_off.clamp(-4.0, 1.5))
    } else {
        // 樣本跨度不足：沿用現有 gain_y 反推 lift_offset 中位數
        let gy = current.gain_y.clamp(0.8, 2.2) as f64;
        let mut lifts: Vec<f32> = samples
            .iter()
            .map(|s| {
                let dy_cur = s.up_pos.1 - s.down_pos.1;
                let dy_blk = s.actual_block_center_y - s.down_pos.1;
                ((dy_blk - gy * dy_cur) / s.cell_h.max(1.0)) as f32
            })
            .collect();
        (gy as f32, median_f32(&mut lifts).clamp(-4.0, 1.5))
    };

    // 2. 水平方向（假設零截距）：dx_block = gain_x * dx_cursor
    let dx_pairs: Vec<(f64, f64)> = samples
        .iter()
        .map(|s| (s.up_pos.0 - s.down_pos.0, s.actual_block_center_x - s.down_pos.0))
        .collect();
    let sum_dx2 = dx_pairs.iter().map(|&(dx, _)| dx * dx).sum::<f64>();
    let sum_dx_db = dx_pairs.iter().map(|&(dx, db)| dx * db).sum::<f64>();
    let gain_x = if sum_dx2 >= (1.2 * avg_cell_h).powi(2) {
        (sum_dx_db / sum_dx2).clamp(0.8, 2.2) as f32
    } else {
        // 水平跨度太小時與垂直倍率連動
        gain_y
    };

    let next = AutoDragConfig {
        offset_cells_y,
        gain_x,
        gain_y,
        hold_ms: median_u64(&mut holds).clamp(80, 450),
        duration_ms: median_u64(&mut durations).clamp(120, 800),
        ..current
    };

    let summary = format!(
        "完成 {} 次人工拖曳訓練：offset_y = {:.2} 格、gain = ({:.2}, {:.2})、長壓 = {}ms、拖曳 = {}ms",
        samples.len(),
        next.offset_cells_y,
        next.gain_x,
        next.gain_y,
        next.hold_ms,
        next.duration_ms
    );
    Some((next, summary))
}

/// 讀取目前系統全域游標座標 `(x, y)` 與左鍵是否按下。
#[cfg(target_os = "macos")]
pub fn read_global_pointer_state() -> (f64, f64, bool) {
    use std::ffi::c_void;
    use std::ptr::null;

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
        fn CGEventCreate(source: *const c_void) -> *const c_void;
        fn CGEventGetLocation(event: *const c_void) -> CGPoint;
        fn CGEventSourceButtonState(state_id: u32, button: u32) -> bool;
    }

    const K_CG_EVENT_SOURCE_STATE_COMBINED_SESSION: u32 = 0;
    const K_CG_MOUSE_BUTTON_LEFT: u32 = 0;

    unsafe {
        let ev = CGEventCreate(null());
        let pos = if !ev.is_null() {
            let p = CGEventGetLocation(ev);
            CFRelease(ev);
            (p.x, p.y)
        } else {
            (0.0, 0.0)
        };
        let pressed = CGEventSourceButtonState(
            K_CG_EVENT_SOURCE_STATE_COMBINED_SESSION,
            K_CG_MOUSE_BUTTON_LEFT,
        );
        (pos.0, pos.1, pressed)
    }
}

#[cfg(windows)]
pub fn read_global_pointer_state() -> (f64, f64, bool) {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
    use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;

    unsafe {
        let mut pt = POINT { x: 0, y: 0 };
        let ok = GetCursorPos(&mut pt) != 0;
        let pressed = (GetAsyncKeyState(VK_LBUTTON as i32) as u16 & 0x8000) != 0;
        if ok {
            (pt.x as f64, pt.y as f64, pressed)
        } else {
            (0.0, 0.0, pressed)
        }
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
pub fn read_global_pointer_state() -> (f64, f64, bool) {
    (0.0, 0.0, false)
}

fn point_in_region_with_margin(x: f64, y: f64, r: Region, margin: f64) -> bool {
    x >= r.left as f64 - margin
        && x <= (r.left + r.width) as f64 + margin
        && y >= r.top as f64 - margin
        && y <= (r.top + r.height) as f64 + margin
}

/// 啟動背景執行緒監聽使用者一次人工拖曳（從槽位區拖曳至棋盤區並放開），完成後回傳量測結果。
pub fn spawn_manual_drag_watcher(
    profile: CalibrationProfile,
    target: ManualTrainingTarget,
    pre_board: BoardDetection,
    cancel: Arc<AtomicBool>,
    on_done: Box<dyn FnOnce(ManualTrainEvent) + Send>,
) {
    thread::spawn(move || {
        let board_detector = BoardDetector::default();
        let capturer = ScreenCapturer::new();
        let pre_energy = capturer
            .capture_game_pair(&profile, 1)
            .ok()
            .map(|(_, t_img)| compute_tray_slot_energy(&t_img, target.slot_index));

        let mut was_pressed = read_global_pointer_state().2;
        let mut dragging_from_tray = false;
        let mut down_pos = (0.0f64, 0.0f64);
        let mut down_at = Instant::now();
        let mut first_move_at: Option<Instant> = None;

        let cell_h = target.board_region.height.max(1) as f64 / 8.0;

        while !cancel.load(Ordering::Relaxed) {
            let (x, y, pressed) = read_global_pointer_state();

            if !was_pressed && pressed {
                if point_in_region_with_margin(x, y, target.tray_region, 28.0) {
                    dragging_from_tray = true;
                    down_pos = (x, y);
                    down_at = Instant::now();
                    first_move_at = None;
                }
            } else if pressed && dragging_from_tray {
                if first_move_at.is_none() {
                    let dist = ((x - down_pos.0).powi(2) + (y - down_pos.1).powi(2)).sqrt();
                    if dist >= 6.0 {
                        first_move_at = Some(Instant::now());
                    }
                }
            } else if was_pressed && !pressed && dragging_from_tray {
                dragging_from_tray = false;
                let up_pos = (x, y);
                let up_at = Instant::now();
                let drag_dist = ((up_pos.0 - down_pos.0).powi(2) + (up_pos.1 - down_pos.1).powi(2)).sqrt();
                let near_board_y = up_pos.1 >= target.board_region.top as f64 - 40.0
                    && up_pos.1 <= (target.board_region.top + target.board_region.height) as f64 + 4.5 * cell_h;
                let near_board_x = up_pos.0 >= target.board_region.left as f64 - 40.0
                    && up_pos.0 <= (target.board_region.left + target.board_region.width) as f64 + 40.0;

                if drag_dist >= 30.0 && near_board_x && near_board_y {
                    let move_start = first_move_at.unwrap_or(down_at);
                    let hold_ms = move_start.saturating_duration_since(down_at).as_millis() as u64;
                    let duration_ms = up_at.saturating_duration_since(move_start).as_millis() as u64;

                    // 等待放置動畫落地
                    for _ in 0..19 {
                        if cancel.load(Ordering::Relaxed) {
                            return;
                        }
                        thread::sleep(Duration::from_millis(20));
                    }

                    let event = match capturer.capture_game_pair(&profile, 2) {
                        Ok((b_img, t_img)) => {
                            let post_board = board_detector.detect(&b_img, &profile.colors);
                            let post_e = compute_tray_slot_energy(&t_img, target.slot_index);
                            let tray_emptied = pre_energy.map(|pre_e| {
                                post_e < 0.015 || (pre_e > 0.02 && post_e < pre_e * 0.45)
                            });

                            match compute_sample_from_release(
                                &target,
                                &pre_board,
                                &post_board,
                                tray_emptied,
                                down_pos,
                                up_pos,
                                hold_ms,
                                duration_ms,
                            ) {
                                Ok(sample) => ManualTrainEvent::SampleRecorded(sample),
                                Err(msg) => ManualTrainEvent::RetryNeeded(msg),
                            }
                        }
                        Err(err) => {
                            ManualTrainEvent::RetryNeeded(format!("擷取放開後畫面失敗：{err}"))
                        }
                    };

                    on_done(event);
                    return;
                }
            }

            was_pressed = pressed;
            thread::sleep(Duration::from_millis(12));
        }
    });
}
