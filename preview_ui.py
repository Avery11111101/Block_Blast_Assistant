# -*- coding: utf-8 -*-
"""
即時預覽視窗：顯示棋盤位置、三個方塊位置、以及接下來要如何放進去。
"""

import tkinter as tk
from placement import get_drop_target_xy
from tkinter import font as tkfont
from PIL import Image, ImageTk
import numpy as np

_preview_state = {}

MAX_PREVIEW = 480


def _to_preview_coords(x, y, img_w, img_h, scale):
    """將相對 game_region 的 (x,y) 換算為預覽圖上的座標。"""
    return (x * scale, y * scale)


def create_preview_window():
    """
    建立預覽視窗（僅建立一次）。主迴圈每輪呼叫 update_preview 更新內容。
    """
    if _preview_state.get("root") is not None:
        return
    root = tk.Tk()
    root.title("即時預覽：棋盤與放入計畫")
    root.attributes("-topmost", True)
    root.resizable(True, True)
    f = tkfont.Font(size=11)
    label = tk.Label(root, text="等待擷圖…", font=f, wraplength=500, justify=tk.LEFT)
    label.pack(pady=4)
    canvas = tk.Canvas(root, width=MAX_PREVIEW, height=MAX_PREVIEW, highlightthickness=0)
    canvas.pack(pady=4)
    _preview_state["root"] = root
    _preview_state["canvas"] = canvas
    _preview_state["label"] = label
    _preview_state["photo"] = None


def update_preview(region, img, grid_region, block_region, blocks, plan, cell_centers=None):
    """
    更新預覽視窗內容。
    - region: (left, top, width, height) 遊戲區
    - img: PIL Image 或 ndarray，遊戲區擷圖
    - grid_region: (x, y, w, h) 相對遊戲區
    - block_region: (x, y, w, h) 相對遊戲區
    - blocks: list of (cx, cy, shape_idx, shape)
    - plan: [(block_index, row, col), ...]
    - cell_centers: dict (r,c)->(x,y) 相對遊戲區，可選，用於畫第一步目標
    """
    root = _preview_state.get("root")
    canvas = _preview_state.get("canvas")
    label = _preview_state.get("label")
    if root is None or canvas is None or label is None:
        return
    if img is None:
        return
    if isinstance(img, np.ndarray):
        if img.ndim == 3 and img.shape[2] == 4:
            img = Image.fromarray(img[:, :, :3].astype("uint8"), "RGB")
        else:
            img = Image.fromarray(img.astype("uint8"), "RGB" if img.ndim == 2 else "RGB")
    img_w, img_h = img.size
    scale = min(MAX_PREVIEW / img_w, MAX_PREVIEW / img_h, 1.0)
    disp_w = int(img_w * scale)
    disp_h = int(img_h * scale)
    if scale < 1.0:
        img = img.resize((disp_w, disp_h), Image.LANCZOS)
    try:
        photo = ImageTk.PhotoImage(img)
    except Exception:
        return
    _preview_state["photo"] = photo
    canvas.delete("all")
    canvas.config(width=disp_w, height=disp_h)
    canvas.create_image(0, 0, anchor=tk.NW, image=photo)
    canvas.image = photo

    def px(x, y):
        return (x * scale, y * scale)

    # 棋盤區：綠色框
    if grid_region is not None:
        gx, gy, gw, gh = grid_region
        canvas.create_rectangle(px(gx, gy)[0], px(gx, gy)[1], px(gx + gw, gy + gh)[0], px(gx + gw, gy + gh)[1], outline="#00aa00", width=2, tags="grid")
    # 方塊區：藍色框
    if block_region is not None:
        bx, by, bw, bh = block_region
        canvas.create_rectangle(px(bx, by)[0], px(bx, by)[1], px(bx + bw, by + bh)[0], px(bx + bw, by + bh)[1], outline="#0066cc", width=2, tags="block")
    # 三個方塊中心：小圓 + 數字
    for i, (cx, cy, _, _) in enumerate(blocks):
        x, y = px(cx, cy)[0], px(cx, cy)[1]
        r = 8
        canvas.create_oval(x - r, y - r, x + r, y + r, outline="#ff6600", width=2, fill="")
        canvas.create_text(x, y, text=str(i), fill="#ff6600", font=tkfont.Font(size=12, weight="bold"))
    # 第一步：起點到終點箭頭或線
    if plan and cell_centers is not None and len(plan) >= 1:
        bi, row, col = plan[0]
        shape = blocks[bi][3]
        to_xy = get_drop_target_xy(cell_centers, row, col, shape)
        cx, cy = blocks[bi][0], blocks[bi][1]
        x0, y0 = px(cx, cy)[0], px(cx, cy)[1]
        x1, y1 = px(to_xy[0], to_xy[1])[0], px(to_xy[0], to_xy[1])[1]
        canvas.create_line(x0, y0, x1, y1, fill="#ff0000", width=2, arrow=tk.LAST)

    # 計畫文字
    if plan:
        lines = ["接下來要如何放進去："]
        for step, (bi, row, col) in enumerate(plan, 1):
            bullet = ["①", "②", "③"][step - 1] if step <= 3 else str(step)
            lines.append(f"  {bullet} 方塊{bi} → 格子 (row={row}, col={col})")
        label.config(text="\n".join(lines))
    else:
        label.config(text="尚無放置計畫（無可放位置或未偵測到方塊）")

    try:
        root.update_idletasks()
        root.update()
    except tk.TclError:
        pass


def close_preview():
    """關閉預覽視窗。"""
    root = _preview_state.get("root")
    if root is not None:
        try:
            root.destroy()
        except tk.TclError:
            pass
        _preview_state["root"] = None
        _preview_state["canvas"] = None
        _preview_state["label"] = None
        _preview_state["photo"] = None
