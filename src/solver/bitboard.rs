//! 64-bit Bitboard 8×8 棋盤運算引擎（支援橫直同步消除）。

use crate::models::BlockShape;

/// 每列（橫排）8 格的位元遮罩。
pub const ROW_MASKS: [u64; 8] = [
    0xFFu64 << 0,
    0xFFu64 << 8,
    0xFFu64 << 16,
    0xFFu64 << 24,
    0xFFu64 << 32,
    0xFFu64 << 40,
    0xFFu64 << 48,
    0xFFu64 << 56,
];

/// 每行（直排）8 格的位元遮罩。
pub const COL_MASKS: [u64; 8] = [
    0x0101_0101_0101_0101u64 << 0,
    0x0101_0101_0101_0101u64 << 1,
    0x0101_0101_0101_0101u64 << 2,
    0x0101_0101_0101_0101u64 << 3,
    0x0101_0101_0101_0101u64 << 4,
    0x0101_0101_0101_0101u64 << 5,
    0x0101_0101_0101_0101u64 << 6,
    0x0101_0101_0101_0101u64 << 7,
];

/// 預計算 36 個 3×3 區域遮罩，用於快速評估盤面是否保留大方塊活命空間。
pub const SQUARE_3X3_MASKS: [u64; 36] = build_square_3x3_masks();

const fn build_square_3x3_masks() -> [u64; 36] {
    let mut masks = [0u64; 36];
    let mut idx = 0usize;
    let mut r = 0usize;
    while r < 6 {
        let mut c = 0usize;
        while c < 6 {
            let mut m = 0u64;
            let mut dr = 0usize;
            while dr < 3 {
                let mut dc = 0usize;
                while dc < 3 {
                    m |= 1u64 << ((r + dr) * 8 + (c + dc));
                    dc += 1;
                }
                dr += 1;
            }
            masks[idx] = m;
            idx += 1;
            c += 1;
        }
        r += 1;
    }
    masks
}

/// 回傳指定正規化形狀在 8×8 棋盤上所有合法的 `(row, col, bitmask)`。
pub fn generate_placements(cells: &[(i32, i32)]) -> Vec<(usize, usize, u64)> {
    if cells.is_empty() {
        return Vec::new();
    }
    let max_r = cells.iter().map(|&(r, _)| r).max().unwrap_or(0) as usize;
    let max_c = cells.iter().map(|&(_, c)| c).max().unwrap_or(0) as usize;
    if max_r >= 8 || max_c >= 8 {
        return Vec::new();
    }

    let mut placements = Vec::with_capacity((8 - max_r) * (8 - max_c));
    for r in 0..(8 - max_r) {
        for c in 0..(8 - max_c) {
            let mut mask = 0u64;
            for &(dr, dc) in cells {
                mask |= 1u64 << ((r + dr as usize) * 8 + (c + dc as usize));
            }
            placements.push((r, c, mask));
        }
    }
    placements
}

/// 檢查該位置是否可合法放入方塊（無重疊）。
#[inline]
pub fn can_place(board: u64, piece_mask: u64) -> bool {
    (board & piece_mask) == 0
}

/// 放入方塊並執行「橫直同步消除」。
/// 回傳 `(消除後棋盤, 消除的列索引, 消除的行索引)`。
pub fn apply_move(board: u64, piece_mask: u64) -> (u64, Vec<usize>, Vec<usize>) {
    let merged = board | piece_mask;
    let mut cleared_rows = Vec::new();
    let mut cleared_cols = Vec::new();
    let mut clear_mask = 0u64;

    for (r, &r_mask) in ROW_MASKS.iter().enumerate() {
        if (merged & r_mask) == r_mask {
            cleared_rows.push(r);
            clear_mask |= r_mask;
        }
    }

    for (c, &c_mask) in COL_MASKS.iter().enumerate() {
        if (merged & c_mask) == c_mask {
            cleared_cols.push(c);
            clear_mask |= c_mask;
        }
    }

    let cleared_board = merged & !clear_mask;
    (cleared_board, cleared_rows, cleared_cols)
}

/// 取得 BlockShape 的所有合法放置遮罩。
pub fn shape_placements(shape: &BlockShape) -> Vec<(usize, usize, u64)> {
    generate_placements(&shape.cells)
}
