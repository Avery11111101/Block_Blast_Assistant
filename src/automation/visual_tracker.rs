//! 拖曳中浮空方塊視覺追蹤與閉迴路參數擬合模組（純跨平台運算）。
//!
//! 透過「幀差浮空主體偵測」與「棋盤格內變動 / 預覽陰影匹配」雙重特徵融合，
//! 即時估測正在拖曳的方塊於 8×8 棋盤內的中心位置與格位，並支援以最小平方法
//! 擬合位移放大倍率（`gain_x`、`gain_y`）與抓取垂直偏移（`offset_cells_y`）。

use crate::automation::mouse_drag::AutoDragConfig;
use crate::models::{BlockShape, ColorCalibration, Region};
use crate::vision::color_model::lab_distance_scalar;
use crate::vision::img::{bgr_to_lab, connected_components_8, morph_open, BgrImage, MaskImage};

/// 單幀追蹤到的浮空方塊狀態。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TrackedBlockState {
    /// 浮空方塊包圍盒中心相對於棋盤左上角的像素 X。
    pub center_x_px: f64,
    /// 浮空方塊包圍盒中心相對於棋盤左上角的像素 Y。
    pub center_y_px: f64,
    /// 浮空方塊左上角對應的浮點列座標（0..=7）。
    pub row_f: f64,
    /// 浮空方塊左上角對應的浮點欄座標（0..=7）。
    pub col_f: f64,
    /// 浮空方塊包圍盒在棋盤格座標中的 `(r_min, c_min, r_max, c_max)`。
    pub bbox_cells: (f64, f64, f64, f64),
    /// 實測浮空方塊寬高相對於標準棋盤單格尺寸的縮放倍率（約 1.0 表示與棋盤等大）。
    pub detected_scale: f64,
    /// 偵測信心度（0.0..=1.0）。
    pub confidence: f32,
    /// 是否由幀差主體與格內預覽雙重特徵同時確認。
    pub dual_confirmed: bool,
    /// 幀差浮空主體覆蓋的像素數量（用於診斷是否真正抓起方塊）。
    pub blob_area_px: usize,
}

impl TrackedBlockState {
    /// 回傳浮空方塊中心在螢幕絕對座標上的位置。
    pub fn screen_center(&self, board_region: Region) -> (f64, f64) {
        (
            board_region.left as f64 + self.center_x_px,
            board_region.top as f64 + self.center_y_px,
        )
    }

    /// 依已辨識形狀的最右下角突出格，換算該格中心在螢幕上的絕對座標。
    pub fn bottom_right_anchor_screen_pos(
        &self,
        shape: &BlockShape,
        board_region: Region,
    ) -> (f64, f64) {
        let cell_w = board_region.width.max(1) as f64 / 8.0;
        let cell_h = board_region.height.max(1) as f64 / 8.0;
        let (ar, ac) = find_bottom_right_anchor(shape);
        (
            board_region.left as f64 + (self.col_f + ac as f64 + 0.5) * cell_w,
            board_region.top as f64 + (self.row_f + ar as f64 + 0.5) * cell_h,
        )
    }
}

/// 找出方塊形狀中「最突出右下角」的那一顆格子 `(row, col)`。
/// 優先最大化 `row + col`，平手時優先較右（`col` 較大），再優先較下（`row` 較大）。
pub fn find_bottom_right_anchor(shape: &BlockShape) -> (i32, i32) {
    shape
        .cells
        .iter()
        .copied()
        .max_by_key(|&(r, c)| (r + c, c, r))
        .unwrap_or((0, 0))
}

/// 閉迴路過程中收集的單筆游標-方塊對應樣本。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ServoSample {
    pub start_x: f64,
    pub start_y: f64,
    pub cursor_x: f64,
    pub cursor_y: f64,
    pub block_center_x: f64,
    pub block_center_y: f64,
    pub cell_h: f64,
    /// 樣本權重（落地驗證樣本權重較高，晃動探測次之）。
    pub weight: f64,
}

/// 透過「拖曳中 vs 拖曳前基準圖」的雙重特徵追蹤浮空方塊位置（無先驗位置版本）。
pub fn track_dragged_block(
    baseline_board: &BgrImage,
    current_board: &BgrImage,
    shape: &BlockShape,
    colors: &ColorCalibration,
) -> Option<TrackedBlockState> {
    track_dragged_block_with_prior(baseline_board, current_board, shape, colors, None)
}

/// 透過「拖曳中 vs 拖曳前基準圖」的雙重特徵追蹤浮空方塊位置，
/// 並支援傳入上一幀預測中心座標 `predicted_center_px` 以抵抗整排消行預覽發光干擾。
pub fn track_dragged_block_with_prior(
    baseline_board: &BgrImage,
    current_board: &BgrImage,
    shape: &BlockShape,
    colors: &ColorCalibration,
    predicted_center_px: Option<(f64, f64)>,
) -> Option<TrackedBlockState> {
    if baseline_board.is_empty()
        || current_board.is_empty()
        || baseline_board.width != current_board.width
        || baseline_board.height != current_board.height
        || shape.cells.is_empty()
    {
        return None;
    }

    let w = baseline_board.width;
    let h = baseline_board.height;
    let cell_w = w as f64 / 8.0;
    let cell_h = h as f64 / 8.0;
    let shape_w = shape.width().max(1) as f64;
    let shape_h = shape.height().max(1) as f64;

    let base_lab = bgr_to_lab(baseline_board);
    let curr_lab = bgr_to_lab(current_board);

    // 1. 幀差浮空主體偵測（過濾異常縮放碎片與巨大消行黏合塊）
    let diff_threshold = (colors.board_delta_threshold * 0.72).max(16.0);
    let mut diff_data = vec![0u8; w * h];
    for y in 0..h {
        for x in 0..w {
            let d = lab_distance_scalar(base_lab.get(x, y), curr_lab.get(x, y));
            if d >= diff_threshold {
                diff_data[y * w + x] = 255;
            }
        }
    }
    let raw_mask = MaskImage {
        width: w,
        height: h,
        data: diff_data,
    };
    let clean_mask = morph_open(&raw_mask, 3);
    let (labels, areas) = connected_components_8(&clean_mask);

    let one_cell_area = cell_w * cell_h;
    let expected_area = (shape.size().max(1) as f64) * one_cell_area;
    let min_area = (expected_area * 0.45).max(one_cell_area * 0.45).max(12.0) as usize;
    let max_area = (expected_area * 1.65).max(one_cell_area * 1.8) as usize;

    // (score, cx, cy, area, min_x, min_y, max_x, max_y)
    let mut best_blob: Option<(f64, f64, f64, usize, usize, usize, usize, usize)> = None;
    for (label_id, &area) in areas.iter().enumerate().skip(1) {
        if area < min_area || area > max_area {
            continue;
        }
        let target_label = label_id as u32;
        let mut min_x = w;
        let mut max_x = 0usize;
        let mut min_y = h;
        let mut max_y = 0usize;
        for y in 0..h {
            let row_off = y * w;
            for x in 0..w {
                if labels[row_off + x] == target_label {
                    if x < min_x {
                        min_x = x;
                    }
                    if x > max_x {
                        max_x = x;
                    }
                    if y < min_y {
                        min_y = y;
                    }
                    if y > max_y {
                        max_y = y;
                    }
                }
            }
        }
        if min_x > max_x || min_y > max_y {
            continue;
        }
        let bw_cells = (max_x - min_x + 1) as f64 / cell_w;
        let bh_cells = (max_y - min_y + 1) as f64 / cell_h;
        let scale_w = bw_cells / shape_w;
        let scale_h = bh_cells / shape_h;
        // 拒絕明顯不是目標形狀的碎片（例如 0.51x 小區塊）或被消行預覽黏合的寬塊（例如 1.24x）
        if !(0.78..=1.22).contains(&scale_w) || !(0.78..=1.22).contains(&scale_h) {
            continue;
        }

        let cx = (min_x + max_x + 1) as f64 * 0.5;
        let cy = (min_y + max_y + 1) as f64 * 0.5;

        // 若有上一幀預測位置，拒絕瞬間跳躍超過 2.4 格的異常候選
        let prior_penalty = if let Some((pcx, pcy)) = predicted_center_px {
            let dist_cells =
                (((cx - pcx) / cell_w).powi(2) + ((cy - pcy) / cell_h).powi(2)).sqrt();
            if dist_cells > 2.4 {
                continue;
            }
            1.0 + dist_cells * 0.85
        } else {
            1.0
        };

        // 優先選擇面積與寬高比例皆接近預期方塊大小的突出區塊
        let area_ratio = (area as f64 / expected_area.max(1.0)).clamp(0.1, 4.0);
        let ratio_penalty = area_ratio.ln().abs() * 0.45
            + ((scale_w - 1.0).abs() + (scale_h - 1.0).abs()) * 0.45;
        let score = (area as f64) / ((1.0 + ratio_penalty) * prior_penalty);
        if best_blob
            .as_ref()
            .is_none_or(|(s, _, _, _, _, _, _, _)| score > *s)
        {
            best_blob = Some((score, cx, cy, area, min_x, min_y, max_x, max_y));
        }
    }

    // 2. 棋盤格內變動 / 預覽陰影滑動視窗匹配（含抗整排消行預覽與先驗距離過濾）
    let preview_hit = detect_preview_cell_center(
        &base_lab,
        &curr_lab,
        shape,
        diff_threshold,
        predicted_center_px,
    );

    // 3. 雙重特徵融合
    let (final_cx, final_cy, confidence, dual_confirmed, blob_area_px, bbox_cells, detected_scale) =
        match (best_blob, preview_hit) {
            (Some((_, bcx, bcy, area, min_x, min_y, max_x, max_y)), Some((pcx, pcy, p_score))) => {
                let bw_cells = ((max_x - min_x + 1) as f64 / cell_w).max(0.2);
                let bh_cells = ((max_y - min_y + 1) as f64 / cell_h).max(0.2);
                let scale = (((bw_cells / shape_w) + (bh_cells / shape_h)) * 0.5).clamp(0.4, 2.0);
                let bbox = (
                    min_y as f64 / cell_h,
                    min_x as f64 / cell_w,
                    (max_y + 1) as f64 / cell_h,
                    (max_x + 1) as f64 / cell_w,
                );
                let dist_cells =
                    (((bcx - pcx) / cell_w).powi(2) + ((bcy - pcy) / cell_h).powi(2)).sqrt();
                if dist_cells <= 1.0 {
                    // 兩者一致時以加權平均抑制浮空陰影或格線偏移
                    let cx = bcx * 0.65 + pcx * 0.35;
                    let cy = bcy * 0.65 + pcy * 0.35;
                    let conf = (0.75
                        + 0.25 * (1.0 - dist_cells as f32).clamp(0.0, 1.0)
                        + 0.1 * p_score)
                        .clamp(0.0, 1.0);
                    (cx, cy, conf, true, area, bbox, scale)
                } else {
                    // 若距離較遠，優先採信主體連通區塊
                    (bcx, bcy, 0.72, false, area, bbox, scale)
                }
            }
            (Some((_, bcx, bcy, area, min_x, min_y, max_x, max_y)), None) => {
                let bw_cells = ((max_x - min_x + 1) as f64 / cell_w).max(0.2);
                let bh_cells = ((max_y - min_y + 1) as f64 / cell_h).max(0.2);
                let scale = (((bw_cells / shape_w) + (bh_cells / shape_h)) * 0.5).clamp(0.4, 2.0);
                let bbox = (
                    min_y as f64 / cell_h,
                    min_x as f64 / cell_w,
                    (max_y + 1) as f64 / cell_h,
                    (max_x + 1) as f64 / cell_w,
                );
                (bcx, bcy, 0.68, false, area, bbox, scale)
            }
            (None, Some((pcx, pcy, p_score))) if p_score >= 0.55 => {
                let r_min = (pcy / cell_h) - shape_h * 0.5;
                let c_min = (pcx / cell_w) - shape_w * 0.5;
                let bbox = (r_min, c_min, r_min + shape_h, c_min + shape_w);
                (
                    pcx,
                    pcy,
                    (0.55 + p_score * 0.3).clamp(0.0, 0.88),
                    false,
                    0,
                    bbox,
                    1.0,
                )
            }
            _ => return None,
        };

    // 依據實測縮放倍率修正網格左上角估測
    let effective_w = shape_w * detected_scale.clamp(0.90, 1.10);
    let effective_h = shape_h * detected_scale.clamp(0.90, 1.10);
    let row_f = (final_cy / cell_h) - effective_h * 0.5;
    let col_f = (final_cx / cell_w) - effective_w * 0.5;

    Some(TrackedBlockState {
        center_x_px: final_cx,
        center_y_px: final_cy,
        row_f,
        col_f,
        bbox_cells,
        detected_scale,
        confidence,
        dual_confirmed,
        blob_area_px,
    })
}

/// 計算 8×8 每格中央 45% 核心區域相對於基準圖的 LAB 變動，並以形狀遮罩做滑動視窗匹配。
/// 內建整排消行預覽染色偵測與上一幀位置先驗加權，避免方塊靠近目標格觸發整排發光時誤抓別格。
fn detect_preview_cell_center(
    base_lab: &crate::vision::img::LabImage,
    curr_lab: &crate::vision::img::LabImage,
    shape: &BlockShape,
    diff_threshold: f32,
    predicted_center_px: Option<(f64, f64)>,
) -> Option<(f64, f64, f32)> {
    let w = base_lab.width;
    let h = base_lab.height;
    let margin = 0.275_f32;
    let mut cell_delta = [[0.0_f32; 8]; 8];

    for (r, row_arr) in cell_delta.iter_mut().enumerate() {
        let y0 = (((r as f32 + margin) * h as f32 / 8.0) as usize).min(h - 1);
        let y1 = ((((r as f32 + 1.0 - margin) * h as f32 / 8.0) as usize).max(y0 + 1)).min(h);
        for (c, cell_val) in row_arr.iter_mut().enumerate() {
            let x0 = (((c as f32 + margin) * w as f32 / 8.0) as usize).min(w - 1);
            let x1 = ((((c as f32 + 1.0 - margin) * w as f32 / 8.0) as usize).max(x0 + 1)).min(w);

            let mut sum = 0.0_f32;
            let mut cnt = 0usize;
            for y in y0..y1 {
                for x in x0..x1 {
                    sum += lab_distance_scalar(base_lab.get(x, y), curr_lab.get(x, y));
                    cnt += 1;
                }
            }
            if cnt > 0 {
                *cell_val = sum / cnt as f32;
            }
        }
    }

    let sh = shape.height();
    let sw = shape.width();
    if sh == 0 || sw == 0 || sh > 8 || sw > 8 {
        return None;
    }

    let cell_w = w as f64 / 8.0;
    let cell_h = h as f64 / 8.0;

    // 偵測是否出現整列 / 整欄的消行預覽發光效果（高變動格數 >= 6）
    let preview_min = (diff_threshold * 0.45).max(8.0);
    let strong_min = (diff_threshold * 0.78).max(14.0);
    let mut row_strong = [false; 8];
    let mut col_strong = [false; 8];
    for r in 0..8 {
        let count = (0..8).filter(|&c| cell_delta[r][c] >= strong_min).count();
        if count >= 6 && sw < 6 {
            row_strong[r] = true;
        }
    }
    for c in 0..8 {
        let count = (0..8).filter(|&r| cell_delta[r][c] >= strong_min).count();
        if count >= 6 && sh < 6 {
            col_strong[c] = true;
        }
    }

    let shape_len = shape.cells.len() as f32;
    let mut best: Option<(f32, usize, usize)> = None;

    for r0 in 0..=(8 - sh) {
        for c0 in 0..=(8 - sw) {
            let cx = (c0 as f64 + sw as f64 * 0.5) * cell_w;
            let cy = (r0 as f64 + sh as f64 * 0.5) * cell_h;

            let dist_penalty = if let Some((pcx, pcy)) = predicted_center_px {
                let d = (((cx - pcx) / cell_w).powi(2) + ((cy - pcy) / cell_h).powi(2)).sqrt();
                if d > 2.6 {
                    continue;
                }
                1.0 / (1.0 + d as f32 * 0.65)
            } else {
                1.0
            };

            let mut hit_sum = 0.0_f32;
            let mut min_cell = f32::MAX;
            let mut preview_overlap = 0usize;
            for &(dr, dc) in &shape.cells {
                let rr = r0 + dr as usize;
                let cc = c0 + dc as usize;
                let d = cell_delta[rr][cc];
                hit_sum += d.min(diff_threshold * 1.6);
                if d < min_cell {
                    min_cell = d;
                }
                if row_strong[rr] || col_strong[cc] {
                    preview_overlap += 1;
                }
            }
            if min_cell < preview_min {
                continue;
            }
            // 若沒有先驗位置且整塊都落在整排消行預覽亮光帶內，略微降權以免誤選舊排
            let line_penalty = if predicted_center_px.is_none() && preview_overlap == shape.cells.len() {
                0.75
            } else {
                1.0
            };
            let avg_score = ((hit_sum / shape_len) / (diff_threshold * 1.4).max(1.0))
                * dist_penalty
                * line_penalty;
            if best.as_ref().is_none_or(|(s, _, _)| avg_score > *s) {
                best = Some((avg_score, r0, c0));
            }
        }
    }

    let (score, r0, c0) = best?;
    let cx = (c0 as f64 + sw as f64 * 0.5) * cell_w;
    let cy = (r0 as f64 + sh as f64 * 0.5) * cell_h;
    Some((cx, cy, score.clamp(0.0, 1.0)))
}

/// 單軸加權最小平方法線性回歸：`y = gain * x + intercept`。
fn weighted_linear_fit(points: &[(f64, f64, f64)]) -> Option<(f64, f64)> {
    let mut sw = 0.0_f64;
    let mut sx = 0.0_f64;
    let mut sy = 0.0_f64;
    for &(x, y, w) in points {
        sw += w;
        sx += w * x;
        sy += w * y;
    }
    if sw <= 1e-6 {
        return None;
    }
    let mx = sx / sw;
    let my = sy / sw;
    let mut var_x = 0.0_f64;
    let mut cov_xy = 0.0_f64;
    for &(x, y, w) in points {
        let dx = x - mx;
        let dy = y - my;
        var_x += w * dx * dx;
        cov_xy += w * dx * dy;
    }
    if var_x < 120.0 {
        return None;
    }
    let gain = cov_xy / var_x;
    let intercept = my - gain * mx;
    Some((gain, intercept))
}

/// 由閉迴路追蹤與落地樣本擬合 `gain_x`、`gain_y` 與 `offset_cells_y`。
pub fn fit_servo_samples(
    samples: &[ServoSample],
    base_config: AutoDragConfig,
) -> Option<AutoDragConfig> {
    if samples.is_empty() {
        return None;
    }

    let mut x_pts = Vec::with_capacity(samples.len());
    let mut y_pts = Vec::with_capacity(samples.len());
    let mut avg_cell_h = 0.0_f64;
    let mut weight_sum = 0.0_f64;

    for s in samples {
        let w = s.weight.max(0.1);
        x_pts.push((s.cursor_x - s.start_x, s.block_center_x - s.start_x, w));
        y_pts.push((s.cursor_y - s.start_y, s.block_center_y - s.start_y, w));
        avg_cell_h += s.cell_h.max(1.0) * w;
        weight_sum += w;
    }
    let cell_h = (avg_cell_h / weight_sum.max(1e-6)).max(1.0);

    let gain_x = weighted_linear_fit(&x_pts)
        .map(|(gx, _)| (gx as f32).clamp(0.8, 2.2))
        .unwrap_or(base_config.gain_x.clamp(0.8, 2.2));

    let (gain_y, offset_cells_y) = if let Some((gy, intercept_y)) = weighted_linear_fit(&y_pts) {
        let clamped_gy = (gy as f32).clamp(0.8, 2.2);
        let offset = (intercept_y / cell_h) as f32;
        (clamped_gy, offset.clamp(-4.5, 0.5))
    } else {
        // 垂直跨度不足時，固定基準 gain_y 反推加權平均偏移
        let gy = base_config.gain_y.clamp(0.8, 2.2) as f64;
        let mut off_sum = 0.0_f64;
        for s in samples {
            let w = s.weight.max(0.1);
            let lift_px = (s.block_center_y - s.start_y) - gy * (s.cursor_y - s.start_y);
            off_sum += (lift_px / s.cell_h.max(1.0)) * w;
        }
        let offset = ((off_sum / weight_sum.max(1e-6)) as f32).clamp(-4.5, 0.5);
        (base_config.gain_y.clamp(0.8, 2.2), offset)
    };

    Some(AutoDragConfig {
        gain_x,
        gain_y,
        offset_cells_y,
        ..base_config
    })
}

/// 邊放邊校準（EMA 指數移動平均平滑更新）：當單步落地驗證精準命中時，
/// 以溫和權重 `alpha`（預設 0.25）吸收最新樣本，避免單次雜訊造成參數震盪。
pub fn blend_online_calibration(
    current: AutoDragConfig,
    samples: &[ServoSample],
    alpha: f32,
) -> Option<AutoDragConfig> {
    let fitted = fit_servo_samples(samples, current)?;
    let a = alpha.clamp(0.05, 0.6);
    let keep = 1.0 - a;
    Some(AutoDragConfig {
        gain_x: (current.gain_x * keep + fitted.gain_x * a).clamp(0.8, 2.2),
        gain_y: (current.gain_y * keep + fitted.gain_y * a).clamp(0.8, 2.2),
        offset_cells_y: (current.offset_cells_y * keep + fitted.offset_cells_y * a)
            .clamp(-4.5, 0.5),
        ..current
    })
}
