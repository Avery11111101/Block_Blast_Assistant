//! 8×8 棋盤抗模糊辨識器（核心內縮中位數取樣 + 紋理／立體倒角雙特徵 + 信心度評估）。

use crate::models::{BoardDetection, ColorCalibration};
use crate::vision::color_model::{lab_distance_scalar, median_lab};
use crate::vision::img::{bgr_to_gray_f32, bgr_to_lab, patch_std_and_laplacian, BgrImage, GrayF32Image};

/// 計算單格內「左上高光帶 vs 右下陰影帶」的亮度差，用於辨識與空格極度相近色（甚至同色）的立體方塊。
fn cell_bevel_contrast(gray: &GrayF32Image, x0: usize, y0: usize, x1: usize, y1: usize) -> f32 {
    let cw = x1.saturating_sub(x0);
    let ch = y1.saturating_sub(y0);
    if cw < 6 || ch < 6 {
        return 0.0;
    }

    let band_x = ((cw as f32 * 0.16) as usize).max(1);
    let band_y = ((ch as f32 * 0.16) as usize).max(1);

    let top_mean = gray.mean_rect(x0 + band_x, y0, x1 - band_x, y0 + band_y);
    let bot_mean = gray.mean_rect(x0 + band_x, y1 - band_y, x1 - band_x, y1);
    let left_mean = gray.mean_rect(x0, y0 + band_y, x0 + band_x, y1 - band_y);
    let right_mean = gray.mean_rect(x1 - band_x, y0 + band_y, x1, y1 - band_y);

    (top_mean - bot_mean).abs().max((left_mean - right_mean).abs())
}

/// 透過每格中央 45%×45% 核心區域的 CIE LAB 中位數比對，
/// 並結合內部紋理（std + 0.5*laplacian）與立體倒角對比，
/// 避開模糊邊緣與格線暈染，同時準確判定同色系／低色差方塊佔用狀態。
#[derive(Debug, Clone)]
pub struct BoardDetector {
    pub core_margin_ratio: f32,
}

impl Default for BoardDetector {
    fn default() -> Self {
        Self {
            core_margin_ratio: 0.275,
        }
    }
}

impl BoardDetector {
    pub fn new(core_margin_ratio: f32) -> Self {
        Self { core_margin_ratio }
    }

    pub fn detect(&self, board_bgr: &BgrImage, colors: &ColorCalibration) -> BoardDetection {
        if board_bgr.is_empty() {
            return BoardDetection {
                grid: [[false; 8]; 8],
                confidences: [[0.0; 8]; 8],
            };
        }

        let lab_img = bgr_to_lab(board_bgr);
        let gray_img = bgr_to_gray_f32(board_bgr);
        let h = lab_img.height;
        let w = lab_img.width;
        let m = self.core_margin_ratio;
        let color_thr = colors.board_delta_threshold;
        let tex_thr = colors.board_texture_threshold.max(7.5);

        let mut grid = [[false; 8]; 8];
        let mut confidences = [[0.0f32; 8]; 8];
        let mut patch_buf: Vec<[f32; 3]> = Vec::new();

        for r in 0..8 {
            let y0 = (((r as f32 + m) * h as f32 / 8.0) as usize).min(h - 1);
            let y1 = ((((r as f32 + 1.0 - m) * h as f32 / 8.0) as usize).max(y0 + 1)).min(h);
            let ty0 = (((r as f32 + 0.06) * h as f32 / 8.0) as usize).min(h - 1);
            let ty1 = ((((r as f32 + 0.94) * h as f32 / 8.0) as usize).max(ty0 + 1)).min(h);
            for c in 0..8 {
                let x0 = (((c as f32 + m) * w as f32 / 8.0) as usize).min(w - 1);
                let x1 = ((((c as f32 + 1.0 - m) * w as f32 / 8.0) as usize).max(x0 + 1)).min(w);
                let tx0 = (((c as f32 + 0.06) * w as f32 / 8.0) as usize).min(w - 1);
                let tx1 = ((((c as f32 + 0.94) * w as f32 / 8.0) as usize).max(tx0 + 1)).min(w);

                patch_buf.clear();
                for y in y0..y1 {
                    for x in x0..x1 {
                        patch_buf.push(lab_img.get(x, y));
                    }
                }

                let med_lab = median_lab(&patch_buf);
                let delta = lab_distance_scalar(med_lab, colors.empty_board_lab);
                let (std, lap) = patch_std_and_laplacian(&gray_img, tx0, ty0, tx1, ty1);
                let texture = std + 0.5 * lap;
                let bevel = cell_bevel_contrast(&gray_img, tx0, ty0, tx1, ty1);

                // 三段判定：
                // 1) 一般高對比色差：delta >= color_thr
                // 2) 同色系低色差方塊（例如粉配粉、藍配藍、棕配木紋）：具備明顯紋理且有一定色差
                // 3) 極端同色（ΔE ≈ 0）：具備強立體紋理且存在明確左上／右下倒角亮度差
                let color_hit = delta >= color_thr;
                let same_hue_hit = texture >= tex_thr && delta >= color_thr * 0.25;
                let bevel_hit = texture >= tex_thr * 1.15 && bevel >= 10.0;
                let occupied = color_hit || same_hue_hit || bevel_hit;

                let color_margin = (delta - color_thr).abs() / (color_thr * 0.55).max(8.0);
                let tex_margin = (texture - tex_thr) / (tex_thr * 0.5).max(4.0);
                let best_margin = if occupied && !color_hit {
                    tex_margin.max(0.25)
                } else {
                    color_margin
                };
                let conf = (0.5 + 0.5 * best_margin.tanh()).clamp(0.0, 1.0);

                grid[r][c] = occupied;
                confidences[r][c] = conf;
            }
        }

        BoardDetection { grid, confidences }
    }
}
