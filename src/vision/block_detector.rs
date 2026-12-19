//! 下方三槽位待放方塊的抗模糊辨識器（LAB 分割 + 形態學去噪 + 標準形狀庫 IoU 匹配）。

use crate::models::{BlockShape, ColorCalibration};
use crate::shapes::match_mask_to_shape;
use crate::vision::color_model::lab_distance_map;
use crate::vision::img::{
    bgr_to_lab, connected_components_8, gaussian_blur_3x3_bgr, morph_close, morph_open, BgrImage,
    GrayF32Image, MaskImage,
};

/// 將下方區域切分為三個獨立槽位，並抵抗模糊進行方塊形狀辨識。
#[derive(Debug, Clone)]
pub struct BlockDetector {
    pub min_area_ratio: f32,
}

impl Default for BlockDetector {
    fn default() -> Self {
        Self {
            min_area_ratio: 0.008,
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
            let slot_bgr = tray_bgr.crop(x0, 0, x1, h);
            *slot_crop = self.extract_slot_crop(&slot_dist, &slot_bgr, colors.tray_delta_threshold);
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
                            if shape.size() > 0 {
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
                if shape.size() > 0 {
                    results[idx] = Some(shape.with_slot(idx as i32, Some(conf)));
                }
            }
        }
        results
    }

    fn extract_slot_crop(
        &self,
        slot_dist: &GrayF32Image,
        slot_bgr: &BgrImage,
        threshold: f32,
    ) -> Option<(MaskImage, BgrImage)> {
        let sh = slot_dist.height;
        let sw = slot_dist.width;
        let slot_area = (sh * sw).max(1);

        let mut raw_mask = MaskImage::zeros(sw, sh);
        for (dst, &d) in raw_mask.data.iter_mut().zip(slot_dist.data.iter()) {
            if d >= threshold {
                *dst = 255;
            }
        }

        // 形態學去噪：先閉運算填補模糊內部小縫，再開運算移除孤立雜點
        let k_size = if sh.min(sw) < 120 { 3 } else { 5 };
        let closed = morph_close(&raw_mask, k_size);
        let cleaned = morph_open(&closed, k_size);

        let (labels, areas) = connected_components_8(&cleaned);
        let min_comp_area = ((slot_area as f32 * self.min_area_ratio) as usize).max(20);

        let mut valid_mask = MaskImage::zeros(sw, sh);
        let mut has_valid = false;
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

        let crop_mask = valid_mask.crop(x_min, y_min, x_max + 1, y_max + 1);
        let crop_bgr = slot_bgr.crop(x_min, y_min, x_max + 1, y_max + 1);
        Some((crop_mask, crop_bgr))
    }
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
