"""64-bit Bitboard 8×8 棋盤運算引擎（支援橫直同步消除）。"""

from __future__ import annotations

from functools import lru_cache

from src.models import BlockShape

FULL_BOARD_MASK = (1 << 64) - 1

ROW_MASKS: tuple[int, ...] = tuple(0xFF << (r * 8) for r in range(8))
COL_MASKS: tuple[int, ...] = tuple(
    sum(1 << (r * 8 + c) for r in range(8)) for c in range(8)
)

# 36 個 3×3 區域遮罩，用於快速評估盤面是否保留大方塊活命空間
SQUARE_3X3_MASKS: tuple[int, ...] = tuple(
    sum(1 << ((r + dr) * 8 + (c + dc)) for dr in range(3) for dc in range(3))
    for r in range(6)
    for c in range(6)
)


@lru_cache(maxsize=256)
def generate_placements(cells: frozenset[tuple[int, int]]) -> tuple[tuple[int, int, int], ...]:
    """回傳指定正規化形狀在 8×8 棋盤上所有合法的 (row, col, bitmask)。"""
    if not cells:
        return ()
    max_r = max(r for r, _ in cells)
    max_c = max(c for _, c in cells)
    placements: list[tuple[int, int, int]] = []
    for r in range(8 - max_r):
        for c in range(8 - max_c):
            mask = 0
            for dr, dc in cells:
                mask |= 1 << ((r + dr) * 8 + (c + dc))
            placements.append((r, c, mask))
    return tuple(placements)


def can_place(board: int, piece_mask: int) -> bool:
    """檢查該位置是否可合法放入方塊（無重疊）。"""
    return (board & piece_mask) == 0


def apply_move(board: int, piece_mask: int) -> tuple[int, tuple[int, ...], tuple[int, ...]]:
    """
    放入方塊並執行「橫直同步消除」。
    回傳 (消除後棋盤, 消除的列索引, 消除的行索引)。
    """
    merged = board | piece_mask
    cleared_rows: list[int] = []
    cleared_cols: list[int] = []
    clear_mask = 0

    for r, r_mask in enumerate(ROW_MASKS):
        if (merged & r_mask) == r_mask:
            cleared_rows.append(r)
            clear_mask |= r_mask

    for c, c_mask in enumerate(COL_MASKS):
        if (merged & c_mask) == c_mask:
            cleared_cols.append(c)
            clear_mask |= c_mask

    cleared_board = merged & ~clear_mask
    return cleared_board, tuple(cleared_rows), tuple(cleared_cols)


def shape_placements(shape: BlockShape) -> tuple[tuple[int, int, int], ...]:
    """取得 BlockShape 的所有預計算放置遮罩。"""
    return generate_placements(shape.cells)
