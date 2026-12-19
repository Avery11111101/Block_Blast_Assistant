"""下方三槽位方塊預覽面板與快速手動修正彈窗。"""

from __future__ import annotations

import tkinter as tk
from typing import Callable

from src.models import BlockShape, SolutionPlan
from src.shapes import QUICK_PICK_SHAPES, find_shape_by_cells
from src.ui.board_canvas import STEP_PALETTE

BG_PANEL = "#1e293b"
BG_CARD = "#0f172a"
TEXT_PRIMARY = "#f8fafc"
TEXT_MUTED = "#94a3b8"


class ShapeEditorDialog(tk.Toplevel):
    """點擊槽位後彈出的 5×5 方塊快速編輯器。"""

    def __init__(
        self,
        parent: tk.Misc,
        slot_index: int,
        current_shape: BlockShape | None,
        on_confirm: Callable[[BlockShape | None], None],
    ) -> None:
        super().__init__(parent)
        self.title(f"修正槽位 {slot_index + 1} 方塊")
        self.configure(bg=BG_PANEL)
        self.resizable(False, False)
        self.attributes("-topmost", True)
        self.grab_set()

        self._slot_index = slot_index
        self._on_confirm = on_confirm
        self._cells: set[tuple[int, int]] = set(current_shape.cells) if current_shape else set()

        tk.Label(
            self,
            text="點擊下方 5×5 格繪製形狀，或點右側常用形狀一鍵套用",
            bg=BG_PANEL, fg=TEXT_PRIMARY,
            font=("Microsoft JhengHei UI", 10, "bold"),
        ).pack(padx=12, pady=(10, 6))

        body = tk.Frame(self, bg=BG_PANEL)
        body.pack(padx=12, pady=4)

        # 左側 5×5 點擊畫布
        self._cell_px = 34
        self._canvas = tk.Canvas(
            body, width=self._cell_px * 5, height=self._cell_px * 5,
            bg=BG_CARD, highlightthickness=1, highlightbackground="#334155", cursor="hand2",
        )
        self._canvas.pack(side=tk.LEFT, padx=(0, 12))
        self._canvas.bind("<Button-1>", self._toggle_cell)

        # 右側常用形狀快捷區
        quick_frame = tk.Frame(body, bg=BG_PANEL)
        quick_frame.pack(side=tk.LEFT, fill=tk.Y)
        tk.Label(
            quick_frame, text="常用形狀", bg=BG_PANEL, fg=TEXT_MUTED,
            font=("Microsoft JhengHei UI", 9),
        ).grid(row=0, column=0, columnspan=3, sticky="w", pady=(0, 4))

        for i, qshape in enumerate(QUICK_PICK_SHAPES):
            r, c = divmod(i, 3)
            btn = tk.Button(
                quick_frame, text=qshape.name, width=6,
                bg="#334155", fg=TEXT_PRIMARY, relief=tk.FLAT,
                font=("Consolas", 8),
                command=lambda s=qshape: self._apply_quick_shape(s),
            )
            btn.grid(row=r + 1, column=c, padx=2, pady=2)

        # 底部操作鈕
        footer = tk.Frame(self, bg=BG_PANEL)
        footer.pack(fill=tk.X, padx=12, pady=(8, 12))

        tk.Button(
            footer, text="標記空槽位", bg="#475569", fg=TEXT_PRIMARY, relief=tk.FLAT,
            padx=10, pady=4, font=("Microsoft JhengHei UI", 9),
            command=self._set_empty,
        ).pack(side=tk.LEFT)

        tk.Button(
            footer, text="清空", bg="#334155", fg=TEXT_PRIMARY, relief=tk.FLAT,
            padx=10, pady=4, font=("Microsoft JhengHei UI", 9),
            command=self._clear_grid,
        ).pack(side=tk.LEFT, padx=6)

        tk.Button(
            footer, text="套用並重算", bg="#0284c7", fg="#ffffff", relief=tk.FLAT,
            padx=14, pady=4, font=("Microsoft JhengHei UI", 9, "bold"),
            command=self._confirm,
        ).pack(side=tk.RIGHT)

        self._redraw()

    def _toggle_cell(self, event: tk.Event) -> None:
        c = event.x // self._cell_px
        r = event.y // self._cell_px
        if 0 <= r < 5 and 0 <= c < 5:
            pos = (int(r), int(c))
            if pos in self._cells:
                self._cells.remove(pos)
            else:
                self._cells.add(pos)
            self._redraw()

    def _apply_quick_shape(self, shape: BlockShape) -> None:
        self._cells = set(shape.cells)
        self._redraw()

    def _clear_grid(self) -> None:
        self._cells.clear()
        self._redraw()

    def _set_empty(self) -> None:
        self._on_confirm(None)
        self.destroy()

    def _confirm(self) -> None:
        if not self._cells:
            self._on_confirm(None)
        else:
            shape = find_shape_by_cells(frozenset(self._cells)).with_slot(
                self._slot_index, confidence=1.0
            )
            self._on_confirm(shape)
        self.destroy()

    def _redraw(self) -> None:
        self._canvas.delete("all")
        px = self._cell_px
        for r in range(5):
            for c in range(5):
                x0, y0 = c * px, r * px
                filled = (r, c) in self._cells
                self._canvas.create_rectangle(
                    x0 + 2, y0 + 2, x0 + px - 2, y0 + px - 2,
                    fill="#38bdf8" if filled else "#1e293b",
                    outline="#7dd3fc" if filled else "#334155",
                    width=1.5,
                )


class TrayPanel(tk.Frame):
    """顯示三個待放槽位的形狀、對應步驟編號徽章，並支援點擊修改。"""

    def __init__(
        self,
        parent: tk.Misc,
        on_shape_edited: Callable[[int, BlockShape | None], None],
    ) -> None:
        super().__init__(parent, bg=BG_PANEL)
        self._on_shape_edited = on_shape_edited
        self._shapes: list[BlockShape | None] = [None, None, None]
        self._slot_canvases: list[tk.Canvas] = []
        self._slot_labels: list[tk.Label] = []

        for idx in range(3):
            card = tk.Frame(self, bg=BG_CARD, padx=6, pady=6)
            card.pack(side=tk.LEFT, expand=True, fill=tk.BOTH, padx=4)

            lbl = tk.Label(
                card, text=f"槽位 {idx + 1}", bg=BG_CARD, fg=TEXT_MUTED,
                font=("Microsoft JhengHei UI", 9, "bold"),
            )
            lbl.pack()

            cv = tk.Canvas(
                card, width=106, height=92, bg=BG_CARD,
                highlightthickness=1, highlightbackground="#334155", cursor="hand2",
            )
            cv.pack(pady=(4, 0))
            cv.bind("<Button-1>", lambda _e, i=idx: self._open_editor(i))

            self._slot_labels.append(lbl)
            self._slot_canvases.append(cv)

    def update_tray(self, shapes: list[BlockShape | None], plan: SolutionPlan | None) -> None:
        self._shapes = list(shapes)
        slot_to_step: dict[int, int] = {}
        if plan is not None:
            for step_idx, step in enumerate(plan.steps):
                slot_to_step[step.slot_index] = step_idx

        for idx in range(3):
            shape = self._shapes[idx] if idx < len(self._shapes) else None
            cv = self._slot_canvases[idx]
            lbl = self._slot_labels[idx]
            cv.delete("all")

            if shape is None or shape.size == 0:
                lbl.configure(text=f"槽位 {idx + 1}（空）", fg=TEXT_MUTED)
                cv.configure(highlightbackground="#334155")
                cv.create_text(
                    53, 46, text="點擊新增", fill="#475569",
                    font=("Microsoft JhengHei UI", 9),
                )
                continue

            step_idx = slot_to_step.get(idx)
            if step_idx is not None:
                fill, border, _ = STEP_PALETTE[step_idx % len(STEP_PALETTE)]
                badge = f"第 {step_idx + 1} 步"
                lbl.configure(text=f"{badge} · {shape.name} ({int(shape.confidence * 100)}%)", fg=border)
                cv.configure(highlightbackground=border)
            else:
                fill, border = "#64748b", "#94a3b8"
                lbl.configure(text=f"槽位 {idx + 1} · {shape.name} ({int(shape.confidence * 100)}%)", fg="#facc15")
                cv.configure(highlightbackground="#facc15")

            # 置中繪製縮略方塊
            max_dim = max(shape.width, shape.height, 1)
            px = min(18, int(74 / max_dim))
            total_w = shape.width * px
            total_h = shape.height * px
            ox = (106 - total_w) // 2
            oy = (92 - total_h) // 2

            for r, c in shape.cells:
                x0 = ox + c * px
                y0 = oy + r * px
                cv.create_rectangle(
                    x0 + 1, y0 + 1, x0 + px - 1, y0 + px - 1,
                    fill=fill, outline=border, width=1.5,
                )

    def _open_editor(self, slot_index: int) -> None:
        current = self._shapes[slot_index] if slot_index < len(self._shapes) else None
        ShapeEditorDialog(
            parent=self,
            slot_index=slot_index,
            current_shape=current,
            on_confirm=lambda new_shape: self._on_shape_edited(slot_index, new_shape),
        )
