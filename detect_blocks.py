# -*- coding: utf-8 -*-
"""
步驟二：偵測下方待放置方塊
- 在 block_region 內找出所有「非背景色」像素 → 即方塊像素
- 依 x 座標分群為最多 3 個方塊
- 從像素分布自動推斷每個方塊的形狀矩陣
"""

import numpy as np
from PIL import Image


def _to_rgb(arr):
    if arr.ndim == 3 and arr.shape[2] == 4:
        return arr[:, :, :3]
    return arr


def _find_block_mask(arr, config):
    """
    在方塊區裡找出所有不屬於背景/棋盤/格線的像素。
    背景色從圖片邊緣自動取樣（最穩健），同時排除已知棋盤色。
    """
    arr_f = arr.astype(np.float64)
    h, w = arr.shape[:2]
    tol = config.get("COLOR_TOLERANCE", 30)

    # 從邊緣取樣：方塊區域的邊緣必定是背景
    margin = max(2, min(h, w) // 20)
    edge = np.concatenate([
        arr[:margin, :].reshape(-1, 3),
        arr[-margin:, :].reshape(-1, 3),
        arr[:, :margin].reshape(-1, 3),
        arr[:, -margin:].reshape(-1, 3),
    ]).astype(np.float64)
    bg_color = edge.mean(axis=0)

    dist_bg = np.sqrt(np.sum((arr_f - bg_color) ** 2, axis=2))
    mask = dist_bg > tol

    for key in ("COLOR_BOARD", "COLOR_GRIDLINE"):
        color = config.get(key)
        if color is not None:
            dist = np.sqrt(np.sum((arr_f - np.array(color, dtype=np.float64)) ** 2, axis=2))
            mask &= dist > tol

    brightness = arr_f.mean(axis=2)
    mask &= (brightness > 25) & (brightness < 245)
    return mask


def _split_groups(mask, min_gap):
    """
    將 mask 依 x 軸投影分群。
    間隔 < min_gap 的連續區域會合併（同一方塊內的格線間隙）。
    回傳 list of (x_start, x_end)。
    """
    x_proj = mask.any(axis=0)
    regions = []
    in_region = False
    start = 0
    for i in range(len(x_proj)):
        if x_proj[i] and not in_region:
            start = i
            in_region = True
        elif not x_proj[i] and in_region:
            regions.append((start, i))
            in_region = False
    if in_region:
        regions.append((start, mask.shape[1]))

    if not regions:
        return []

    merged = [list(regions[0])]
    for i in range(1, len(regions)):
        if regions[i][0] - merged[-1][1] < min_gap:
            merged[-1][1] = regions[i][1]
        else:
            merged.append(list(regions[i]))
    return merged


def _detect_shape(block_mask, cell_size_ref):
    """
    從方塊像素遮罩推斷形狀矩陣。
    嘗試多種縮放比例，選出最佳的格子劃分。
    """
    ys, xs = np.where(block_mask)
    if len(ys) < 4:
        return np.array([[1]], dtype=np.uint8)

    min_x, max_x = int(xs.min()), int(xs.max())
    min_y, max_y = int(ys.min()), int(ys.max())
    bbox_w = max_x - min_x + 1
    bbox_h = max_y - min_y + 1

    best_shape = None
    best_score = -1.0

    for scale in [1.0, 0.9, 0.8, 0.7, 0.6, 0.5, 0.45, 0.4, 0.35]:
        cs = cell_size_ref * scale
        if cs < 3:
            continue
        cols = max(1, round(bbox_w / cs))
        rows = max(1, round(bbox_h / cs))
        if cols > 8 or rows > 8:
            continue

        cell_w = bbox_w / cols
        cell_h = bbox_h / rows

        shape = np.zeros((rows, cols), dtype=np.uint8)
        filled_dens = []
        empty_dens = []

        for r in range(rows):
            for c in range(cols):
                cy1 = min_y + r * cell_h
                cy2 = min_y + (r + 1) * cell_h
                cx1 = min_x + c * cell_w
                cx2 = min_x + (c + 1) * cell_w
                in_cell = ((ys >= cy1) & (ys < cy2) &
                           (xs >= cx1) & (xs < cx2))
                n = int(in_cell.sum())
                area = max(1.0, cell_w * cell_h)
                density = n / area

                if density > 0.15:
                    shape[r, c] = 1
                    filled_dens.append(density)
                else:
                    empty_dens.append(density)

        filled_count = int(shape.sum())
        if filled_count == 0:
            continue

        avg_filled = sum(filled_dens) / len(filled_dens)
        avg_empty = sum(empty_dens) / len(empty_dens) if empty_dens else 0.0
        contrast = avg_filled - avg_empty

        # 總像素 vs. 填充區域面積的吻合度
        filled_area = filled_count * cell_w * cell_h
        match = 1.0 - abs(1.0 - len(ys) / max(1.0, filled_area))
        match = max(0.0, match)

        score = contrast * match * avg_filled
        # 若 bbox 明顯較高或較寬，偏好行列數與之接近的形狀，避免長條被辨成 2x2
        bbox_aspect = bbox_h / max(bbox_w, 1)
        shape_aspect = rows / max(cols, 1)
        aspect_match = 1.0 / (1.0 + abs(bbox_aspect - shape_aspect))
        score *= (0.7 + 0.3 * aspect_match)
        if score > best_score:
            best_score = score
            best_shape = shape

    return best_shape if best_shape is not None else np.array([[1]], dtype=np.uint8)


def run_detect_blocks(img, block_region, config):
    """
    偵測下方待放置方塊。
    回傳: list of (center_x_rel, center_y_rel, shape_index, shape_matrix)
          座標為相對視窗，依 x 由左到右排序，最多 3 個
    """
    if block_region is None:
        return []

    bx, by, bw, bh = block_region
    if isinstance(img, Image.Image):
        crop = img.crop((bx, by, bx + bw, by + bh))
        arr = np.array(crop)
    else:
        arr = img[by:by + bh, bx:bx + bw].copy()
    arr = _to_rgb(arr)

    mask = _find_block_mask(arr, config)
    if not np.any(mask):
        return []

    # 參考格子尺寸
    grid_region = config.get("GRID_REGION")
    cell_size = grid_region[2] / 8.0 if grid_region else bw / 12.0

    # 依 x 分群（同一方塊內的小間隙會被合併）
    min_gap = max(8, int(cell_size * 0.5))
    groups = _split_groups(mask, min_gap)

    min_pixels = max(10, cell_size * cell_size * 0.15)

    found = []
    for x_start, x_end in groups:
        sub_mask = mask[:, x_start:x_end]

        # 垂直裁剪：只取有像素的 y 範圍
        y_proj = sub_mask.any(axis=1)
        y_indices = np.where(y_proj)[0]
        if len(y_indices) == 0:
            continue
        y_start, y_end = int(y_indices[0]), int(y_indices[-1]) + 1
        sub_mask_trimmed = sub_mask[y_start:y_end, :]

        if sub_mask_trimmed.sum() < min_pixels:
            continue

        shape = _detect_shape(sub_mask_trimmed, cell_size)

        cx = int((x_start + x_end) / 2) + bx
        cy = int((y_start + y_end) / 2) + by
        found.append((cx, cy, len(found), shape))

    found.sort(key=lambda t: t[0])
    return found[:3]


def detect_zoomed_block_in_region(img, search_region, config):
    """
    在畫面的某一塊區域內偵測「單一方塊」（例如下推後在空白區的放大方塊）。
    - search_region: (x, y, w, h) 相對整張 img 的裁切範圍
    - 回傳 (center_x, center_y, bbox_w, bbox_h) 相對整張圖，若無則回傳 None
    """
    x0, y0, sw, sh = search_region
    if isinstance(img, Image.Image):
        crop = img.crop((x0, y0, x0 + sw, y0 + sh))
        arr = np.array(crop)
    else:
        arr = img[y0:y0 + sh, x0:x0 + sw].copy()
    arr = _to_rgb(arr)

    mask = _find_block_mask(arr, config)
    if not np.any(mask):
        return None

    ys, xs = np.where(mask)
    min_x, max_x = int(xs.min()), int(xs.max())
    min_y, max_y = int(ys.min()), int(ys.max())
    bbox_w = max_x - min_x + 1
    bbox_h = max_y - min_y + 1
    # 中心相對於 crop，再換成相對整張圖
    cx = x0 + (min_x + max_x + 1) / 2.0
    cy = y0 + (min_y + max_y + 1) / 2.0
    return (cx, cy, bbox_w, bbox_h)
