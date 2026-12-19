"""三塊方塊全排列（含消除連鎖模擬）最佳路徑搜尋器。"""

from __future__ import annotations

import itertools
import time

from src.models import BlockShape, PlacementStep, SolutionPlan
from src.solver.bitboard import apply_move, can_place, shape_placements
from src.solver.evaluator import (
    evaluate_board_cleanliness,
    multi_line_bonus,
    score_complete_plan,
)


class BlockBlastSolver:
    """
    搜尋所有待放方塊（1～3 塊）的完整放置順序與位置。
    - 支援「放完一塊 → 橫直同步消除 → 再放下一塊」的連鎖機制。
    - 優先使用帶消除保護的 Beam DFS 達成毫秒級響應；
      若 Beam 搜尋無解，自動切換為無剪枝完整搜尋，確保絕不漏解。
    """

    def __init__(self, beam_widths: tuple[int, ...] = (18, 14, 10)) -> None:
        self.beam_widths = beam_widths

    def solve(
        self,
        board: int,
        tray_shapes: list[BlockShape | None],
    ) -> SolutionPlan | None:
        t0 = time.perf_counter()
        active_shapes = [s for s in tray_shapes if s is not None and s.size > 0]
        if not active_shapes:
            return None

        # 先執行高速 Beam 搜尋
        best = self._search_all_orders(board, active_shapes, use_beam=True)
        # 若 Beam 搜尋找不到可行解（例如極窄殘局），自動退回精確完整搜尋確認
        if best is None:
            best = self._search_all_orders(board, active_shapes, use_beam=False)

        if best is None:
            return None

        elapsed_ms = (time.perf_counter() - t0) * 1000.0
        return SolutionPlan(
            steps=best.steps,
            score=best.score,
            total_lines_cleared=best.total_lines_cleared,
            combo_steps=best.combo_steps,
            is_all_clear=best.is_all_clear,
            elapsed_ms=elapsed_ms,
        )

    def _search_all_orders(
        self,
        board: int,
        shapes: list[BlockShape],
        use_beam: bool,
    ) -> SolutionPlan | None:
        best_plan: SolutionPlan | None = None
        seen_signatures: set[tuple[frozenset[tuple[int, int]], ...]] = set()

        for perm in itertools.permutations(shapes):
            # 若兩塊形狀完全相同，跳過重複排列以省去多餘搜尋
            sig = tuple(s.cells for s in perm)
            if sig in seen_signatures:
                continue
            seen_signatures.add(sig)

            plan = self._dfs(
                board=board,
                order=perm,
                depth=0,
                steps_acc=[],
                total_lines=0,
                multi_bonus_acc=0.0,
                combo_steps=0,
                use_beam=use_beam,
                best_so_far=best_plan,
            )
            if plan is not None and (best_plan is None or plan.score > best_plan.score):
                best_plan = plan

        return best_plan

    def _dfs(
        self,
        board: int,
        order: tuple[BlockShape, ...],
        depth: int,
        steps_acc: list[PlacementStep],
        total_lines: int,
        multi_bonus_acc: float,
        combo_steps: int,
        use_beam: bool,
        best_so_far: SolutionPlan | None,
    ) -> SolutionPlan | None:
        if depth == len(order):
            final_score = score_complete_plan(
                final_board=board,
                total_lines_cleared=total_lines,
                step_multi_bonus=multi_bonus_acc,
                combo_steps=combo_steps,
            )
            return SolutionPlan(
                steps=tuple(steps_acc),
                score=final_score,
                total_lines_cleared=total_lines,
                combo_steps=combo_steps,
                is_all_clear=(board == 0),
            )

        shape = order[depth]
        placements = shape_placements(shape)
        candidates: list[tuple[float, int, int, int, tuple[int, ...], tuple[int, ...]]] = []

        for r, c, mask in placements:
            if not can_place(board, mask):
                continue
            next_board, c_rows, c_cols = apply_move(board, mask)
            lines = len(c_rows) + len(c_cols)

            if depth == len(order) - 1:
                # 最後一步直接算精確總分，只取最高分即可
                m_bonus = multi_line_bonus(lines)
                cand_score = score_complete_plan(
                    final_board=next_board,
                    total_lines_cleared=total_lines + lines,
                    step_multi_bonus=multi_bonus_acc + m_bonus,
                    combo_steps=combo_steps + (1 if lines > 0 else 0),
                )
            else:
                # 中間層啟發式排序：優先保留有消除與盤面整潔的分支
                cand_score = evaluate_board_cleanliness(next_board) + lines * 70.0 + multi_line_bonus(lines)

            candidates.append((cand_score, r, c, next_board, c_rows, c_cols))

        if not candidates:
            return None

        # 最後一步直接回傳最高分，不需再遞迴
        if depth == len(order) - 1:
            best_cand = max(candidates, key=lambda item: item[0])
            cand_score, r, c, next_board, c_rows, c_cols = best_cand
            lines = len(c_rows) + len(c_cols)
            step = PlacementStep(
                slot_index=shape.slot_index,
                shape=shape,
                row=r,
                col=c,
                cleared_rows=c_rows,
                cleared_cols=c_cols,
                board_before=board,
                board_after=next_board,
            )
            return SolutionPlan(
                steps=tuple(steps_acc + [step]),
                score=cand_score,
                total_lines_cleared=total_lines + lines,
                combo_steps=combo_steps + (1 if lines > 0 else 0),
                is_all_clear=(next_board == 0),
            )

        candidates.sort(key=lambda item: item[0], reverse=True)
        if use_beam:
            width = self.beam_widths[min(depth, len(self.beam_widths) - 1)]
            # 確保有消除的走法與最高分盤面都在候選中
            clearing = [c for c in candidates if (len(c[4]) + len(c[5])) > 0]
            non_clearing = [c for c in candidates if (len(c[4]) + len(c[5])) == 0]
            selected = clearing[: max(width // 2, 8)]
            remaining_slots = max(0, width - len(selected))
            selected.extend(non_clearing[:remaining_slots])
            if len(selected) < width and len(clearing) > len(selected):
                selected.extend(clearing[len(selected):width])
            candidates = selected

        local_best = best_so_far
        for _, r, c, next_board, c_rows, c_cols in candidates:
            lines = len(c_rows) + len(c_cols)
            step = PlacementStep(
                slot_index=shape.slot_index,
                shape=shape,
                row=r,
                col=c,
                cleared_rows=c_rows,
                cleared_cols=c_cols,
                board_before=board,
                board_after=next_board,
            )
            steps_acc.append(step)
            res = self._dfs(
                board=next_board,
                order=order,
                depth=depth + 1,
                steps_acc=steps_acc,
                total_lines=total_lines + lines,
                multi_bonus_acc=multi_bonus_acc + multi_line_bonus(lines),
                combo_steps=combo_steps + (1 if lines > 0 else 0),
                use_beam=use_beam,
                best_so_far=local_best,
            )
            steps_acc.pop()
            if res is not None and (local_best is None or res.score > local_best.score):
                local_best = res

        return local_best
