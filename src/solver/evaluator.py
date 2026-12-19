"""極限高分 / Combo 優先啟發式評分引擎。"""

from __future__ import annotations

from src.solver.bitboard import COL_MASKS, ROW_MASKS, SQUARE_3X3_MASKS

# 每列 / 每行轉為 8-bit 整數後的預計算表：
# (轉換次數, 是否接近滿排潛力分數)
_LINE_TRANSITIONS: tuple[int, ...] = tuple(
    sum(((b >> i) & 1) != ((b >> (i + 1)) & 1) for i in range(7))
    for b in range(256)
)
_LINE_POTENTIAL: tuple[float, ...] = tuple(
    3.5 if bin(b).count("1") == 7 else (1.5 if bin(b).count("1") == 6 else 0.0)
    for b in range(256)
)


def _count_isolated_holes(board: int) -> int:
    """計算四鄰皆滿（或為棋盤邊界）的 1×1 孤立死洞數量。"""
    empty = (~board) & 0xFFFFFFFFFFFFFFFF
    if empty == 0:
        return 0
    # 上下左右任一相鄰格為空的區域不是孤立洞
    # 橫向移位需遮罩左右邊界避免跨行汙染
    not_left_col = 0xFEFEFEFEFEFEFEFE
    not_right_col = 0x7F7F7F7F7F7F7F7F
    has_empty_neighbor = (
        (empty >> 8)
        | ((empty << 8) & 0xFFFFFFFFFFFFFFFF)
        | ((empty & not_left_col) >> 1)
        | ((empty & not_right_col) << 1)
    )
    isolated = empty & ~has_empty_neighbor
    return isolated.bit_count()


def evaluate_board_cleanliness(board: int) -> float:
    """評估單一盤面的整潔度、生存空間與下輪連消潛力。"""
    empty_cells = 64 - board.bit_count()
    score = empty_cells * 2.8

    # 計算 3×3 可放空間數（保護下一輪大塊不暴斃）
    open_3x3 = 0
    for mask in SQUARE_3X3_MASKS:
        if (board & mask) == 0:
            open_3x3 += 1
    score += open_3x3 * 4.5
    if open_3x3 == 0:
        score -= 45.0

    # 橫排轉換次數與接近滿排潛力
    transitions = 0
    potential = 0.0
    for r in range(8):
        byte_val = (board >> (r * 8)) & 0xFF
        transitions += _LINE_TRANSITIONS[byte_val]
        potential += _LINE_POTENTIAL[byte_val]

    # 直排轉換次數與接近滿排潛力
    for c, c_mask in enumerate(COL_MASKS):
        col_bits = board & c_mask
        filled = col_bits.bit_count()
        if filled == 7:
            potential += 3.5
        elif filled == 6:
            potential += 1.5
        # 快速計算直排相鄰位元變化（同列相鄰移 8 bits）
        shifted = (col_bits >> 8) & c_mask
        # 扣除最上方越界邊緣
        transitions += ((col_bits ^ shifted) & (c_mask >> 8)).bit_count()

    score -= transitions * 1.8
    score += potential

    # 孤立 1×1 死洞重罰
    score -= _count_isolated_holes(board) * 18.0
    return score


def multi_line_bonus(lines_in_step: int) -> float:
    """單步同時消除多行/多列的額外高分獎勵。"""
    if lines_in_step <= 1:
        return 0.0
    if lines_in_step == 2:
        return 45.0
    if lines_in_step == 3:
        return 115.0
    return 115.0 + (lines_in_step - 3) * 95.0


def score_complete_plan(
    final_board: int,
    total_lines_cleared: int,
    step_multi_bonus: float,
    combo_steps: int,
) -> float:
    """
    極限高分 / Combo 優先的完整回合評分：
    1. 維持連消（本輪至少消 1 排）為最高優先。
    2. 單步多排同消、多步連消與全清給予巨額獎勵。
    3. 盤面整潔度與 3×3 活命空間作為次高權重，避免為了貪消而下輪卡死。
    """
    score = evaluate_board_cleanliness(final_board)

    if total_lines_cleared > 0:
        # 維持 Combo 不斷線的核心加成
        score += 220.0
        score += total_lines_cleared * 55.0
        score += step_multi_bonus

    if combo_steps >= 2:
        score += (combo_steps - 1) * 35.0

    if final_board == 0:
        score += 500.0

    return score
