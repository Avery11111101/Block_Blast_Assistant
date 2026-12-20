//! Block Blast 標準方塊形狀庫與抗模糊模板比對工具。

use std::sync::OnceLock;

use crate::models::BlockShape;
use crate::vision::img::{
    bgr_to_gray_f32, resize_area_f32, sobel_3x3_abs, BgrImage, GrayF32Image, MaskImage,
};

/// 將方塊座標正規化至左上角 `(0, 0)` 並排序去重。
pub fn normalize_cells(cells: &[(i32, i32)]) -> Vec<(i32, i32)> {
    if cells.is_empty() {
        return Vec::new();
    }
    let min_r = cells.iter().map(|&(r, _)| r).min().unwrap_or(0);
    let min_c = cells.iter().map(|&(_, c)| c).min().unwrap_or(0);
    let mut norm: Vec<(i32, i32)> = cells.iter().map(|&(r, c)| (r - min_r, c - min_c)).collect();
    norm.sort_unstable();
    norm.dedup();
    norm
}

fn rotate_90(cells: &[(i32, i32)]) -> Vec<(i32, i32)> {
    let rotated: Vec<(i32, i32)> = cells.iter().map(|&(r, c)| (c, -r)).collect();
    normalize_cells(&rotated)
}

fn all_rotations(cells: &[(i32, i32)]) -> Vec<Vec<(i32, i32)>> {
    let mut seen: Vec<Vec<(i32, i32)>> = Vec::new();
    let mut cur = normalize_cells(cells);
    for _ in 0..4 {
        if !seen.contains(&cur) {
            seen.push(cur.clone());
        }
        cur = rotate_90(&cur);
    }
    seen
}

fn parse_pattern(pattern: &str) -> Vec<(i32, i32)> {
    let mut cells = Vec::new();
    for (r, line) in pattern
        .trim()
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .enumerate()
    {
        for (c, ch) in line.chars().enumerate() {
            if ch == '#' {
                cells.push((r as i32, c as i32));
            }
        }
    }
    normalize_cells(&cells)
}

/// 基礎原型定義（會自動展開所有不重複的 90° 旋轉變體）。
const BASE_PROTOTYPES: &[(&str, &str)] = &[
    ("1x1", "#"),
    ("1x2", "##"),
    ("1x3", "###"),
    ("1x4", "####"),
    ("1x5", "#####"),
    ("2x2", "##\n##"),
    ("3x3", "###\n###\n###"),
    ("2x3", "###\n###"),
    // 小 L（3 格）
    ("L3", "#.\n##"),
    // 大 L（5 格，3×3 角落）
    ("L5", "#..\n#..\n###"),
    // 中 L / J（4 格）
    ("L4", "#.\n#.\n##"),
    ("J4", ".#\n.#\n##"),
    // T 字型（4 格）
    ("T4", "###\n.#."),
    // S / Z 字型（4 格）
    ("S4", ".##\n##."),
    ("Z4", "##.\n.##"),
    // 斜線（2 格與 3 格）
    ("D2", "#.\n.#"),
    ("D3", "#..\n.#.\n..#"),
];

const QUICK_PICK_NAMES: &[&str] = &[
    "1x1", "1x2_0", "1x2_1", "1x3_0", "1x3_1", "1x4_0", "1x4_1", "1x5_0", "1x5_1", "2x2", "3x3",
    "2x3_0", "2x3_1", "L3_0", "L5_0", "T4_0", "S4_0", "Z4_0",
];

/// 取得標準方塊形狀庫（35+ 種旋轉變體）。
pub fn standard_shapes() -> &'static [BlockShape] {
    static LIB: OnceLock<Vec<BlockShape>> = OnceLock::new();
    LIB.get_or_init(|| {
        let mut shapes = Vec::new();
        let mut seen_cells: Vec<Vec<(i32, i32)>> = Vec::new();
        for &(base_name, pat) in BASE_PROTOTYPES {
            let rots = all_rotations(&parse_pattern(pat));
            let rot_len = rots.len();
            for (idx, cells) in rots.into_iter().enumerate() {
                if seen_cells.contains(&cells) {
                    continue;
                }
                seen_cells.push(cells.clone());
                let name = if rot_len == 1 {
                    base_name.to_string()
                } else {
                    format!("{base_name}_{idx}")
                };
                shapes.push(BlockShape::new(name, cells));
            }
        }
        shapes
    })
}

/// UI 快速編輯器常用的精選方塊代表。
pub fn quick_pick_shapes() -> &'static [BlockShape] {
    static QUICK: OnceLock<Vec<BlockShape>> = OnceLock::new();
    QUICK.get_or_init(|| {
        standard_shapes()
            .iter()
            .filter(|s| QUICK_PICK_NAMES.contains(&s.name.as_str()))
            .cloned()
            .collect()
    })
}

/// 將形狀渲染為二值化模板（值為 `0` 或 `1`）。
pub fn shape_to_template(shape: &BlockShape, cell_px: usize) -> MaskImage {
    let h = shape.height() * cell_px;
    let w = shape.width() * cell_px;
    let mut tmpl = MaskImage::zeros(w, h);
    for &(r, c) in &shape.cells {
        let y0 = r as usize * cell_px;
        let x0 = c as usize * cell_px;
        for y in y0..(y0 + cell_px) {
            for x in x0..(x0 + cell_px) {
                tmpl.set(x, y, 1);
            }
        }
    }
    tmpl
}

fn cached_templates() -> &'static [MaskImage] {
    static TMPLS: OnceLock<Vec<MaskImage>> = OnceLock::new();
    TMPLS.get_or_init(|| {
        standard_shapes()
            .iter()
            .map(|s| shape_to_template(s, 16))
            .collect()
    })
}

/// 根據格子集合查找標準形狀，找不到則建立自訂形狀。
pub fn find_shape_by_cells(cells: &[(i32, i32)]) -> BlockShape {
    let norm = normalize_cells(cells);
    for s in standard_shapes() {
        if s.cells == norm {
            return s.clone();
        }
    }
    BlockShape::new("custom", norm)
}

/// 依名稱查找標準形狀（供測試與除錯使用）。
pub fn find_shape_by_name(name: &str) -> Option<BlockShape> {
    standard_shapes().iter().find(|s| s.name == name).cloned()
}

/// 評估候選形狀的內部接縫位置是否與實際方塊立體邊界梯度對齊。
/// 回傳 `seam_grad / mid_grad` 比值；若形狀無內部接縫（如 `1x1`、`D2`、`D3`）則回傳 `None`。
fn compute_shape_seam_ratio(
    shape: &BlockShape,
    gy: &GrayF32Image,
    gx: &GrayF32Image,
) -> Option<f32> {
    let mh = gy.height;
    let mw = gy.width;
    if mh < 6 || mw < 6 || shape.height() == 0 || shape.width() == 0 {
        return None;
    }

    let cell_h = mh as f32 / shape.height() as f32;
    let cell_w = mw as f32 / shape.width() as f32;

    let mut h_seams: Vec<f32> = Vec::new();
    let mut v_seams: Vec<f32> = Vec::new();
    let mut mid_gy_vals: Vec<f32> = Vec::new();
    let mut mid_gx_vals: Vec<f32> = Vec::new();

    for &(r, c) in &shape.cells {
        let rf = r as f32;
        let cf = c as f32;

        let y_mid0 = ((rf + 0.35) * cell_h).round().max(0.0) as usize;
        let y_mid1 = (((rf + 0.65) * cell_h).round() as usize)
            .max(y_mid0 + 1)
            .min(mh);
        let x_mid0 = ((cf + 0.35) * cell_w).round().max(0.0) as usize;
        let x_mid1 = (((cf + 0.65) * cell_w).round() as usize)
            .max(x_mid0 + 1)
            .min(mw);

        mid_gy_vals.push(gy.mean_rect(x_mid0, y_mid0, x_mid1, y_mid1));
        mid_gx_vals.push(gx.mean_rect(x_mid0, y_mid0, x_mid1, y_mid1));

        if shape.cells.contains(&(r + 1, c)) {
            let sy = ((rf + 1.0) * cell_h).round() as usize;
            let sx0 = ((cf + 0.2) * cell_w).round().max(0.0) as usize;
            let sx1 = (((cf + 0.8) * cell_w).round() as usize)
                .max(sx0 + 1)
                .min(mw);
            let sy0 = sy.saturating_sub(1);
            let sy1 = (sy + 2).min(mh);
            h_seams.push(gy.mean_rect(sx0, sy0, sx1, sy1));
        }

        if shape.cells.contains(&(r, c + 1)) {
            let sx = ((cf + 1.0) * cell_w).round() as usize;
            let sy0 = ((rf + 0.2) * cell_h).round().max(0.0) as usize;
            let sy1 = (((rf + 0.8) * cell_h).round() as usize)
                .max(sy0 + 1)
                .min(mh);
            let sx0 = sx.saturating_sub(1);
            let sx1 = (sx + 2).min(mw);
            v_seams.push(gx.mean_rect(sx0, sy0, sx1, sy1));
        }
    }

    if h_seams.is_empty() && v_seams.is_empty() {
        return None;
    }

    let mut ratios = Vec::new();
    if !h_seams.is_empty() {
        let mid_y = (mid_gy_vals.iter().sum::<f32>() / mid_gy_vals.len().max(1) as f32).max(4.0);
        let seam_y = h_seams.iter().sum::<f32>() / h_seams.len() as f32;
        ratios.push(seam_y / mid_y);
    }
    if !v_seams.is_empty() {
        let mid_x = (mid_gx_vals.iter().sum::<f32>() / mid_gx_vals.len().max(1) as f32).max(4.0);
        let seam_x = v_seams.iter().sum::<f32>() / v_seams.len() as f32;
        ratios.push(seam_x / mid_x);
    }

    Some(ratios.iter().sum::<f32>() / ratios.len() as f32)
}

/// 將裁切後的前景二值遮罩與標準形狀庫進行抗模糊比對。
/// 結合 IoU、外框長寬比、預期單格尺寸與內部立體接縫梯度四項特徵。
pub fn match_mask_to_shape(
    binary_mask: &MaskImage,
    expected_cell_px: Option<f32>,
    crop_bgr: Option<&BgrImage>,
) -> (BlockShape, f32) {
    let mh = binary_mask.height;
    let mw = binary_mask.width;
    let nonzero_count = binary_mask.count_nonzero();
    if binary_mask.is_empty() || mw < 5 || mh < 5 || nonzero_count < 20 {
        return (
            BlockShape {
                name: "empty".to_string(),
                cells: Vec::new(),
                confidence: 0.0,
                slot_index: -1,
            },
            0.0,
        );
    }

    let mask_aspect = mw as f32 / (mh as f32).max(1.0);

    let mask_f32 = GrayF32Image {
        width: mw,
        height: mh,
        data: binary_mask
            .data
            .iter()
            .map(|&v| if v > 0 { 1.0 } else { 0.0 })
            .collect(),
    };

    let gradients = match crop_bgr {
        Some(bgr) if bgr.width == mw && bgr.height == mh && mh >= 6 && mw >= 6 => {
            let gray = bgr_to_gray_f32(bgr);
            Some(sobel_3x3_abs(&gray))
        }
        _ => None,
    };

    let shapes = standard_shapes();
    let templates = cached_templates();

    struct Cand<'a> {
        shape: &'a BlockShape,
        iou: f32,
        aspect_ratio: f32,
        fill_score: f32,
        size_score: Option<f32>,
        seam_ratio: Option<f32>,
    }

    let mut candidates: Vec<Cand<'_>> = Vec::with_capacity(shapes.len());
    let mut max_seam_ratio = 0.0f32;
    let total_mask_pixels = (mw * mh).max(1) as f32;
    let actual_fill_ratio = (nonzero_count as f32 / total_mask_pixels).clamp(0.0, 1.0);

    for (shape, tmpl) in shapes.iter().zip(templates.iter()) {
        let th = tmpl.height;
        let tw = tmpl.width;

        // 1. 長寬比相符度（快速過濾明顯不符的形狀）
        let shape_aspect = shape.width() as f32 / (shape.height() as f32).max(1.0);
        let aspect_ratio = mask_aspect.min(shape_aspect) / mask_aspect.max(shape_aspect);
        if aspect_ratio < 0.55 {
            continue;
        }

        // 1x1 硬性幾何門檻：排除三角形游標箭頭與過小／過大非方塊前景
        if shape.name == "1x1" {
            if actual_fill_ratio < 0.64 || aspect_ratio < 0.72 {
                continue;
            }
            if let Some(px) = expected_cell_px.filter(|&px| px > 4.0) {
                let mw_f = mw as f32;
                let mh_f = mh as f32;
                if mw_f < px * 0.56 || mh_f < px * 0.56 || mw_f > px * 1.55 || mh_f > px * 1.55 {
                    continue;
                }
            }
        }

        // 2. 將輸入遮罩縮放到模板尺寸計算 IoU 與逐格佔比一致性
        let resized = resize_area_f32(&mask_f32, tw, th);
        let mut inter = 0usize;
        let mut union = 0usize;
        for (rv, &tv) in resized.data.iter().zip(tmpl.data.iter()) {
            let r_on = *rv >= 0.45;
            let t_on = tv > 0;
            if r_on && t_on {
                inter += 1;
            }
            if r_on || t_on {
                union += 1;
            }
        }
        let iou = inter as f32 / union.max(1) as f32;

        // 整體填充率與逐格佔比驗證，防止斜向 D2/D3（填充率 33%–50%）被實心 2x2/3x3 誤吃
        let sw_u = shape.width().max(1);
        let sh_u = shape.height().max(1);
        let shape_fill_ratio = shape.size() as f32 / (sw_u * sh_u) as f32;
        let fill_diff_score = (1.0 - (actual_fill_ratio - shape_fill_ratio).abs() * 1.65).max(0.0);

        let mut on_sum = 0.0_f32;
        let mut on_cnt = 0usize;
        let mut off_sum = 0.0_f32;
        let mut off_cnt = 0usize;
        for gr in 0..sh_u {
            let y0 = (gr * mh) / sh_u;
            let y1 = (((gr + 1) * mh) / sh_u).max(y0 + 1).min(mh);
            for gc in 0..sw_u {
                let x0 = (gc * mw) / sw_u;
                let x1 = (((gc + 1) * mw) / sw_u).max(x0 + 1).min(mw);
                let occ = mask_f32.mean_rect(x0, y0, x1, y1);
                if shape.cells.contains(&(gr as i32, gc as i32)) {
                    on_sum += occ;
                    on_cnt += 1;
                } else {
                    off_sum += occ;
                    off_cnt += 1;
                }
            }
        }
        let on_mean = if on_cnt > 0 { on_sum / on_cnt as f32 } else { 0.0 };
        let off_mean = if off_cnt > 0 { off_sum / off_cnt as f32 } else { 0.0 };
        let cell_contrast = if off_cnt > 0 {
            (on_mean - off_mean).clamp(0.0, 1.0)
        } else {
            on_mean.clamp(0.0, 1.0)
        };
        let fill_score = (0.55 * fill_diff_score + 0.45 * cell_contrast).clamp(0.0, 1.0);

        // 3. 尺寸相符度
        let size_score = expected_cell_px.filter(|&px| px > 2.0).map(|px| {
            let est_w = mw as f32 / px;
            let est_h = mh as f32 / px;
            let sw = (shape.width() as f32).max(1.0);
            let sh = (shape.height() as f32).max(1.0);
            let err_w = (est_w - sw).abs() / sw;
            let err_h = (est_h - sh).abs() / sh;
            (1.0 - 0.65 * (err_w + err_h)).max(0.0)
        });

        // 4. 內部方塊接縫對齊度
        let seam_ratio = gradients
            .as_ref()
            .and_then(|(gx, gy)| compute_shape_seam_ratio(shape, gy, gx));
        if let Some(sr) = seam_ratio {
            if sr > max_seam_ratio {
                max_seam_ratio = sr;
            }
        }

        candidates.push(Cand {
            shape,
            iou,
            aspect_ratio,
            fill_score,
            size_score,
            seam_ratio,
        });
    }

    if candidates.is_empty() {
        return (
            BlockShape {
                name: "empty".to_string(),
                cells: Vec::new(),
                confidence: 0.0,
                slot_index: -1,
            },
            0.0,
        );
    }

    let use_seams = max_seam_ratio >= 1.85;
    let mut best_shape = &shapes[0];
    let mut best_score = -1.0f32;
    let mut best_iou = 0.0f32;

    for cand in candidates {
        let score = if use_seams {
            let seam_score = match cand.seam_ratio {
                // 不再對無內部接縫形狀（D2/D3/1x1）施加固定低分懲罰
                None => (0.55 + 0.45 * cand.fill_score).clamp(0.0, 1.0),
                Some(sr) => ((sr - 1.0) / 3.5).clamp(0.0, 1.0),
            };
            if let Some(ss) = cand.size_score {
                0.42 * cand.iou
                    + 0.10 * cand.aspect_ratio
                    + 0.18 * cand.fill_score
                    + 0.18 * ss
                    + 0.12 * seam_score
            } else {
                0.52 * cand.iou
                    + 0.14 * cand.aspect_ratio
                    + 0.22 * cand.fill_score
                    + 0.12 * seam_score
            }
        } else if let Some(ss) = cand.size_score {
            0.48 * cand.iou + 0.12 * cand.aspect_ratio + 0.20 * cand.fill_score + 0.20 * ss
        } else {
            0.62 * cand.iou + 0.14 * cand.aspect_ratio + 0.24 * cand.fill_score
        };

        if score > best_score {
            best_score = score;
            best_shape = cand.shape;
            best_iou = cand.iou;
        }
    }

    let confidence = best_score.min(best_iou * 1.08).clamp(0.0, 1.0);
    (
        BlockShape {
            name: best_shape.name.clone(),
            cells: best_shape.cells.clone(),
            confidence,
            slot_index: -1,
        },
        confidence,
    )
}
