//! 極限高分 / Combo 優先啟發式評分引擎。

use crate::solver::bitboard::{COL_MASKS, SQUARE_3X3_MASKS};

/// 每列 8-bit 整數的相鄰狀態轉換次數預計算表。
const LINE_TRANSITIONS: [u32; 256] = build_line_transitions();

const fn build_line_transitions() -> [u32; 256] {
    let mut table = [0u32; 256];
    let mut b = 0usize;
    while b < 256 {
        let mut t = 0u32;
        let mut i = 0usize;
        while i < 7 {
            if ((b >> i) & 1) != ((b >> (i + 1)) & 1) {
                t += 1;
            }
            i += 1;
        }
        table[b] = t;
        b += 1;
    }
    table
}

/// 計算四鄰皆滿（或為棋盤邊界）的 1×1 孤立死洞數量。
#[inline]
fn count_isolated_holes(board: u64) -> u32 {
    let empty = !board;
    if empty == 0 {
        return 0;
    }
    let not_left_col = 0xFEFE_FEFE_FEFE_FEFEu64;
    let not_right_col = 0x7F7F_7F7F_7F7F_7F7Fu64;
    let has_empty_neighbor = (empty >> 8)
        | (empty << 8)
        | ((empty & not_left_col) >> 1)
        | ((empty & not_right_col) << 1);
    (empty & !has_empty_neighbor).count_ones()
}

/// 評估單一盤面的整潔度、生存空間與下輪連消潛力。
pub fn evaluate_board_cleanliness(board: u64) -> f64 {
    let empty_cells = 64 - board.count_ones();
    let mut score = (empty_cells as f64) * 2.8;

    // 計算 3×3 可放空間數（保護下一輪大塊不暴斃）
    let mut open_3x3 = 0u32;
    for &mask in &SQUARE_3X3_MASKS {
        if (board & mask) == 0 {
            open_3x3 += 1;
        }
    }
    score += (open_3x3 as f64) * 4.5;
    if open_3x3 == 0 {
        score -= 45.0;
    }

    // 橫排轉換次數與接近滿排潛力
    let mut transitions = 0u32;
    let mut potential = 0.0f64;
    for r in 0..8 {
        let byte_val = ((board >> (r * 8)) & 0xFF) as usize;
        transitions += LINE_TRANSITIONS[byte_val];
        let ones = (byte_val as u8).count_ones();
        if ones == 7 {
            potential += 3.5;
        } else if ones == 6 {
            potential += 1.5;
        }
    }

    // 直排轉換次數與接近滿排潛力
    for &c_mask in &COL_MASKS {
        let col_bits = board & c_mask;
        let filled = col_bits.count_ones();
        if filled == 7 {
            potential += 3.5;
        } else if filled == 6 {
            potential += 1.5;
        }
        let shifted = (col_bits >> 8) & c_mask;
        transitions += ((col_bits ^ shifted) & (c_mask >> 8)).count_ones();
    }

    score -= (transitions as f64) * 1.8;
    score += potential;

    // 孤立 1×1 死洞重罰
    score -= (count_isolated_holes(board) as f64) * 18.0;
    score
}

/// 單步同時消除多行/多列的額外高分獎勵。
#[inline]
pub fn multi_line_bonus(lines_in_step: usize) -> f64 {
    match lines_in_step {
        0 | 1 => 0.0,
        2 => 45.0,
        3 => 115.0,
        n => 115.0 + ((n - 3) as f64) * 95.0,
    }
}

/// 極限高分 / Combo 優先的完整回合評分：
/// 1. 維持連消（本輪至少消 1 排）為最高優先。
/// 2. 單步多排同消、多步連消與全清給予巨額獎勵。
/// 3. 盤面整潔度與 3×3 活命空間作為次高權重，避免為了貪消而下輪卡死。
pub fn score_complete_plan(
    final_board: u64,
    total_lines_cleared: usize,
    step_multi_bonus: f64,
    combo_steps: usize,
) -> f64 {
    let mut score = evaluate_board_cleanliness(final_board);

    if total_lines_cleared > 0 {
        score += 220.0;
        score += (total_lines_cleared as f64) * 55.0;
        score += step_multi_bonus;
    }

    if combo_steps >= 2 {
        score += ((combo_steps - 1) as f64) * 35.0;
    }

    if final_board == 0 {
        score += 500.0;
    }

    score
}
