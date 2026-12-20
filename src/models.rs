//! 核心資料模型定義。

use serde::{Deserialize, Serialize};

/// 螢幕上的矩形區域（像素座標）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Region {
    pub left: i32,
    pub top: i32,
    pub width: i32,
    pub height: i32,
}

impl Region {
    pub fn new(left: i32, top: i32, width: i32, height: i32) -> Self {
        Self {
            left,
            top,
            width: width.max(1),
            height: height.max(1),
        }
    }

    pub fn offset(self, dx: i32, dy: i32) -> Self {
        Self {
            left: self.left + dx,
            top: self.top + dy,
            width: self.width,
            height: self.height,
        }
    }
}

fn default_empty_board_lab() -> [f32; 3] {
    [20.0, 134.0, 108.0]
}

fn default_tray_bg_lab() -> [f32; 3] {
    [38.0, 135.0, 100.0]
}

fn default_board_delta_threshold() -> f32 {
    22.0
}

fn default_tray_delta_threshold() -> f32 {
    24.0
}

fn default_tray_cell_scale() -> f32 {
    0.48
}

fn default_empty_board_texture() -> f32 {
    2.5
}

fn default_board_texture_threshold() -> f32 {
    9.5
}

fn default_detect_hz() -> f32 {
    5.0
}

fn default_recalc_interval_sec() -> f32 {
    3.0
}

fn default_drag_hold_ms() -> u64 {
    160
}

fn default_drag_duration_ms() -> u64 {
    260
}

fn default_drag_offset_cells_y() -> f32 {
    -2.0
}

fn default_drag_gain_x() -> f32 {
    1.45
}

fn default_drag_gain_y() -> f32 {
    1.45
}

/// 自動拖曳控制模式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum DragMode {
    /// 快速盲拖（使用校準後的偏移與倍率參數單次平滑拖曳）。
    FastOpenLoop,
    /// 視覺相對放置（免手動校準：即時追蹤移動方塊、量測縮放與網格相對位置、邊放邊微調）。
    #[default]
    VisualClosedLoop,
}

impl DragMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::FastOpenLoop => "⚡ 快速盲拖",
            Self::VisualClosedLoop => "👁 視覺相對放置（免校準）",
        }
    }
}

/// CIE LAB 色彩校準參數（抵抗低畫質與偏色，數值採 OpenCV 8-bit 縮放慣例）。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ColorCalibration {
    #[serde(default = "default_empty_board_lab")]
    pub empty_board_lab: [f32; 3],
    #[serde(default = "default_tray_bg_lab")]
    pub tray_bg_lab: [f32; 3],
    #[serde(default = "default_board_delta_threshold")]
    pub board_delta_threshold: f32,
    #[serde(default = "default_tray_delta_threshold")]
    pub tray_delta_threshold: f32,
    /// 下方預覽方塊單格相對於棋盤單格的縮放比例。
    #[serde(default = "default_tray_cell_scale")]
    pub tray_cell_scale: f32,
    /// 空格內部紋理基準值（std + 0.5 * laplacian），供同色系低色差方塊辨識。
    #[serde(default = "default_empty_board_texture")]
    pub empty_board_texture: f32,
    /// 棋盤格子立體紋理／倒角判定門檻（超過此值可視為有方塊）。
    #[serde(default = "default_board_texture_threshold")]
    pub board_texture_threshold: f32,
}

impl Default for ColorCalibration {
    fn default() -> Self {
        Self {
            empty_board_lab: default_empty_board_lab(),
            tray_bg_lab: default_tray_bg_lab(),
            board_delta_threshold: default_board_delta_threshold(),
            tray_delta_threshold: default_tray_delta_threshold(),
            tray_cell_scale: default_tray_cell_scale(),
            empty_board_texture: default_empty_board_texture(),
            board_texture_threshold: default_board_texture_threshold(),
        }
    }
}

/// 單一遊戲畫面來源的完整校準設定。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CalibrationProfile {
    #[serde(default)]
    pub window_title: Option<String>,
    #[serde(default)]
    pub relative_to_window: bool,
    #[serde(default = "default_detect_hz")]
    pub detect_hz: f32,
    #[serde(default = "default_recalc_interval_sec")]
    pub recalc_interval_sec: f32,
    /// 長壓方塊等待放大至棋盤比例的時間（毫秒）。
    #[serde(default = "default_drag_hold_ms")]
    pub drag_hold_ms: u64,
    /// 拖曳移動至目標格子的動畫時間（毫秒）。
    #[serde(default = "default_drag_duration_ms")]
    pub drag_duration_ms: u64,
    /// 手機/iPhone 鏡像拖曳時方塊相對於游標的垂直偏移（以棋盤格數為單位，負值代表方塊在游標上方）。
    #[serde(default = "default_drag_offset_cells_y")]
    pub drag_offset_cells_y: f32,
    /// 手機/iPhone 鏡像拖曳時的水平位移放大倍率（>1 代表方塊比游標移動更快）。
    #[serde(default = "default_drag_gain_x")]
    pub drag_gain_x: f32,
    /// 手機/iPhone 鏡像拖曳時的垂直位移放大倍率（>1 代表方塊比游標移動更快）。
    #[serde(default = "default_drag_gain_y")]
    pub drag_gain_y: f32,
    /// 自動拖曳模式（快速盲拖或視覺閉迴路）。
    #[serde(default)]
    pub drag_mode: DragMode,
    pub board_region: Region,
    pub tray_region: Region,
    #[serde(default)]
    pub colors: ColorCalibration,
}

/// 單一待放置方塊的正規化形狀。
#[derive(Debug, Clone, PartialEq)]
pub struct BlockShape {
    pub name: String,
    /// 已正規化至左上角 (0, 0) 且升冪排序去重的 (row, col) 座標。
    pub cells: Vec<(i32, i32)>,
    pub confidence: f32,
    pub slot_index: i32,
}

impl BlockShape {
    pub fn new(name: impl Into<String>, cells: Vec<(i32, i32)>) -> Self {
        Self {
            name: name.into(),
            cells,
            confidence: 1.0,
            slot_index: -1,
        }
    }

    pub fn height(&self) -> usize {
        self.cells
            .iter()
            .map(|(r, _)| (*r + 1) as usize)
            .max()
            .unwrap_or(0)
    }

    pub fn width(&self) -> usize {
        self.cells
            .iter()
            .map(|(_, c)| (*c + 1) as usize)
            .max()
            .unwrap_or(0)
    }

    pub fn size(&self) -> usize {
        self.cells.len()
    }

    pub fn with_slot(&self, slot_index: i32, confidence: Option<f32>) -> Self {
        Self {
            name: self.name.clone(),
            cells: self.cells.clone(),
            confidence: confidence.unwrap_or(self.confidence),
            slot_index,
        }
    }
}

/// 8×8 棋盤辨識結果。
#[derive(Debug, Clone, PartialEq)]
pub struct BoardDetection {
    pub grid: [[bool; 8]; 8],
    pub confidences: [[f32; 8]; 8],
}

impl BoardDetection {
    pub fn empty() -> Self {
        Self {
            grid: [[false; 8]; 8],
            confidences: [[1.0; 8]; 8],
        }
    }

    pub fn to_bitboard(&self) -> u64 {
        let mut bits = 0u64;
        for r in 0..8 {
            for c in 0..8 {
                if self.grid[r][c] {
                    bits |= 1u64 << (r * 8 + c);
                }
            }
        }
        bits
    }

    pub fn from_bitboard(bits: u64) -> Self {
        let mut grid = [[false; 8]; 8];
        for (r, row) in grid.iter_mut().enumerate() {
            for (c, cell) in row.iter_mut().enumerate() {
                *cell = ((bits >> (r * 8 + c)) & 1) != 0;
            }
        }
        Self {
            grid,
            confidences: [[1.0; 8]; 8],
        }
    }

    pub fn occupied_count(&self) -> usize {
        self.to_bitboard().count_ones() as usize
    }
}

/// 單一步驟的放置指引與消除預覽。
#[derive(Debug, Clone, PartialEq)]
pub struct PlacementStep {
    pub slot_index: i32,
    pub shape: BlockShape,
    pub row: usize,
    pub col: usize,
    pub cleared_rows: Vec<usize>,
    pub cleared_cols: Vec<usize>,
    pub board_before: u64,
    pub board_after: u64,
}

impl PlacementStep {
    pub fn lines_cleared(&self) -> usize {
        self.cleared_rows.len() + self.cleared_cols.len()
    }

    pub fn placed_cells(&self) -> Vec<(usize, usize)> {
        self.shape
            .cells
            .iter()
            .map(|&(dr, dc)| (self.row + dr as usize, self.col + dc as usize))
            .collect()
    }
}

/// 完整一輪（最多 3 塊）的最佳放置方案。
#[derive(Debug, Clone, PartialEq)]
pub struct SolutionPlan {
    pub steps: Vec<PlacementStep>,
    pub score: f64,
    pub total_lines_cleared: usize,
    pub combo_steps: usize,
    pub is_all_clear: bool,
    pub elapsed_ms: f64,
}
