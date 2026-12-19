//! 按住不放停頓校正模組（右下角 → 上移 → 左上角，以最右下角突出格作為追蹤基準）。
//!
//! 玩家全程「按住不放」，程式即時追蹤方塊並鎖定已辨識形狀的最右下角突出格，
//! 在每個停頓點自動記錄 `(游標座標, 錨點座標)` 與上移過程中的逐格間距樣本，
//! 最後擬合出高精度仿射映射（`gain_x`, `gain_y`, `offset_cells_y`），
//! 並自動切換為「直接絕對位置拖曳（`FastOpenLoop`）」。

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use crate::automation::manual_trainer::read_global_pointer_state;
use crate::automation::mouse_drag::AutoDragConfig;
use crate::automation::visual_servo::VisualTrackOverlay;
use crate::automation::visual_tracker::{find_bottom_right_anchor, track_dragged_block_with_prior};
use crate::models::{BlockShape, CalibrationProfile, DragMode, Region};

/// 按住不放校正的階段狀態。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HoldAnchorStop {
    WaitGrab,
    BottomRight,
    MoveUp,
    TopLeft,
    Done,
}

impl HoldAnchorStop {
    pub fn index(self) -> usize {
        match self {
            Self::WaitGrab => 0,
            Self::BottomRight => 1,
            Self::MoveUp => 2,
            Self::TopLeft => 3,
            Self::Done => 3,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::WaitGrab => "請在下方槽位按住任一方塊（不要放開）",
            Self::BottomRight => "第 1/3 站：拖到棋盤【右下角】（整個方塊不可超出棋盤，不要放開）並停頓 0.5 秒",
            Self::MoveUp => "第 2/3 站：保持按住【垂直往上移】到棋盤中上方（不可超出頂緣，不要放開）並停頓 0.5 秒",
            Self::TopLeft => "第 3/3 站：保持按住移到棋盤【左上角】（整個方塊不可超出棋盤，不要放開）並停頓 0.5 秒",
            Self::Done => "校正完成",
        }
    }
}

/// 單筆「按住不放」追蹤到的游標 ↔ 最右下角突出格對應樣本。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HoldAnchorSample {
    pub stop: HoldAnchorStop,
    pub start_x: f64,
    pub start_y: f64,
    pub cursor_x: f64,
    pub cursor_y: f64,
    /// 已換算回「整個方塊包圍盒中心」的螢幕 X（供與既有 `compute_drag_points_with_gain` 對齊）。
    pub block_center_x: f64,
    /// 已換算回「整個方塊包圍盒中心」的螢幕 Y。
    pub block_center_y: f64,
    /// 實測「最右下角突出格」的螢幕中心 X。
    pub anchor_x: f64,
    /// 實測「最右下角突出格」的螢幕中心 Y。
    pub anchor_y: f64,
    pub cell_w: f64,
    pub cell_h: f64,
    /// 權重（停頓確認點為 2.0，途中逐格間距採樣為 0.9）。
    pub weight: f64,
}

/// 傳回給 UI 的即時事件。
#[derive(Debug, Clone)]
pub enum HoldCalibEvent {
    StatusUpdate {
        stop: HoldAnchorStop,
        slot_index: Option<usize>,
        shape_name: Option<String>,
        anchor_cell: Option<(i32, i32)>,
        samples_count: usize,
        hold_progress: f32,
        message: String,
    },
    TrackUpdate(VisualTrackOverlay),
    Completed {
        config: AutoDragConfig,
        samples_count: usize,
        summary: String,
    },
    Failed {
        reason: String,
    },
}

/// 將「最右下角突出格」的螢幕中心反推為方塊包圍盒中心。
pub fn block_center_from_anchor(
    anchor_x: f64,
    anchor_y: f64,
    shape: &BlockShape,
    cell_w: f64,
    cell_h: f64,
) -> (f64, f64) {
    let (ar, ac) = find_bottom_right_anchor(shape);
    let sw = shape.width().max(1) as f64;
    let sh = shape.height().max(1) as f64;
    let dx = (sw * 0.5 - (ac as f64 + 0.5)) * cell_w;
    let dy = (sh * 0.5 - (ar as f64 + 0.5)) * cell_h;
    (anchor_x + dx, anchor_y + dy)
}

/// 依據按住不放校正收集的樣本，加權最小平方法擬合 `(gain_x, gain_y, offset_cells_y)`，
/// 並自動將模式設為 `DragMode::FastOpenLoop`（絕對位置直達）。
pub fn fit_hold_anchor_samples(
    samples: &[HoldAnchorSample],
    base_config: AutoDragConfig,
) -> Option<(AutoDragConfig, String)> {
    if samples.len() < 2 {
        return None;
    }

    let avg_cell_w =
        (samples.iter().map(|s| s.cell_w).sum::<f64>() / samples.len() as f64).max(1.0);
    let avg_cell_h =
        (samples.iter().map(|s| s.cell_h).sum::<f64>() / samples.len() as f64).max(1.0);

    // 1. 垂直方向：dy_block = lift_px + gain_y * dy_cursor
    let mut sw = 0.0_f64;
    let mut sx = 0.0_f64;
    let mut sy = 0.0_f64;
    for s in samples {
        let w = s.weight.max(0.1);
        let dx = s.cursor_y - s.start_y;
        let dy = s.block_center_y - s.start_y;
        sw += w;
        sx += w * dx;
        sy += w * dy;
    }
    let mx = sx / sw;
    let my = sy / sw;
    let mut var_x = 0.0_f64;
    let mut cov_xy = 0.0_f64;
    for s in samples {
        let w = s.weight.max(0.1);
        let dx = (s.cursor_y - s.start_y) - mx;
        let dy = (s.block_center_y - s.start_y) - my;
        var_x += w * dx * dx;
        cov_xy += w * dx * dy;
    }

    let (gain_y, offset_cells_y) = if var_x >= (0.8 * avg_cell_h).powi(2) * (sw / samples.len() as f64) {
        let gy = (cov_xy / var_x).clamp(0.75, 2.3);
        let lift_px = my - gy * mx;
        let off = (lift_px / avg_cell_h).clamp(-4.2, 1.5);
        (gy as f32, off as f32)
    } else {
        let gy = base_config.gain_y.clamp(0.75, 2.3) as f64;
        let off = ((my - gy * mx) / avg_cell_h).clamp(-4.2, 1.5);
        (gy as f32, off as f32)
    };

    // 2. 水平方向：dx_block = gain_x * dx_cursor（零截距加權最小平方法）
    let mut sum_x2 = 0.0_f64;
    let mut sum_xy = 0.0_f64;
    let mut min_cx = f64::INFINITY;
    let mut max_cx = f64::NEG_INFINITY;
    for s in samples {
        let w = s.weight.max(0.1);
        let dx = s.cursor_x - s.start_x;
        let dy = s.block_center_x - s.start_x;
        sum_x2 += w * dx * dx;
        sum_xy += w * dx * dy;
        min_cx = min_cx.min(s.anchor_x);
        max_cx = max_cx.max(s.anchor_x);
    }

    let span_x_cells = if max_cx > min_cx {
        (max_cx - min_cx) / avg_cell_w
    } else {
        0.0
    };

    let gain_x = if span_x_cells >= 1.2 && sum_x2 > 1e-3 {
        (sum_xy / sum_x2).clamp(0.75, 2.3) as f32
    } else {
        gain_y
    };

    let stop_count = samples
        .iter()
        .filter(|s| s.weight >= 1.5)
        .count();
    let step_count = samples.len().saturating_sub(stop_count);

    let next = AutoDragConfig {
        gain_x,
        gain_y,
        offset_cells_y,
        mode: DragMode::FastOpenLoop,
        ..base_config
    };

    let summary = format!(
        "按住不放校正完成（{} 停頓點 + {} 格間距樣本）→ gain=({:.2}, {:.2}), offset_y={:+.2} 格，已切換為絕對位置直達",
        stop_count, step_count, next.gain_x, next.gain_y, next.offset_cells_y
    );
    Some((next, summary))
}

/// 啟動「按住不放停頓校正」背景監聽執行緒。
pub fn spawn_hold_anchor_calibration(
    profile: CalibrationProfile,
    board_region: Region,
    tray_region: Region,
    tray_shapes: [Option<BlockShape>; 3],
    base_config: AutoDragConfig,
    cancel: Arc<AtomicBool>,
    tx: Sender<HoldCalibEvent>,
) {
    thread::spawn(move || {
        use crate::capture::screen_capture::ScreenCapturer;

        let capturer = ScreenCapturer::new();
        let cell_w = board_region.width.max(1) as f64 / 8.0;
        let cell_h = board_region.height.max(1) as f64 / 8.0;

        let Ok(baseline_board) = capturer.capture_region(board_region) else {
            let _ = tx.send(HoldCalibEvent::Failed {
                reason: "無法擷取棋盤基準畫面，請確認已框選棋盤與授權螢幕錄製".to_string(),
            });
            return;
        };

        let _ = tx.send(HoldCalibEvent::StatusUpdate {
            stop: HoldAnchorStop::WaitGrab,
            slot_index: None,
            shape_name: None,
            anchor_cell: None,
            samples_count: 0,
            hold_progress: 0.0,
            message: HoldAnchorStop::WaitGrab.label().to_string(),
        });

        let slot_w = tray_region.width.max(1) as f64 / 3.0;
        let overall_deadline = Instant::now() + Duration::from_secs(90);

        // 1. 等待使用者在下方槽位區按下左鍵抓起任一方塊
        let (slot_idx, shape, start_x, start_y) = loop {
            if cancel.load(Ordering::Relaxed) {
                let _ = tx.send(HoldCalibEvent::Failed {
                    reason: "已取消按住不放校正".to_string(),
                });
                return;
            }
            if Instant::now() >= overall_deadline {
                let _ = tx.send(HoldCalibEvent::Failed {
                    reason: "等待抓取逾時（90 秒）".to_string(),
                });
                return;
            }

            let (px, py, pressed) = read_global_pointer_state();
            if pressed {
                let in_tray_x = px >= tray_region.left as f64 - 20.0
                    && px <= (tray_region.left + tray_region.width) as f64 + 20.0;
                let in_tray_y = py >= tray_region.top as f64 - 20.0
                    && py <= (tray_region.top + tray_region.height) as f64 + 20.0;
                if in_tray_x && in_tray_y {
                    let raw_slot = ((px - tray_region.left as f64) / slot_w).floor() as isize;
                    let idx = raw_slot.clamp(0, 2) as usize;
                    if let Some(s) = tray_shapes[idx].clone() {
                        let sx = tray_region.left as f64 + (idx as f64 + 0.5) * slot_w;
                        let sy = tray_region.top as f64 + tray_region.height.max(1) as f64 * 0.5;
                        break (idx, s, sx, sy);
                    }
                }
            }
            thread::sleep(Duration::from_millis(20));
        };

        let anchor_cell = find_bottom_right_anchor(&shape);
        let mut stop = HoldAnchorStop::BottomRight;
        let mut samples: Vec<HoldAnchorSample> = Vec::new();
        let mut last_tracked_center: Option<(f64, f64)> = None;
        let mut last_checkpoint_anchor: Option<(f64, f64)> = None;
        let mut stable_cursor: Option<(f64, f64)> = None;
        let mut stable_since: Option<Instant> = None;
        let mut stop_anchor_ref: Option<(f64, f64)> = None;
        let hold_needed = Duration::from_millis(550);

        let _ = tx.send(HoldCalibEvent::StatusUpdate {
            stop,
            slot_index: Some(slot_idx),
            shape_name: Some(shape.name.clone()),
            anchor_cell: Some(anchor_cell),
            samples_count: 0,
            hold_progress: 0.0,
            message: format!(
                "已鎖定槽位 {} ({})，最右下基準格=({}, {})｜{}",
                slot_idx + 1,
                shape.name,
                anchor_cell.0,
                anchor_cell.1,
                stop.label()
            ),
        });

        while stop != HoldAnchorStop::Done {
            if cancel.load(Ordering::Relaxed) {
                let _ = tx.send(HoldCalibEvent::Failed {
                    reason: "已取消按住不放校正".to_string(),
                });
                return;
            }
            if Instant::now() >= overall_deadline {
                break;
            }

            let (px, py, pressed) = read_global_pointer_state();
            if !pressed {
                // 若已經收集到足夠樣本則直接擬合完成，否則提醒不可放開
                if samples.iter().filter(|s| s.weight >= 1.5).count() >= 2 {
                    break;
                }
                let _ = tx.send(HoldCalibEvent::Failed {
                    reason: "偵測到放開滑鼠，校正中請全程按住不放，再試一次".to_string(),
                });
                return;
            }

            let curr_b = match capturer.capture_region(board_region) {
                Ok(img) => img,
                Err(_) => {
                    thread::sleep(Duration::from_millis(45));
                    continue;
                }
            };

            let tracked = track_dragged_block_with_prior(
                &baseline_board,
                &curr_b,
                &shape,
                &profile.colors,
                last_tracked_center,
            )
            .or_else(|| {
                // 若使用者移動較快超過先驗距離，容許退回無先驗重新鎖定
                track_dragged_block_with_prior(
                    &baseline_board,
                    &curr_b,
                    &shape,
                    &profile.colors,
                    None,
                )
            });

            let Some(st) = tracked else {
                stable_since = None;
                let _ = tx.send(HoldCalibEvent::StatusUpdate {
                    stop,
                    slot_index: Some(slot_idx),
                    shape_name: Some(shape.name.clone()),
                    anchor_cell: Some(anchor_cell),
                    samples_count: samples.len(),
                    hold_progress: 0.0,
                    message: format!("尚未偵測到方塊完整進入棋盤內｜{}", stop.label()),
                });
                thread::sleep(Duration::from_millis(50));
                continue;
            };

            last_tracked_center = Some((st.center_x_px, st.center_y_px));
            let (ax, ay) = st.bottom_right_anchor_screen_pos(&shape, board_region);
            let (bcx, bcy) = block_center_from_anchor(ax, ay, &shape, cell_w, cell_h);

            // 檢查方塊是否完整在棋盤範圍內（容許 0.25 格邊緣誤差）
            let (r_min, c_min, r_max, c_max) = st.bbox_cells;
            let inside_board =
                r_min >= -0.25 && c_min >= -0.25 && r_max <= 8.25 && c_max <= 8.25;

            // 即時推送追蹤覆蓋層到 UI 棋盤
            let _ = tx.send(HoldCalibEvent::TrackUpdate(VisualTrackOverlay {
                row_f: st.row_f,
                col_f: st.col_f,
                bbox_cells: st.bbox_cells,
                detected_scale: st.detected_scale,
                target_row: st.row_f.round().clamp(0.0, 7.0) as usize,
                target_col: st.col_f.round().clamp(0.0, 7.0) as usize,
                shape: shape.clone(),
                aligned_streak: if inside_board { 1 } else { 0 },
                err_cells: (0.0, 0.0),
                status_text: format!(
                    "⚓ 右下基準格 ({:.2},{:.2})｜縮放 {:.2}x{}",
                    (ay - board_region.top as f64) / cell_h,
                    (ax - board_region.left as f64) / cell_w,
                    st.detected_scale,
                    if inside_board { "" } else { "｜⚠️超出棋盤" }
                ),
            }));

            // 途中逐格間距採樣（每移動 ≥ 0.85 格自動記錄一筆）
            if inside_board && stop != HoldAnchorStop::BottomRight {
                let far_enough = last_checkpoint_anchor.is_none_or(|(lx, ly)| {
                    (((ax - lx) / cell_w).powi(2) + ((ay - ly) / cell_h).powi(2)).sqrt() >= 0.85
                });
                if far_enough {
                    samples.push(HoldAnchorSample {
                        stop,
                        start_x,
                        start_y,
                        cursor_x: px,
                        cursor_y: py,
                        block_center_x: bcx,
                        block_center_y: bcy,
                        anchor_x: ax,
                        anchor_y: ay,
                        cell_w,
                        cell_h,
                        weight: 0.9,
                    });
                    last_checkpoint_anchor = Some((ax, ay));
                }
            }

            // 檢查游標是否停頓穩定（容許 ±6px 抖動）且位置與上一站拉開足夠距離
            let moved_from_prev_stop = stop_anchor_ref.is_none_or(|(rx, ry)| match stop {
                HoldAnchorStop::MoveUp => (ry - ay) >= cell_h * 1.4,
                HoldAnchorStop::TopLeft => {
                    (((rx - ax) / cell_w).powi(2) + ((ry - ay) / cell_h).powi(2)).sqrt() >= 1.8
                }
                _ => true,
            });

            if inside_board && moved_from_prev_stop {
                let steady = stable_cursor.is_some_and(|(sx, sy)| {
                    (px - sx).abs() <= 6.0 && (py - sy).abs() <= 6.0
                });
                if steady {
                    let since = *stable_since.get_or_insert_with(Instant::now);
                    let prog = (since.elapsed().as_secs_f32() / hold_needed.as_secs_f32())
                        .clamp(0.0, 1.0);
                    let _ = tx.send(HoldCalibEvent::StatusUpdate {
                        stop,
                        slot_index: Some(slot_idx),
                        shape_name: Some(shape.name.clone()),
                        anchor_cell: Some(anchor_cell),
                        samples_count: samples.len(),
                        hold_progress: prog,
                        message: format!("請保持穩定不要動... {:.0}%", prog * 100.0),
                    });

                    if since.elapsed() >= hold_needed {
                        samples.push(HoldAnchorSample {
                            stop,
                            start_x,
                            start_y,
                            cursor_x: px,
                            cursor_y: py,
                            block_center_x: bcx,
                            block_center_y: bcy,
                            anchor_x: ax,
                            anchor_y: ay,
                            cell_w,
                            cell_h,
                            weight: 2.0,
                        });
                        last_checkpoint_anchor = Some((ax, ay));
                        stop_anchor_ref = Some((ax, ay));
                        stable_since = None;
                        stable_cursor = None;

                        stop = match stop {
                            HoldAnchorStop::BottomRight => HoldAnchorStop::MoveUp,
                            HoldAnchorStop::MoveUp => HoldAnchorStop::TopLeft,
                            _ => HoldAnchorStop::Done,
                        };

                        if stop != HoldAnchorStop::Done {
                            let _ = tx.send(HoldCalibEvent::StatusUpdate {
                                stop,
                                slot_index: Some(slot_idx),
                                shape_name: Some(shape.name.clone()),
                                anchor_cell: Some(anchor_cell),
                                samples_count: samples.len(),
                                hold_progress: 0.0,
                                message: format!("✅ 已記錄！下一步：{}", stop.label()),
                            });
                        }
                    }
                } else {
                    stable_cursor = Some((px, py));
                    stable_since = Some(Instant::now());
                    let _ = tx.send(HoldCalibEvent::StatusUpdate {
                        stop,
                        slot_index: Some(slot_idx),
                        shape_name: Some(shape.name.clone()),
                        anchor_cell: Some(anchor_cell),
                        samples_count: samples.len(),
                        hold_progress: 0.0,
                        message: stop.label().to_string(),
                    });
                }
            } else {
                stable_since = None;
                stable_cursor = Some((px, py));
                let hint = if !inside_board {
                    "⚠️ 請把整個方塊移回棋盤裡面（不要超過棋盤邊緣）"
                } else {
                    stop.label()
                };
                let _ = tx.send(HoldCalibEvent::StatusUpdate {
                    stop,
                    slot_index: Some(slot_idx),
                    shape_name: Some(shape.name.clone()),
                    anchor_cell: Some(anchor_cell),
                    samples_count: samples.len(),
                    hold_progress: 0.0,
                    message: hint.to_string(),
                });
            }

            thread::sleep(Duration::from_millis(55));
        }

        if let Some((config, summary)) = fit_hold_anchor_samples(&samples, base_config) {
            let _ = tx.send(HoldCalibEvent::Completed {
                config,
                samples_count: samples.len(),
                summary,
            });
        } else {
            let _ = tx.send(HoldCalibEvent::Failed {
                reason: "有效樣本不足，請確認整個方塊停留在棋盤內並依指示停頓".to_string(),
            });
        }
    });
}
