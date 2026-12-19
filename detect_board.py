# -*- coding: utf-8 -*-
"""
步驟一：偵測 8x8 棋盤
- 取得網格範圍 grid_region、方塊區範圍 block_region（依 config 或顏色/線條偵測）
- 讀取目前棋盤狀態 grid_state (8x8, 0=空 1=有)
- 回傳各格子中心座標（相對視窗）供後續操作使用
"""

import numpy as np
from PIL import Image

try:
    import cv2
    HAS_CV2 = True
except ImportError:
    HAS_CV2 = False


def _to_rgb(arr):
    if arr.ndim == 3 and arr.shape[2] == 4:
        return arr[:, :, :3]
    return arr


def _color_dist(pixel, ref):
    """歐氏距離（int 運算避免溢位）。"""
    return float(np.sqrt(np.sum((pixel.astype(np.float64) - np.array(ref, dtype=np.float64)) ** 2)))


# ---------------------------------------------------------------------------
# 顏色偵測（優先使用）
# ---------------------------------------------------------------------------

def detect_grid_by_color(img, config):
    """
    用棋盤色 & 格線色找出 8×8 網格區域。
    採用「離棋盤/格線色比離背景色更近」的比較式邏輯，
    對漸層、不均勻的棋盤顏色更具容忍度。
    回傳 (grid_region, cell_w, cell_h) 或 (None, None, None)。
    """
    board_rgb = np.array(config.get("COLOR_BOARD", (37, 43, 85)), dtype=np.float64)
    line_rgb = np.array(config.get("COLOR_GRIDLINE", (31, 37, 72)), dtype=np.float64)
    tol = config.get("COLOR_TOLERANCE", 45)

    if isinstance(img, Image.Image):
        arr = np.array(img)
    else:
        arr = np.asarray(img)
    arr = _to_rgb(arr).astype(np.float64)

    dist_board = np.sqrt(np.sum((arr - board_rgb) ** 2, axis=2))
    dist_line = np.sqrt(np.sum((arr - line_rgb) ** 2, axis=2))
    dist_min_board = np.minimum(dist_board, dist_line)

    bg_rgb_val = config.get("COLOR_BACKGROUND")
    if bg_rgb_val is not None:
        bg_rgb = np.array(bg_rgb_val, dtype=np.float64)
        dist_bg = np.sqrt(np.sum((arr - bg_rgb) ** 2, axis=2))
        color_gap = float(np.sqrt(np.sum((board_rgb - bg_rgb) ** 2)))
        max_dist = max(tol, color_gap * 0.65)
        # 比較式：離棋盤/格線色比離背景色更近，且不超過 max_dist
        mask = (dist_min_board < dist_bg) & (dist_min_board < max_dist)
    else:
        mask = (dist_board <= tol) | (dist_line <= tol)

    ys, xs = np.where(mask)
    if len(ys) < 100:
        return None, None, None

    x0, x1 = int(xs.min()), int(xs.max())
    y0, y1 = int(ys.min()), int(ys.max())
    gw, gh = x1 - x0, y1 - y0
    if gw < 20 or gh < 20:
        return None, None, None
    aspect = max(gw, gh) / max(1, min(gw, gh))
    if aspect > 1.4:
        return None, None, None
    return (x0, y0, gw, gh), gw / 8, gh / 8


# ---------------------------------------------------------------------------
# 線條偵測（備用）
# ---------------------------------------------------------------------------

def _merge_lines(positions, gap=8):
    pos = sorted(set(int(round(p)) for p in positions))
    if not pos:
        return []
    out = [pos[0]]
    for p in pos[1:]:
        if p - out[-1] <= gap:
            out[-1] = (out[-1] + p) // 2
        else:
            out.append(p)
    return out


def _pick_9_even(positions):
    if len(positions) <= 9:
        return sorted(positions)[:9]
    pos = sorted(positions)
    best_s, best_var = 0, float("inf")
    for s in range(len(pos) - 8):
        sub = pos[s : s + 9]
        d = [sub[i + 1] - sub[i] for i in range(8)]
        m = sum(d) / 8
        v = sum((x - m) ** 2 for x in d) / 8
        if v < best_var:
            best_var, best_s = v, s
    return pos[best_s : best_s + 9]


def detect_grid_by_lines(img):
    """
    用 OpenCV 偵測 8x8 格線，回傳 (grid_region, cell_w, cell_h) 或 (None, None, None)。
    grid_region = (x, y, w, h) 相對影像。
    """
    if not HAS_CV2:
        return None, None, None
    if isinstance(img, Image.Image):
        arr = np.array(img)
    else:
        arr = np.asarray(img)
    arr = _to_rgb(arr)
    h, w = arr.shape[0], arr.shape[1]
    gray = cv2.cvtColor(arr, cv2.COLOR_RGB2GRAY)
    gray = cv2.convertScaleAbs(cv2.normalize(gray, None, 0, 255, cv2.NORM_MINMAX))
    edges = cv2.Canny(gray, 40, 120)
    lines = cv2.HoughLinesP(
        edges, 1, np.pi / 180, threshold=40,
        minLineLength=min(w, h) // 10,
        maxLineGap=8,
    )
    if lines is None or len(lines) == 0:
        return None, None, None
    hy, vx = [], []
    for line in lines.reshape(-1, 4):
        x1, y1, x2, y2 = line
        if abs(x2 - x1) > abs(y2 - y1):
            hy.append((y1 + y2) / 2)
        else:
            vx.append((x1 + x2) / 2)
    hy = _merge_lines(hy, 10)
    vx = _merge_lines(vx, 10)
    if len(hy) < 9 or len(vx) < 9:
        return None, None, None
    hy = _pick_9_even(hy)
    vx = _pick_9_even(vx)
    x0, x1 = int(min(vx)), int(max(vx))
    y0, y1 = int(min(hy)), int(max(hy))
    gw, gh = x1 - x0, y1 - y0
    if gw < 20 or gh < 20:
        return None, None, None
    # 8x8 棋盤應為近正方形
    aspect = max(gw, gh) / max(1, min(gw, gh))
    if aspect > 1.4:
        return None, None, None
    return (x0, y0, gw, gh), gw / 8, gh / 8


def get_block_region_from_grid(img_shape, grid_region):
    """網格下方到影像底 = 方塊區。(x, y, w, h)。"""
    h, w = img_shape[0], img_shape[1]
    gx, gy, gw, gh = grid_region
    by = gy + gh
    bh = h - by
    return (0, by, w, bh) if bh >= 10 else None


def get_grid_state(img, grid_region, config):
    """
    從擷圖讀取 8x8 狀態：0=空，1=有方塊。
    比較式邏輯：格子平均色離棋盤/格線色夠近就是空格，否則有方塊。
    有背景色時使用自適應閾值，對漸層更寬容。
    """
    x, y, gw, gh = grid_region
    if isinstance(img, Image.Image):
        crop = img.crop((x, y, x + gw, y + gh))
        arr = np.array(crop)
    else:
        arr = img[y : y + gh, x : x + gw]
    arr = _to_rgb(arr)
    h, w = arr.shape[0], arr.shape[1]
    ch, cw = h // 8, w // 8

    board_rgb = config.get("COLOR_BOARD")
    line_rgb = config.get("COLOR_GRIDLINE")
    bg_rgb = config.get("COLOR_BACKGROUND")
    tol = config.get("COLOR_TOLERANCE", 45)
    use_color = board_rgb is not None

    # 自適應閾值：根據棋盤色與背景色的距離計算
    max_empty_dist = tol
    if use_color and bg_rgb is not None:
        color_gap = float(np.sqrt(np.sum(
            (np.array(board_rgb, dtype=np.float64) - np.array(bg_rgb, dtype=np.float64)) ** 2
        )))
        max_empty_dist = max(tol, color_gap * 0.55)

    grid = np.zeros((8, 8), dtype=np.uint8)
    margin_r = max(1, int(ch * 0.2))
    margin_c = max(1, int(cw * 0.2))

    for r in range(8):
        for c in range(8):
            cy1 = r * ch + margin_r
            cy2 = (r + 1) * ch - margin_r
            cx1 = c * cw + margin_c
            cx2 = (c + 1) * cw - margin_c
            if cy2 <= cy1 or cx2 <= cx1:
                cy1, cy2 = r * ch, (r + 1) * ch
                cx1, cx2 = c * cw, (c + 1) * cw
            cell = arr[cy1:cy2, cx1:cx2]
            avg = cell.reshape(-1, 3).mean(axis=0)

            if use_color:
                dist_b = float(np.sqrt(np.sum((avg - np.array(board_rgb, dtype=np.float64)) ** 2)))
                dist_l = float(np.sqrt(np.sum((avg - np.array(line_rgb, dtype=np.float64)) ** 2))) if line_rgb else dist_b + 1
                min_dist = min(dist_b, dist_l)
                is_empty = min_dist < max_empty_dist
                grid[r, c] = 0 if is_empty else 1
            else:
                empty = config.get("EMPTY_CELL_BRIGHTNESS", (80, 150))
                bright = float(avg.mean())
                grid[r, c] = 0 if empty[0] <= bright <= empty[1] else 1
    return grid


def get_cell_centers(grid_region):
    """格子 (r,c) -> 相對視窗的中心 (x, y)。"""
    x, y, gw, gh = grid_region
    cw, ch = gw / 8, gh / 8
    return {
        (r, c): (x + c * cw + cw / 2, y + r * ch + ch / 2)
        for r in range(8) for c in range(8)
    }


def run_detect_board(img, config):
    """
    執行棋盤偵測。
    - img: PIL Image 或 ndarray（視窗擷圖）
    - config: load_config() 的結果
    回傳:
      grid_region: (x, y, w, h) 相對視窗
      block_region: (x, y, w, h) 相對視窗，可能 None
      grid_state: (8,8) 0/1
      cell_centers: dict (r,c)->(x,y) 相對視窗
    """
    grid_region = config.get("GRID_REGION")
    block_region = config.get("BLOCK_REGION")

    if grid_region is None or block_region is None:
        # 優先顏色偵測
        grid_region, cell_w, cell_h = detect_grid_by_color(img, config)
        # 備用線條偵測
        if grid_region is None:
            grid_region, cell_w, cell_h = detect_grid_by_lines(img)
        if grid_region is None:
            raise RuntimeError("無法偵測 8x8 棋盤（請確認畫面顏色或格線清晰，或在 config 設定 GRID_REGION）")
        if isinstance(img, Image.Image):
            shp = (img.height, img.width)
        else:
            shp = img.shape[:2]
        block_region = get_block_region_from_grid(shp, grid_region)

    if block_region is None:
        if isinstance(img, Image.Image):
            shp = (img.height, img.width)
        else:
            shp = img.shape[:2]
        block_region = get_block_region_from_grid(shp, grid_region)

    grid_state = get_grid_state(img, grid_region, config)
    cell_centers = get_cell_centers(grid_region)
    return grid_region, block_region, grid_state, cell_centers
