"""互動式 8×8 棋盤指引畫布（支援總覽 / 分步消除預覽 / 點擊翻轉修正）。"""

from __future__ import annotations

import tkinter as tk
from typing import Callable

from src.models import BoardDetection, SolutionPlan

# 三個步驟的高對比配色 (填色, 邊框色, 文字色)
STEP_PALETTE: tuple[tuple[str, str, str], ...] = (
    ("#0284c7", "#38bdf8", "#f0f9ff"),  # 步驟 1：青藍
    ("#d97706", "#fbbf24", "#fffbeb"),  # 步驟 2：琥珀橘
    ("#16a34a", "#4ade80", "#f0fdf4"),  # 步驟 3：螢光綠
)

BG_DARK = "#0f172a"
CELL_EMPTY = "#1e293b"
CELL_FILLED = "#475569"
CELL_FILLED_BORDER = "#64748b"
GRID_LINE = "#334155"
CLEAR_HIGHLIGHT = "#fde047"
LOW_CONF_BORDER = "#facc15"


class BoardCanvas(tk.Canvas):
    """顯示 8×8 盤面、步驟 1→2→3 指引，並支援點擊任一格手動修正。"""

    def __init__(
        self,
        parent: tk.Misc,
        cell_size: int = 46,
        on_toggle_cell: Callable[[int, int], None] | None = None,
    ) -> None:
        self.cell_size = cell_size
        self.pad = 12
        total = self.pad * 2 + self.cell_size * 8
        super().__init__(
            parent,
            width=total,
            height=total,
            bg=BG_DARK,
            highlightthickness=0,
            cursor="hand2",
        )
        self._on_toggle_cell = on_toggle_cell
        self._detection: BoardDetection | None = None
        self._plan: SolutionPlan | None = None
        self._view_mode: int = 0  # 0=總覽, 1/2/3=對應第 1/2/3 步

        self.bind("<Button-1>", self._handle_click)
        self.redraw()

    def set_state(
        self,
        detection: BoardDetection | None,
        plan: SolutionPlan | None,
        view_mode: int = 0,
    ) -> None:
        self._detection = detection
        self._plan = plan
        self._view_mode = view_mode
        self.redraw()

    def set_view_mode(self, view_mode: int) -> None:
        self._view_mode = view_mode
        self.redraw()

    def _cell_rect(self, r: int, c: int) -> tuple[int, int, int, int]:
        x0 = self.pad + c * self.cell_size
        y0 = self.pad + r * self.cell_size
        return x0, y0, x0 + self.cell_size, y0 + self.cell_size

    def _handle_click(self, event: tk.Event) -> None:
        if self._on_toggle_cell is None:
            return
        c = (event.x - self.pad) // self.cell_size
        r = (event.y - self.pad) // self.cell_size
        if 0 <= r < 8 and 0 <= c < 8:
            self._on_toggle_cell(int(r), int(c))

    def redraw(self) -> None:
        self.delete("all")

        # 決定要畫哪一個盤面基準
        if self._plan is not None and 1 <= self._view_mode <= len(self._plan.steps):
            step = self._plan.steps[self._view_mode - 1]
            base_bits = step.board_before
            show_conf = (self._view_mode == 1)
        elif self._detection is not None:
            base_bits = self._detection.to_bitboard()
            show_conf = True
        else:
            base_bits = 0
            show_conf = False

        # 1. 畫 8×8 基礎格子
        for r in range(8):
            for c in range(8):
                x0, y0, x1, y1 = self._cell_rect(r, c)
                occupied = bool((base_bits >> (r * 8 + c)) & 1)
                fill = CELL_FILLED if occupied else CELL_EMPTY
                outline = CELL_FILLED_BORDER if occupied else GRID_LINE
                self.create_rectangle(
                    x0 + 2, y0 + 2, x1 - 2, y1 - 2,
                    fill=fill, outline=outline, width=1.5,
                )
                # 低信心度辨識提示框
                if show_conf and self._detection is not None:
                    if self._detection.confidences[r][c] < 0.72:
                        self.create_rectangle(
                            x0 + 4, y0 + 4, x1 - 4, y1 - 4,
                            outline=LOW_CONF_BORDER, width=2, dash=(3, 2),
                        )

        if self._plan is None:
            return

        # 2. 依檢視模式繪製指引方塊
        if self._view_mode == 0:
            self._draw_overview(base_bits)
        elif 1 <= self._view_mode <= len(self._plan.steps):
            self._draw_single_step(self._view_mode - 1)

    def _draw_overview(self, initial_bits: int) -> None:
        assert self._plan is not None
        claimed: dict[tuple[int, int], list[int]] = {}
        for idx, step in enumerate(self._plan.steps):
            for cell in step.placed_cells:
                claimed.setdefault(cell, []).append(idx)

        for idx, step in enumerate(self._plan.steps):
            fill, border, txt_color = STEP_PALETTE[idx % len(STEP_PALETTE)]
            for r, c in step.placed_cells:
                x0, y0, x1, y1 = self._cell_rect(r, c)
                was_occupied = bool((initial_bits >> (r * 8 + c)) & 1)
                is_overlap = len(claimed[(r, c)]) > 1

                if was_occupied or is_overlap:
                    # 需等待前一步消除後才放入的格子：虛線框 + 標記所有步驟號
                    self.create_rectangle(
                        x0 + 4, y0 + 4, x1 - 4, y1 - 4,
                        fill=fill, outline=border, width=2.5, dash=(4, 3), stipple="gray50",
                    )
                    label = "/".join(str(i + 1) for i in claimed[(r, c)])
                    self.create_text(
                        (x0 + x1) // 2, (y0 + y1) // 2,
                        text=label, fill="#ffffff",
                        font=("Segoe UI", 12, "bold"),
                    )
                else:
                    self.create_rectangle(
                        x0 + 3, y0 + 3, x1 - 3, y1 - 3,
                        fill=fill, outline=border, width=2.5,
                    )
                    self.create_text(
                        (x0 + x1) // 2, (y0 + y1) // 2,
                        text=str(idx + 1), fill=txt_color,
                        font=("Segoe UI", 15, "bold"),
                    )

    def _draw_single_step(self, step_idx: int) -> None:
        assert self._plan is not None
        step = self._plan.steps[step_idx]
        fill, border, txt_color = STEP_PALETTE[step_idx % len(STEP_PALETTE)]

        # 先畫即將消除的行與列發光框
        for r in step.cleared_rows:
            x0, y0, _, y1 = self._cell_rect(r, 0)
            _, _, x1, _ = self._cell_rect(r, 7)
            self.create_rectangle(
                x0 + 1, y0 + 1, x1 - 1, y1 - 1,
                outline=CLEAR_HIGHLIGHT, width=3, fill="#facc15", stipple="gray12",
            )
        for c in step.cleared_cols:
            x0, y0, x1, _ = self._cell_rect(0, c)
            _, _, _, y1 = self._cell_rect(7, c)
            self.create_rectangle(
                x0 + 1, y0 + 1, x1 - 1, y1 - 1,
                outline=CLEAR_HIGHLIGHT, width=3, fill="#facc15", stipple="gray12",
            )

        # 畫本步目標方塊
        for r, c in step.placed_cells:
            x0, y0, x1, y1 = self._cell_rect(r, c)
            self.create_rectangle(
                x0 + 3, y0 + 3, x1 - 3, y1 - 3,
                fill=fill, outline=border, width=3,
            )
            self.create_text(
                (x0 + x1) // 2, (y0 + y1) // 2,
                text=str(step_idx + 1), fill=txt_color,
                font=("Segoe UI", 15, "bold"),
            )
