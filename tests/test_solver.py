"""三塊全排列求解器單元測試（順序相依消除、Combo 優先、效能驗證）。"""

from __future__ import annotations

import unittest

from src.shapes import find_shape_by_cells
from src.solver.search import BlockBlastSolver


def _grid_to_bits(rows: list[str]) -> int:
    bits = 0
    for r, line in enumerate(rows):
        for c, ch in enumerate(line):
            if ch == "#":
                bits |= 1 << (r * 8 + c)
    return bits


class TestSolver(unittest.TestCase):
    def setUp(self) -> None:
        self.solver = BlockBlastSolver()

    def test_clear_unlocks_next_piece(self) -> None:
        """
        盤面幾乎全滿，目前放不下 3×3；
        但先放 1×1 到 (0, 7) 與 (1, 7) 與 (2, 7)（透過 1×3 直條）同時消掉前 3 列後，
        就清出完整 3×8 空間讓 3×3 成功放入！
        """
        board = _grid_to_bits([
            "#######.",
            "#######.",
            "#######.",
            "########",
            "########",
            "########",
            "########",
            "########",
        ])
        # 第 3~7 列原本不能全滿（實務上會已消），改留一個洞讓盤面合法但放不下 3×3
        board = _grid_to_bits([
            "#######.",
            "#######.",
            "#######.",
            "#######.",
            "######.#",
            "#####.##",
            "####.###",
            "###.####",
        ])
        big_3x3 = find_shape_by_cells(
            frozenset((r, c) for r in range(3) for c in range(3))
        ).with_slot(0)
        bar_3x1 = find_shape_by_cells(frozenset({(0, 0), (1, 0), (2, 0)})).with_slot(1)
        dot_1x1 = find_shape_by_cells(frozenset({(0, 0)})).with_slot(2)

        plan = self.solver.solve(board, [big_3x3, bar_3x1, dot_1x1])
        self.assertIsNotNone(plan)
        assert plan is not None
        self.assertEqual(len(plan.steps), 3)
        # 必須先放 bar_3x1（slot 1）把前 3 列消掉，後面才放得進 big_3x3（slot 0）
        slot_order = [s.slot_index for s in plan.steps]
        self.assertLess(slot_order.index(1), slot_order.index(0))
        self.assertGreaterEqual(plan.total_lines_cleared, 3)

    def test_combo_priority_over_non_clearing(self) -> None:
        """當有明顯消除機會時，求解器應優先選擇觸發消除維持 Combo。"""
        board = _grid_to_bits([
            ".......#",
            "........",
            "........",
            "........",
            "........",
            "........",
            "........",
            "#######.",
        ])
        dot = find_shape_by_cells(frozenset({(0, 0)})).with_slot(0)
        bar2 = find_shape_by_cells(frozenset({(0, 0), (0, 1)})).with_slot(1)
        sq2 = find_shape_by_cells(frozenset({(0, 0), (0, 1), (1, 0), (1, 1)})).with_slot(2)

        plan = self.solver.solve(board, [dot, bar2, sq2])
        self.assertIsNotNone(plan)
        assert plan is not None
        self.assertGreaterEqual(plan.total_lines_cleared, 1)
        self.assertLess(plan.elapsed_ms, 500.0)

    def test_unsolvable_returns_none(self) -> None:
        """棋盤幾乎填滿且無任何消除可解時，應回傳 None。"""
        board = _grid_to_bits([
            "#.######",
            "###.####",
            "#.######",
            "####.###",
            "##.#####",
            "#####.##",
            "#.######",
            "###.####",
        ])
        big_3x3 = find_shape_by_cells(
            frozenset((r, c) for r in range(3) for c in range(3))
        ).with_slot(0)
        plan = self.solver.solve(board, [big_3x3, None, None])
        self.assertIsNone(plan)


if __name__ == "__main__":
    unittest.main()
