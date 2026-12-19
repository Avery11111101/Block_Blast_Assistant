# -*- coding: utf-8 -*-
"""共用：設定載入、螢幕擷取。"""

import os

SCRIPT_DIR = os.path.dirname(os.path.abspath(__file__))

try:
    import mss
except ImportError:
    mss = None


def load_config():
    config = {}
    path = os.path.join(SCRIPT_DIR, "config.py")
    with open(path, "r", encoding="utf-8") as f:
        exec(f.read(), config)
    return config


def get_capture_scale(sample_width=100, sample_height=100):
    """
    偵測擷圖與邏輯座標的尺度比（例如 Retina 2x）。
    回傳 (scale_w, scale_h)：螢幕座標 / scale = 與擷圖一致的座標。
    """
    if mss is None:
        return (1.0, 1.0)
    try:
        with mss.mss() as sct:
            mon = {"left": 0, "top": 0, "width": sample_width, "height": sample_height}
            img = sct.grab(mon)
            return (img.size[0] / sample_width, img.size[1] / sample_height)
    except Exception:
        return (1.0, 1.0)


def capture_region(region):
    """
    擷取螢幕區域 (left, top, width, height)，回傳 PIL Image RGB。
    影像會正規化為與 region 相同尺寸（處理 Retina 2x 螢幕）。
    """
    from PIL import Image
    import pyautogui
    region = (int(region[0]), int(region[1]), int(region[2]), int(region[3]))
    target_w, target_h = region[2], region[3]
    if mss:
        with mss.mss() as sct:
            mon = {"left": region[0], "top": region[1], "width": target_w, "height": target_h}
            img = sct.grab(mon)
            img = Image.frombytes("RGB", img.size, img.bgra, "raw", "BGRX")
            if img.width != target_w or img.height != target_h:
                img = img.resize((target_w, target_h), Image.LANCZOS)
            return img
    img = pyautogui.screenshot(region=region)
    if getattr(img, "mode", "") == "RGBA":
        img = img.convert("RGB")
    if img.width != target_w or img.height != target_h:
        img = img.resize((target_w, target_h), Image.LANCZOS)
    return img


def save_vision_check(img, region, mouse_xy=None, filepath=None):
    """
    Save the captured image so you can verify what the program sees.
    If mouse_xy (screen x, y) is inside region, draw a cursor on the image.
    """
    from PIL import Image, ImageDraw
    img = img.copy()
    if img.mode != "RGB":
        img = img.convert("RGB")
    draw = ImageDraw.Draw(img)
    left, top, w, h = region
    if mouse_xy is not None:
        mx, my = mouse_xy
        rx, ry = mx - left, my - top
        if 0 <= rx < w and 0 <= ry < h:
            r = 8
            draw.ellipse((rx - r, ry - r, rx + r, ry + r), outline=(255, 0, 0), width=3)
            draw.line((rx - 15, ry, rx + 15, ry), fill=(255, 0, 0), width=2)
            draw.line((rx, ry - 15, rx, ry + 15), fill=(255, 0, 0), width=2)
    if filepath is None:
        filepath = os.path.join(SCRIPT_DIR, "vision_check.png")
    img.save(filepath)
    return filepath


def write_colors_to_config(board_color, gridline_color, bg_color=None):
    """將取樣的棋盤顏色寫入 config.py。"""
    import re
    path = os.path.join(SCRIPT_DIR, "config.py")
    with open(path, "r", encoding="utf-8") as f:
        content = f.read()
    entries = [
        ("COLOR_BOARD", board_color, "棋盤空格（自動取樣）"),
        ("COLOR_GRIDLINE", gridline_color, "格線（自動估算）"),
    ]
    if bg_color is not None:
        entries.append(("COLOR_BACKGROUND", bg_color, "遊戲背景（自動取樣）"))
    for name, val, comment in entries:
        if val is None:
            continue
        pat = rf"{name}\s*=\s*[^\n]+"
        content = re.sub(pat, f"{name} = {repr(val)}  # {comment}", content, count=1)
    with open(path, "w", encoding="utf-8") as f:
        f.write(content)


def write_regions_to_config(region, grid_region, block_region):
    """將校準結果寫入 config.py。"""
    import re
    path = os.path.join(SCRIPT_DIR, "config.py")
    with open(path, "r", encoding="utf-8") as f:
        content = f.read()
    for name, val in [
        ("GAME_REGION", region),
        ("GRID_REGION", grid_region),
        ("BLOCK_REGION", block_region),
    ]:
        if val is None:
            continue
        pat = rf"{name}\s*=\s*[^\n]+"
        content = re.sub(pat, f"{name} = {repr(val)}", content, count=1)
    with open(path, "w", encoding="utf-8") as f:
        f.write(content)


def write_release_offset_to_config(offset_x, offset_y):
    """將釋放點偏移寫入 config.py，供「依落點微調」使用。"""
    import re
    path = os.path.join(SCRIPT_DIR, "config.py")
    with open(path, "r", encoding="utf-8") as f:
        content = f.read()
    for name, val in [("RELEASE_OFFSET_X", offset_x), ("RELEASE_OFFSET_Y", offset_y)]:
        pat = rf"{name}\s*=\s*[^\n]+"
        content = re.sub(pat, f"{name} = {val}", content, count=1)
    with open(path, "w", encoding="utf-8") as f:
        f.write(content)


def reset_regions_in_config():
    """將遊戲區域、網格、方塊區寫回 None，強制下次啟動重新校準。"""
    import re
    path = os.path.join(SCRIPT_DIR, "config.py")
    with open(path, "r", encoding="utf-8") as f:
        content = f.read()
    for name in ("GAME_REGION", "GRID_REGION", "BLOCK_REGION"):
        pat = rf"{name}\s*=\s*[^\n]+"
        content = re.sub(pat, f"{name} = None", content, count=1)
    with open(path, "w", encoding="utf-8") as f:
        f.write(content)
