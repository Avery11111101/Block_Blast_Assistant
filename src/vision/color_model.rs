//! CIE LAB 色彩空間距離計算與跨主題自適應校準。

use crate::models::ColorCalibration;
use crate::vision::img::{
    bgr_to_gray_f32, bgr_to_lab, median_f32, patch_std_and_laplacian, percentile_f32, BgrImage,
    GrayF32Image, LabImage,
};

/// L 通道在低畫質壓縮下較易波動，適度加權色度 (a, b) 提升抗亮度漂移能力。
pub const LAB_WEIGHTS: [f32; 3] = [0.85, 1.15, 1.15];

/// 計算兩個單點 LAB 色彩的加權歐氏距離。
#[inline]
pub fn lab_distance_scalar(lab_a: [f32; 3], lab_b: [f32; 3]) -> f32 {
    let dl = (lab_a[0] - lab_b[0]) * LAB_WEIGHTS[0];
    let da = (lab_a[1] - lab_b[1]) * LAB_WEIGHTS[1];
    let db = (lab_a[2] - lab_b[2]) * LAB_WEIGHTS[2];
    (dl * dl + da * da + db * db).sqrt()
}

/// 計算影像每個像素與參考 LAB 色彩的加權歐氏距離圖。
pub fn lab_distance_map(lab_img: &LabImage, ref_lab: [f32; 3]) -> GrayF32Image {
    let mut data = Vec::with_capacity(lab_img.data.len());
    for &px in &lab_img.data {
        data.push(lab_distance_scalar(px, ref_lab));
    }
    GrayF32Image {
        width: lab_img.width,
        height: lab_img.height,
        data,
    }
}

/// 計算一組 LAB 像素的三通道獨立中位數。
pub fn median_lab(pixels: &[[f32; 3]]) -> [f32; 3] {
    if pixels.is_empty() {
        return [0.0, 128.0, 128.0];
    }
    let mut ls: Vec<f32> = pixels.iter().map(|p| p[0]).collect();
    let mut as_: Vec<f32> = pixels.iter().map(|p| p[1]).collect();
    let mut bs: Vec<f32> = pixels.iter().map(|p| p[2]).collect();
    [
        median_f32(&mut ls),
        median_f32(&mut as_),
        median_f32(&mut bs),
    ]
}

/// 擷取 8×8 棋盤 64 格的核心 LAB、彩度 (chroma) 與內部紋理強度 (texture)。
fn extract_board_cell_features(board_bgr: &BgrImage) -> ([[f32; 3]; 64], [f32; 64], [f32; 64]) {
    let lab_img = bgr_to_lab(board_bgr);
    let gray_img = bgr_to_gray_f32(board_bgr);
    let bh = lab_img.height;
    let bw = lab_img.width;

    let mut labs = [[0.0f32; 3]; 64];
    let mut chromas = [0.0f32; 64];
    let mut textures = [0.0f32; 64];
    if bh == 0 || bw == 0 {
        return (labs, chromas, textures);
    }

    let mut patch_buf: Vec<[f32; 3]> = Vec::new();
    let mut idx = 0usize;
    for r in 0..8 {
        let cy0 = (((r as f32 + 0.275) * bh as f32 / 8.0) as usize).min(bh - 1);
        let cy1 = ((((r as f32 + 0.725) * bh as f32 / 8.0) as usize).max(cy0 + 1)).min(bh);
        let ty0 = (((r as f32 + 0.06) * bh as f32 / 8.0) as usize).min(bh - 1);
        let ty1 = ((((r as f32 + 0.94) * bh as f32 / 8.0) as usize).max(ty0 + 1)).min(bh);

        for c in 0..8 {
            let cx0 = (((c as f32 + 0.275) * bw as f32 / 8.0) as usize).min(bw - 1);
            let cx1 = ((((c as f32 + 0.725) * bw as f32 / 8.0) as usize).max(cx0 + 1)).min(bw);
            let tx0 = (((c as f32 + 0.06) * bw as f32 / 8.0) as usize).min(bw - 1);
            let tx1 = ((((c as f32 + 0.94) * bw as f32 / 8.0) as usize).max(tx0 + 1)).min(bw);

            patch_buf.clear();
            for y in cy0..cy1 {
                for x in cx0..cx1 {
                    patch_buf.push(lab_img.get(x, y));
                }
            }
            let med = median_lab(&patch_buf);
            labs[idx] = med;
            chromas[idx] = (med[1] - 128.0).hypot(med[2] - 128.0);

            let (std, lap) = patch_std_and_laplacian(&gray_img, tx0, ty0, tx1, ty1);
            textures[idx] = std + 0.5 * lap;
            idx += 1;
        }
    }

    (labs, chromas, textures)
}

/// 從當前下方槽位影像的四週邊緣即時估算背景 LAB 色與自適應門檻。
fn estimate_tray_background(tray_bgr: &BgrImage) -> ([f32; 3], f32) {
    if tray_bgr.is_empty() {
        return ([38.0, 135.0, 100.0], 24.0);
    }
    let tray_lab = bgr_to_lab(tray_bgr);
    let th = tray_lab.height;
    let tw = tray_lab.width;

    // 避開最頂端 4%（避免沾到棋盤下緣發光燈泡），減少暖色背景門檻被異常拉高
    let top_y0 = ((th as f32 * 0.04) as usize).min(th.saturating_sub(1));
    let top_h = ((th as f32 * 0.14) as usize).max(top_y0 + 2).min(th);
    let bot_y = ((th as f32 * 0.88) as usize).min(th.saturating_sub(2));
    let left_w = ((tw as f32 * 0.05) as usize).max(2).min(tw);
    let right_x = ((tw as f32 * 0.95) as usize).min(tw.saturating_sub(2));

    let mut border_pixels: Vec<[f32; 3]> = Vec::new();
    for y in top_y0..top_h {
        for x in 0..tw {
            border_pixels.push(tray_lab.get(x, y));
        }
    }
    for y in bot_y..th {
        for x in 0..tw {
            border_pixels.push(tray_lab.get(x, y));
        }
    }
    for y in top_y0..th {
        for x in 0..left_w {
            border_pixels.push(tray_lab.get(x, y));
        }
        for x in right_x..tw {
            border_pixels.push(tray_lab.get(x, y));
        }
    }

    let tray_bg_lab = median_lab(&border_pixels);
    let mut bg_dists: Vec<f32> = border_pixels
        .iter()
        .map(|&p| lab_distance_scalar(p, tray_bg_lab))
        .collect();
    let tray_noise = if bg_dists.is_empty() {
        4.5
    } else {
        percentile_f32(&mut bg_dists, 78.0)
    };
    let tray_threshold = (tray_noise * 2.0 + 6.5).clamp(11.0, 28.0);
    (tray_bg_lab, tray_threshold)
}

/// 無先驗跨主題空格聚類（不預設顏色、不預設亮暗方向、不預設空格比例）：
/// 依據「低紋理平滑度 + 低彩度中性色 + 群內高度一致 + 合理規模」自動找出空格群。
fn discover_empty_board_cluster(
    labs: &[[f32; 3]; 64],
    chromas: &[f32; 64],
    textures: &[f32; 64],
    radius: f32,
) -> ([f32; 3], f32, f32, f32) {
    let mut dist_mat = [[0.0f32; 64]; 64];
    for i in 0..64 {
        for j in (i + 1)..64 {
            let d = lab_distance_scalar(labs[i], labs[j]);
            dist_mat[i][j] = d;
            dist_mat[j][i] = d;
        }
    }

    struct ClusterCand {
        count: usize,
        med_lab: [f32; 3],
        spread: f32,
        chroma: f32,
        texture: f32,
    }

    let mut candidates: Vec<ClusterCand> = Vec::new();
    let mut used_masks: Vec<u64> = Vec::new();

    for i in 0..64 {
        let mut members: Vec<usize> = Vec::new();
        let mut mask = 0u64;
        for j in 0..64 {
            // 同時要求色差與紋理相近，避免同色系（甚至 ΔE=0）的立體方塊混入平滑空格群
            let tex_diff = (textures[i] - textures[j]).abs();
            if dist_mat[i][j] <= radius && tex_diff <= 6.5 {
                members.push(j);
                mask |= 1u64 << j;
            }
        }
        if members.len() < 3 {
            continue;
        }

        let overlaps_existing = used_masks.iter().any(|&um| {
            let inter = (mask & um).count_ones() as f32;
            let union = (mask | um).count_ones().max(1) as f32;
            inter / union > 0.7
        });
        if overlaps_existing {
            continue;
        }
        used_masks.push(mask);

        let member_labs: Vec<[f32; 3]> = members.iter().map(|&idx| labs[idx]).collect();
        let med_lab = median_lab(&member_labs);
        let mut m_dists: Vec<f32> = member_labs
            .iter()
            .map(|&p| lab_distance_scalar(p, med_lab))
            .collect();
        let spread = percentile_f32(&mut m_dists, 90.0);

        let mut m_chromas: Vec<f32> = members.iter().map(|&idx| chromas[idx]).collect();
        let mut m_textures: Vec<f32> = members.iter().map(|&idx| textures[idx]).collect();
        let tex_med = median_f32(&mut m_textures);

        candidates.push(ClusterCand {
            count: members.len(),
            med_lab,
            spread,
            chroma: median_f32(&mut m_chromas),
            texture: tex_med,
        });
    }

    if candidates.is_empty() {
        let mut all_tex = textures.to_vec();
        let med_tex = median_f32(&mut all_tex);
        return (median_lab(labs), 20.0, med_tex, (med_tex * 2.2 + 4.5).clamp(7.5, 18.0));
    }

    let min_chroma = candidates
        .iter()
        .map(|c| c.chroma)
        .fold(f32::INFINITY, f32::min);
    let max_chroma = candidates
        .iter()
        .map(|c| c.chroma)
        .fold(f32::NEG_INFINITY, f32::max);
    let chroma_span = (max_chroma - min_chroma).max(10.0);

    let min_tex = candidates
        .iter()
        .map(|c| c.texture)
        .fold(f32::INFINITY, f32::min);
    let max_tex = candidates
        .iter()
        .map(|c| c.texture)
        .fold(f32::NEG_INFINITY, f32::max);
    let tex_span = (max_tex - min_tex).max(5.0);

    let mut best_cand = &candidates[0];
    let mut best_score = f32::INFINITY;
    let denom_log = (24.0f32).ln_1p();

    for cand in &candidates {
        let norm_chroma = (cand.chroma - min_chroma) / chroma_span;
        let norm_tex = (cand.texture - min_tex) / tex_span;
        let norm_spread = (cand.spread / 12.0).min(1.0);
        let size_bonus = ((cand.count as f32).ln_1p() / denom_log).min(1.0);
        let score = 1.4 * norm_tex + 1.2 * norm_chroma + 0.5 * norm_spread - 0.7 * size_bonus;
        if score < best_score {
            best_score = score;
            best_cand = cand;
        }
    }

    let board_threshold = (best_cand.spread * 2.2 + 7.5).clamp(16.0, 30.0);
    let board_tex_threshold = (best_cand.texture * 2.2 + 4.5).clamp(7.5, 18.0);
    (best_cand.med_lab, board_threshold, best_cand.texture, board_tex_threshold)
}

/// 從當前棋盤與下方槽位影像無先驗自動估算空格色與背景色（免手動取色、跨主題適用）。
pub fn auto_calibrate_colors(board_bgr: &BgrImage, tray_bgr: &BgrImage) -> ColorCalibration {
    adaptive_calibrate_colors(board_bgr, tray_bgr, None)
}

/// 每幀動態自適應色彩校準：
/// - 下方背景色永遠由當前畫面即時估算，立即跟隨主題變換。
/// - 若偵測到遊戲風格主題切換（下方背景大幅變色或盤面無格匹配舊空格色），
///   立即執行無先驗空格聚類重新鎖定新主題。
/// - 若仍在同一主題內且盤面仍有空格匹配，則以匹配到的空格微調基準，
///   確保高佔用率（滿盤只剩少數空格）時也不會誤把方塊當成空格。
pub fn adaptive_calibrate_colors(
    board_bgr: &BgrImage,
    tray_bgr: &BgrImage,
    prev_colors: Option<&ColorCalibration>,
) -> ColorCalibration {
    let (tray_bg_lab, tray_threshold) = estimate_tray_background(tray_bgr);
    let (labs, chromas, textures) = extract_board_cell_features(board_bgr);
    let tray_cell_scale = prev_colors.map_or(0.48, |c| c.tray_cell_scale);

    if let Some(prev) = prev_colors {
        let tray_shift = lab_distance_scalar(tray_bg_lab, prev.tray_bg_lab);
        if tray_shift <= 16.0 {
            // 同主題微調時一併以紋理門檻過濾，避免同色系立體方塊混入空格基準
            let matched_indices: Vec<usize> = (0..64)
                .filter(|&i| {
                    lab_distance_scalar(labs[i], prev.empty_board_lab) <= 16.0
                        && textures[i] <= prev.board_texture_threshold
                })
                .collect();

            if matched_indices.len() >= 3 {
                let matched_labs: Vec<[f32; 3]> = matched_indices.iter().map(|&i| labs[i]).collect();
                let mut matched_tex: Vec<f32> =
                    matched_indices.iter().map(|&i| textures[i]).collect();
                let med_lab = median_lab(&matched_labs);
                let mut m_dists: Vec<f32> = matched_labs
                    .iter()
                    .map(|&p| lab_distance_scalar(p, med_lab))
                    .collect();
                let board_noise = percentile_f32(&mut m_dists, 90.0);
                let board_threshold = (board_noise * 2.2 + 7.5).clamp(16.0, 30.0);
                let empty_tex = median_f32(&mut matched_tex);
                let board_tex_threshold = (empty_tex * 2.2 + 4.5).clamp(7.5, 18.0);
                return ColorCalibration {
                    empty_board_lab: med_lab,
                    tray_bg_lab,
                    board_delta_threshold: board_threshold,
                    tray_delta_threshold: tray_threshold,
                    tray_cell_scale,
                    empty_board_texture: empty_tex,
                    board_texture_threshold: board_tex_threshold,
                };
            }

            if tray_shift <= 10.0 && !matched_indices.is_empty() {
                return ColorCalibration {
                    empty_board_lab: prev.empty_board_lab,
                    tray_bg_lab,
                    board_delta_threshold: prev.board_delta_threshold,
                    tray_delta_threshold: tray_threshold,
                    tray_cell_scale,
                    empty_board_texture: prev.empty_board_texture,
                    board_texture_threshold: prev.board_texture_threshold,
                };
            }
        }
    }

    let (empty_board_lab, board_threshold, empty_board_texture, board_texture_threshold) =
        discover_empty_board_cluster(&labs, &chromas, &textures, 14.5);
    ColorCalibration {
        empty_board_lab,
        tray_bg_lab,
        board_delta_threshold: board_threshold,
        tray_delta_threshold: tray_threshold,
        tray_cell_scale,
        empty_board_texture,
        board_texture_threshold,
    }
}
