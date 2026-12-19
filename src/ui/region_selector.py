"""全螢幕半透明滑鼠拖曳框選器（支援多螢幕與取消操作）。"""

from __future__ import annotations

import tkinter as tk
from typing import Callable

import mss

from src.models import Region


def select_screen_region(
    parent: tk.Misc,
    prompt_text: str,
    on_selected: Callable[[Region | None], None],
) -> None:
    """
    開啟覆蓋整個虛擬桌面的半透明框選層。
    使用者拖曳出矩形後自動關閉並透過 on_selected 回傳 Region（按 Esc 取消回傳 None）。
    """
    with mss.mss() as sct:
        # monitors[0] 代表涵蓋所有螢幕的虛擬桌面總範圍
        vdesk = sct.monitors[0]
        v_left = int(vdesk["left"])
        v_top = int(vdesk["top"])
        v_width = int(vdesk["width"])
        v_height = int(vdesk["height"])

    overlay = tk.Toplevel(parent)
    overlay.overrideredirect(True)
    overlay.attributes("-topmost", True)
    overlay.attributes("-alpha", 0.30)
    overlay.geometry(f"{v_width}x{v_height}+{v_left}+{v_top}")
    overlay.configure(bg="#0b1020", cursor="crosshair")
    overlay.focus_force()

    canvas = tk.Canvas(overlay, bg="#0b1020", highlightthickness=0)
    canvas.pack(fill=tk.BOTH, expand=True)

    # 頂部提示條
    canvas.create_rectangle(0, 0, v_width, 54, fill="#0f172a", outline="")
    canvas.create_text(
        v_width // 2,
        27,
        text=f"{prompt_text}（按住左鍵拖曳框選，按 Esc 取消）",
        fill="#38bdf8",
        font=("Microsoft JhengHei UI", 14, "bold"),
    )

    state: dict[str, int | None] = {"sx": None, "sy": None, "rect_id": None, "label_id": None}

    def _finish(region: Region | None) -> None:
        overlay.destroy()
        on_selected(region)

    def _on_press(event: tk.Event) -> None:
        state["sx"] = event.x
        state["sy"] = event.y
        if state["rect_id"] is not None:
            canvas.delete(state["rect_id"])
        if state["label_id"] is not None:
            canvas.delete(state["label_id"])
        state["rect_id"] = canvas.create_rectangle(
            event.x, event.y, event.x, event.y,
            outline="#22d3ee", width=3, fill="#0284c7", stipple="gray25",
        )
        state["label_id"] = canvas.create_text(
            event.x + 8, event.y - 12,
            text="", fill="#f8fafc", anchor="sw",
            font=("Consolas", 11, "bold"),
        )

    def _on_drag(event: tk.Event) -> None:
        if state["sx"] is None or state["sy"] is None or state["rect_id"] is None:
            return
        x0, y0 = state["sx"], state["sy"]
        x1, y1 = event.x, event.y
        canvas.coords(state["rect_id"], x0, y0, x1, y1)
        w, h = abs(x1 - x0), abs(y1 - y0)
        if state["label_id"] is not None:
            canvas.coords(state["label_id"], min(x0, x1) + 6, max(62, min(y0, y1) - 8))
            canvas.itemconfigure(state["label_id"], text=f"{w} × {h}")

    def _on_release(event: tk.Event) -> None:
        if state["sx"] is None or state["sy"] is None:
            _finish(None)
            return
        x0, y0 = min(state["sx"], event.x), min(state["sy"], event.y)
        x1, y1 = max(state["sx"], event.x), max(state["sy"], event.y)
        w, h = x1 - x0, y1 - y0
        if w < 24 or h < 24:
            _finish(None)
            return
        _finish(Region(left=v_left + x0, top=v_top + y0, width=w, height=h))

    overlay.bind("<Escape>", lambda _e: _finish(None))
    canvas.bind("<ButtonPress-1>", _on_press)
    canvas.bind("<B1-Motion>", _on_drag)
    canvas.bind("<ButtonRelease-1>", _on_release)
