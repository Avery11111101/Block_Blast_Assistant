# -*- coding: utf-8 -*-
"""
拖曳框選校準：顯示全螢幕擷圖，用滑鼠拖曳框選棋盤與方塊區。
執行方式：python main.py --calibrate-drag
"""

import tkinter as tk
from tkinter import font as tkfont
from PIL import Image, ImageTk


def run_drag_calibrate(capture_region_fn):
    """
    開啟拖曳校準視窗。
    - capture_region_fn(region) 回傳 PIL Image，region = (left, top, width, height)
    回傳 (game_region, rel_grid, rel_block) 或 (None, None, None)。
    """
    import time
    import pyautogui
    print("請在 3 秒內將遊戲畫面準備好（即將截圖）…")
    for s in range(3, 0, -1):
        print(s, end=" … ", flush=True)
        time.sleep(1)
    print("截圖！")
    screen_w, screen_h = pyautogui.size()
    full_region = (0, 0, screen_w, screen_h)
    img = capture_region_fn(full_region)
    if img is None:
        return None, None, None
    img_w, img_h = img.size

    # 縮放以適應視窗（最大 1280x800）
    max_w, max_h = 1280, 800
    scale = min(max_w / img_w, max_h / img_h, 1.0)
    display_w = int(img_w * scale)
    display_h = int(img_h * scale)
    if scale < 1.0:
        img = img.resize((display_w, display_h), Image.LANCZOS)

    root = tk.Tk()
    root.title("拖曳框選校準")
    root.attributes("-topmost", True)

    # 畫布
    canvas = tk.Canvas(root, width=display_w, height=display_h, cursor="cross",
                       highlightthickness=0)
    canvas.pack()

    try:
        photo = ImageTk.PhotoImage(img)
    except Exception:
        root.destroy()
        return None, None, None

    canvas.create_image(0, 0, anchor=tk.NW, image=photo)
    canvas.image = photo

    # 步驟說明（棋盤為均勻分布的格子）
    step1_text = "第一步：拖曳框選「8×8 棋盤」整塊網格（均勻格子的那一塊）"
    step2_text = "第二步：拖曳框選「下方三個待放方塊」的區域"
    label = tk.Label(root, text=step1_text, font=tkfont.Font(size=12), wraplength=400, justify=tk.LEFT)
    label.pack(pady=6)
    hint = tk.Label(root, text="（拉好後可按【確認】儲存，或【重來】重新框選；確認後視窗會關閉以免影響偵測）", font=tkfont.Font(size=9), fg="gray")
    hint.pack(pady=2)

    rects_screen = []  # 每個元素 (x, y, w, h) 螢幕座標
    rect_ids = []      # 畫布上已畫好的矩形 id，重來時刪除
    start_xy = None
    current_rect_id = None
    rect_colors = ["#00cc00", "#0066cc"]  # 棋盤綠、方塊藍

    def to_screen(cx, cy):
        return (cx / scale, cy / scale)

    def on_press(e):
        nonlocal start_xy, current_rect_id
        if len(rects_screen) >= 2:
            return  # 已框完兩個，等使用者按確認或重來
        start_xy = (e.x, e.y)
        if current_rect_id is not None:
            canvas.delete(current_rect_id)
        current_rect_id = canvas.create_rectangle(e.x, e.y, e.x, e.y, outline=rect_colors[len(rects_screen)], width=3)

    def on_drag(e):
        if start_xy is None or current_rect_id is None:
            return
        x1, y1 = start_xy
        canvas.coords(current_rect_id, x1, y1, e.x, e.y)

    def on_release(e):
        nonlocal start_xy, current_rect_id
        if start_xy is None:
            return
        x1, y1 = start_xy
        x2, y2 = e.x, e.y
        sx1, sy1 = to_screen(min(x1, x2), min(y1, y2))
        sx2, sy2 = to_screen(max(x1, x2), max(y1, y2))
        w = max(1, sx2 - sx1)
        h = max(1, sy2 - sy1)
        rects_screen.append((int(sx1), int(sy1), int(w), int(h)))
        rect_ids.append(current_rect_id)
        current_rect_id = None
        start_xy = None

        if len(rects_screen) == 1:
            label.config(text=step2_text)
        elif len(rects_screen) == 2:
            label.config(text="兩個區域已框選。請檢查範圍，滿意請按【確認】儲存；要重選請按【重來】。")
            btn_frame.pack(pady=8)

    result_holder = [None]

    def finish():
        if len(rects_screen) != 2:
            root.destroy()
            return
        grid_rect = rects_screen[0]
        block_rect = rects_screen[1]
        gx, gy, gw, gh = grid_rect
        bx, by, bw, bh = block_rect
        pad = max(10, int(min(gw, gh) * 0.08))
        min_x = max(0, min(gx, bx) - pad)
        min_y = max(0, min(gy, by) - pad)
        max_x = min(screen_w, max(gx + gw, bx + bw) + pad)
        max_y = min(screen_h, max(gy + gh, by + bh) + pad)
        game_region = (int(min_x), int(min_y), int(max_x - min_x), int(max_y - min_y))
        rel_grid = (int(gx - min_x), int(gy - min_y), int(gw), int(gh))
        rel_block = (int(bx - min_x), int(by - min_y), int(bw), int(bh))
        result_holder[0] = (game_region, rel_grid, rel_block)
        root.destroy()

    def redo():
        nonlocal rects_screen, rect_ids
        for rid in rect_ids:
            canvas.delete(rid)
        rect_ids.clear()
        rects_screen.clear()
        btn_frame.pack_forget()
        label.config(text=step1_text)

    btn_frame = tk.Frame(root)
    tk.Button(btn_frame, text="確認", command=finish, width=10).pack(side=tk.LEFT, padx=4)
    tk.Button(btn_frame, text="重來", command=redo, width=10).pack(side=tk.LEFT, padx=4)

    canvas.bind("<ButtonPress-1>", on_press)
    canvas.bind("<B1-Motion>", on_drag)
    canvas.bind("<ButtonRelease-1>", on_release)

    root.mainloop()
    return result_holder[0] if result_holder[0] is not None else (None, None, None)
