//! 下方三槽位待放方塊的抗模糊辨識器（LAB 分割 + 形態學去噪 + 標準形狀庫 IoU 匹配）。

use crate::models::{BlockShape, ColorCalibration};
use crate::shapes::match_mask_to_shape;
use crate::vision::color_model::lab_distance_map;
use crate::vision::img::{
    bgr_to_gray_f32, bgr_to_lab, connected_components_8, fill_holes, gaussian_blur_3x3_bgr,
    morph_close, morph_open, percentile_f32, sobel_3x3_abs, BgrImage, GrayF32Image, MaskImage,
};

/// 將下方區域切分為三個獨立槽位，並抵抗模糊進行方塊形狀辨識。
#[derive(Debug, Clone)]
pub struct BlockDetector {
    pub min_area_ratio: f32,
}

impl Default for BlockDetector {
    fn default() -> Self {
        Self {
            min_area_ratio: 0.015,
        }
    }
}

impl BlockDetector {
    pub fn new(min_area_ratio: f32) -> Self {
        Self { min_area_ratio }
    }

    /// 回傳長度固定為 3 的陣列；空槽位為 `None`。
    pub fn detect_tray(
        &self,
        tray_bgr: &BgrImage,
        colors: &ColorCalibration,
        board_cell_px: Option<f32>,
    ) -> [Option<BlockShape>; 3] {
        if tray_bgr.is_empty() {
            return [None, None, None];
        }

        // 輕度高斯平滑壓低 JPEG 塊狀雜訊
        let smoothed = gaussian_blur_3x3_bgr(tray_bgr);
        let lab_img = bgr_to_lab(&smoothed);
        let dist_map = lab_distance_map(&lab_img, colors.tray_bg_lab);

        // 計算邊緣梯度強度，輔助辨識與背景相近色（低色彩對比）的方塊外框與格紋
        let gray_img = bgr_to_gray_f32(&smoothed);
        let (gx, gy) = sobel_3x3_abs(&gray_img);
        let mut edge_data = Vec::with_capacity(gx.data.len());
        for (&vx, &vy) in gx.data.iter().zip(gy.data.iter()) {
            edge_data.push(vx + vy);
        }
        let edge_map = GrayF32Image {
            width: gx.width,
            height: gx.height,
            data: edge_data,
        };
        let edge_threshold = estimate_tray_edge_threshold(&edge_map);

        let w = dist_map.width;
        let h = dist_map.height;
        let expected_cell_px = board_cell_px
            .filter(|&px| px > 4.0)
            .map(|px| px * colors.tray_cell_scale);

        let mut crops: [Option<(MaskImage, BgrImage)>; 3] = [None, None, None];
        for (slot_idx, slot_crop) in crops.iter_mut().enumerate() {
            let x0 = (slot_idx * w) / 3;
            let x1 = ((slot_idx + 1) * w) / 3;
            if x1 <= x0 {
                continue;
            }
            let slot_dist = crop_gray_cols(&dist_map, x0, x1);
            let slot_edge = crop_gray_cols(&edge_map, x0, x1);
            let slot_bgr = tray_bgr.crop(x0, 0, x1, h);
            *slot_crop = self.extract_slot_crop(
                &slot_dist,
                &slot_edge,
                &slot_bgr,
                colors.tray_delta_threshold,
                edge_threshold,
                expected_cell_px,
            );
        }

        let active_indices: Vec<usize> = crops
            .iter()
            .enumerate()
            .filter_map(|(i, item)| item.as_ref().map(|_| i))
            .collect();
        if active_indices.is_empty() {
            return [None, None, None];
        }

        // 同畫面三個槽位共用相同的預覽單格大小：若有多個有效槽位，聯合微調單格尺度以抵抗棋盤邊框框選誤差
        if let Some(base_px) = expected_cell_px {
            if active_indices.len() >= 2 {
                let scale_factors = [0.78f32, 0.84, 0.90, 0.96, 1.00, 1.06, 1.12];
                let mut best_joint_score = -1.0f32;
                let mut best_results: [Option<BlockShape>; 3] = [None, None, None];

                for &scale_factor in &scale_factors {
                    let cand_cell_px = base_px * scale_factor;
                    let mut cand_results: [Option<BlockShape>; 3] = [None, None, None];
                    let mut total_conf = 0.0f32;

                    for &idx in &active_indices {
                        if let Some((crop_mask, crop_bgr)) = crops[idx].as_ref() {
                            let (shape, conf) = match_mask_to_shape(
                                crop_mask,
                                Some(cand_cell_px),
                                Some(crop_bgr),
                            );
                            let min_conf = if shape.name == "1x1" { 0.65 } else { 0.55 };
                            if shape.size() > 0 && conf >= min_conf {
                                cand_results[idx] = Some(shape.with_slot(idx as i32, Some(conf)));
                                total_conf += conf;
                            }
                        }
                    }

                    let joint_score = total_conf
                        - 0.05 * active_indices.len() as f32 * (scale_factor - 1.0).abs();
                    if joint_score > best_joint_score {
                        best_joint_score = joint_score;
                        best_results = cand_results;
                    }
                }
                return best_results;
            }
        }

        let mut results: [Option<BlockShape>; 3] = [None, None, None];
        for &idx in &active_indices {
            if let Some((crop_mask, crop_bgr)) = crops[idx].as_ref() {
                let (shape, conf) =
                    match_mask_to_shape(crop_mask, expected_cell_px, Some(crop_bgr));
                let min_conf = if shape.name == "1x1" { 0.65 } else { 0.55 };
                if shape.size() > 0 && conf >= min_conf {
                    results[idx] = Some(shape.with_slot(idx as i32, Some(conf)));
                }
            }
        }
        results
    }

    fn extract_slot_crop(
        &self,
        slot_dist: &GrayF32Image,
        slot_edge: &GrayF32Image,
        slot_bgr: &BgrImage,
        color_threshold: f32,
        edge_threshold: f32,
        expected_cell_px: Option<f32>,
    ) -> Option<(MaskImage, BgrImage)> {
        let sh = slot_dist.height;
        let sw = slot_dist.width;
        let slot_area = (sh * sw).max(1);

        let mut raw_mask = MaskImage::zeros(sw, sh);
        let soft_color_thr = color_threshold * 0.65;
        let soft_edge_thr = edge_threshold * 0.55;
        for (dst, (&d, &e)) in raw_mask
            .data
            .iter_mut()
            .zip(slot_dist.data.iter().zip(slot_edge.data.iter()))
        {
            if d >= color_threshold
                || e >= edge_threshold
                || (d >= soft_color_thr && e >= soft_edge_thr)
            {
                *dst = 255;
            }
        }

        // 形態學閉運算核固定為 3，保護斜向（D2/D3）與凹陷方塊輪廓不因光暈黏成實心矩形
        let k_size = 3;
        let closed = morph_close(&raw_mask, k_size);
        let filled = fill_holes(&closed);
        let cleaned = morph_open(&filled, k_size);

        let (labels, areas) = connected_components_8(&cleaned);
        let min_comp_area = ((slot_area as f32 * self.min_area_ratio) as usize).max(20);

        let mut valid_mask = MaskImage::zeros(sw, sh);
        let mut has_valid = false;
        let mut valid_fg_pixels = 0usize;
        let mut y_min = sh;
        let mut y_max = 0usize;
        let mut x_min = sw;
        let mut x_max = 0usize;

        for y in 0..sh {
            let row = y * sw;
            for x in 0..sw {
                let lbl = labels[row + x] as usize;
                if lbl > 0 && areas[lbl] >= min_comp_area {
                    valid_mask.data[row + x] = 255;
                    has_valid = true;
                    valid_fg_pixels += 1;
                    if y < y_min {
                        y_min = y;
                    }
                    if y > y_max {
                        y_max = y;
                    }
                    if x < x_min {
                        x_min = x;
                    }
                    if x > x_max {
                        x_max = x;
                    }
                }
            }
        }

        if !has_valid {
            return None;
        }

        let crop_w = x_max + 1 - x_min;
        let crop_h = y_max + 1 - y_min;
        if let Some(px) = expected_cell_px.filter(|&px| px > 4.0) {
            if (crop_w.max(crop_h) as f32) < px * 0.55
                || (valid_fg_pixels as f32) < px * px * 0.30
            {
                return None;
            }
        }

        let crop_mask = valid_mask.crop(x_min, y_min, x_max + 1, y_max + 1);
        let crop_bgr = slot_bgr.crop(x_min, y_min, x_max + 1, y_max + 1);
        Some((crop_mask, crop_bgr))
    }
}

fn estimate_tray_edge_threshold(edge_map: &GrayF32Image) -> f32 {
    let w = edge_map.width;
    let h = edge_map.height;
    if w < 6 || h < 6 {
        return 32.0;
    }

    let top_h = ((h as f32 * 0.12) as usize).max(2).min(h - 1);
    let bot_y = ((h as f32 * 0.88) as usize).max(1).min(h.saturating_sub(2));
    let left_w = ((w as f32 * 0.05) as usize).max(2).min(w - 1);
    let right_x = ((w as f32 * 0.95) as usize).max(1).min(w.saturating_sub(2));

    let mut border_edges = Vec::new();
    for y in 1..top_h {
        for x in 1..(w - 1) {
            border_edges.push(edge_map.get(x, y));
        }
    }
    for y in bot_y..(h - 1) {
        for x in 1..(w - 1) {
            border_edges.push(edge_map.get(x, y));
        }
    }
    for y in 1..(h - 1) {
        for x in 1..left_w {
            border_edges.push(edge_map.get(x, y));
        }
        for x in right_x..(w - 1) {
            border_edges.push(edge_map.get(x, y));
        }
    }

    let bg_edge_p95 = if border_edges.is_empty() {
        8.0
    } else {
        percentile_f32(&mut border_edges, 95.0)
    };
    (bg_edge_p95 * 2.2 + 18.0).clamp(28.0, 90.0)
}

fn crop_gray_cols(img: &GrayF32Image, x0: usize, x1: usize) -> GrayF32Image {
    let w = x1 - x0;
    let h = img.height;
    let mut data = Vec::with_capacity(w * h);
    for y in 0..h {
        let start = y * img.width + x0;
        let end = y * img.width + x1;
        data.extend_from_slice(&img.data[start..end]);
    }
    GrayF32Image {
        width: w,
        height: h,
        data,
    }
}
