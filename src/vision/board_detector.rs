//! 8×8 棋盤抗模糊辨識器（核心內縮中位數取樣 + 信心度評估）。

use crate::models::{BoardDetection, ColorCalibration};
use crate::vision::color_model::{lab_distance_scalar, median_lab};
use crate::vision::img::{bgr_to_lab, BgrImage};

/// 透過每格中央 45%×45% 核心區域的 CIE LAB 中位數比對，
/// 避開模糊邊緣與格線暈染，準確判定 8×8 棋盤佔用狀態。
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
        let h = lab_img.height;
        let w = lab_img.width;
        let m = self.core_margin_ratio;
        let threshold = colors.board_delta_threshold;

        let mut grid = [[false; 8]; 8];
        let mut confidences = [[0.0f32; 8]; 8];
        let mut patch_buf: Vec<[f32; 3]> = Vec::new();

        for r in 0..8 {
            let y0 = (((r as f32 + m) * h as f32 / 8.0) as usize).min(h - 1);
            let y1 = ((((r as f32 + 1.0 - m) * h as f32 / 8.0) as usize).max(y0 + 1)).min(h);
            for c in 0..8 {
                let x0 = (((c as f32 + m) * w as f32 / 8.0) as usize).min(w - 1);
                let x1 = ((((c as f32 + 1.0 - m) * w as f32 / 8.0) as usize).max(x0 + 1)).min(w);

                patch_buf.clear();
                for y in y0..y1 {
                    for x in x0..x1 {
                        patch_buf.push(lab_img.get(x, y));
                    }
                }

                let med_lab = median_lab(&patch_buf);
                let delta = lab_distance_scalar(med_lab, colors.empty_board_lab);
                let occupied = delta >= threshold;
                let margin = (delta - threshold).abs() / (threshold * 0.55).max(8.0);
                let conf = (0.5 + 0.5 * margin.tanh()).clamp(0.0, 1.0);

                grid[r][c] = occupied;
                confidences[r][c] = conf;
            }
        }

        BoardDetection { grid, confidences }
    }
}
