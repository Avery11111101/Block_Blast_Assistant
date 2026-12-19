"""Bitboard 放塊與橫直同步消除單元測試。"""

from __future__ import annotations

import unittest

from src.solver.bitboard import apply_move, can_place


def _grid_to_bits(rows: list[str]) -> int:
    bits = 0
    for r, line in enumerate(rows):
        for c, ch in enumerate(line):
            if ch == "#":
                bits |= 1 << (r * 8 + c)
    return bits


class TestBitboard(unittest.TestCase):
    def test_simultaneous_row_and_col_clear(self) -> None:
        # 第 2 列缺 (2, 3)，第 3 行缺 (2, 3)，放一顆在 (2, 3) 應同時消除整列與整行
        board = _grid_to_bits([
            "...#....",
            "...#....",
            "###.####",
            "...#....",
            "...#....",
            "...#....",
            "...#....",
            "...#....",
        ])
        piece_mask = 1 << (2 * 8 + 3)
        self.assertTrue(can_place(board, piece_mask))

        after, c_rows, c_cols = apply_move(board, piece_mask)
        self.assertEqual(c_rows, (2,))
        self.assertEqual(c_cols, (3,))
        self.assertEqual(after, 0)

    def test_overlap_rejected(self) -> None:
        board = 1 << (0 * 8 + 0)
        self.assertFalse(can_place(board, 1 << 0))
        self.assertTrue(can_place(board, 1 << 1))


if __name__ == "__main__":
    unittest.main()
