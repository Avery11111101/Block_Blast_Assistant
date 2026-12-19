"""Block Blast 標準方塊形狀庫與抗模糊模板比對工具。"""

from __future__ import annotations

import cv2
import numpy as np

from src.models import BlockShape


def normalize_cells(cells: set[tuple[int, int]] | list[tuple[int, int]] | frozenset[tuple[int, int]]) -> frozenset[tuple[int, int]]:
    """將方塊座標正規化至左上角 (0, 0)。"""
    if not cells:
        return frozenset()
    min_r = min(r for r, _ in cells)
    min_c = min(c for _, c in cells)
    return frozenset((r - min_r, c - min_c) for r, c in cells)


def _rotate_90(cells: frozenset[tuple[int, int]]) -> frozenset[tuple[int, int]]:
    return normalize_cells({(c, -r) for r, c in cells})


def _all_rotations(cells: frozenset[tuple[int, int]]) -> list[frozenset[tuple[int, int]]]:
    seen: list[frozenset[tuple[int, int]]] = []
    cur = normalize_cells(cells)
    for _ in range(4):
        if cur not in seen:
            seen.append(cur)
        cur = _rotate_90(cur)
    return seen


def _parse_pattern(pattern: str) -> frozenset[tuple[int, int]]:
    cells: set[tuple[int, int]] = set()
    lines = [line.strip() for line in pattern.strip().splitlines() if line.strip()]
    for r, line in enumerate(lines):
        for c, ch in enumerate(line):
            if ch == "#":
                cells.add((r, c))
    return normalize_cells(cells)


# 基礎原型定義（會自動展開所有不重複的 90° 旋轉變體）
_BASE_PROTOTYPES: list[tuple[str, str]] = [
    ("1x1", "#"),
    ("1x2", "##"),
    ("1x3", "###"),
    ("1x4", "####"),
    ("1x5", "#####"),
    ("2x2", "##\n##"),
    ("3x3", "###\n###\n###"),
    ("2x3", "###\n###"),
    # 小 L（3 格）
    ("L3", "#.\n##"),
    # 大 L（5 格，3x3 角落）
    ("L5", "#..\n#..\n###"),
    # 中 L / J（4 格）
    ("L4", "#.\n#.\n##"),
    ("J4", ".#\n.#\n##"),
    # T 字型（4 格）
    ("T4", "###\n.#."),
    # S / Z 字型（4 格）
    ("S4", ".##\n##."),
    ("Z4", "##.\n.##"),
    # 斜線（2 格與 3 格）
    ("D2", "#.\n.#"),
    ("D3", "#..\n.#.\n..#"),
]


def _build_standard_library() -> tuple[BlockShape, ...]:
    shapes: list[BlockShape] = []
    seen_cells: set[frozenset[tuple[int, int]]] = set()
    for base_name, pat in _BASE_PROTOTYPES:
        rots = _all_rotations(_parse_pattern(pat))
        for idx, cells in enumerate(rots):
            if cells in seen_cells:
                continue
            seen_cells.add(cells)
            name = base_name if len(rots) == 1 else f"{base_name}_{idx}"
            shapes.append(BlockShape(name=name, cells=cells))
    return tuple(shapes)


STANDARD_SHAPES: tuple[BlockShape, ...] = _build_standard_library()

# UI 快速編輯器常用的精選方塊代表
QUICK_PICK_SHAPES: tuple[BlockShape, ...] = tuple(
    s for s in STANDARD_SHAPES
    if s.name in {
        "1x1", "1x2_0", "1x2_1", "1x3_0", "1x3_1", "1x4_0", "1x4_1",
        "1x5_0", "1x5_1", "2x2", "3x3", "2x3_0", "2x3_1",
        "L3_0", "L5_0", "T4_0", "S4_0", "Z4_0",
    }
)


def shape_to_template(shape: BlockShape, cell_px: int = 16) -> np.ndarray:
    """將形狀渲染為二值化模板 (uint8, 值為 0 或 1)。"""
    h = shape.height * cell_px
    w = shape.width * cell_px
    tmpl = np.zeros((h, w), dtype=np.uint8)
    for r, c in shape.cells:
        tmpl[r * cell_px:(r + 1) * cell_px, c * cell_px:(c + 1) * cell_px] = 1
    return tmpl


_SHAPE_TEMPLATES: dict[str, np.ndarray] = {
    shape.name: shape_to_template(shape, cell_px=16) for shape in STANDARD_SHAPES
}


def find_shape_by_cells(cells: frozenset[tuple[int, int]]) -> BlockShape:
    """根據格子集合查找標準形狀，找不到則建立自訂形狀。"""
    norm = normalize_cells(cells)
    for s in STANDARD_SHAPES:
        if s.cells == norm:
            return s
    return BlockShape(name="custom", cells=norm, confidence=1.0)


def _compute_shape_seam_ratio(
    shape: BlockShape,
    gy: np.ndarray,
    gx: np.ndarray,
) -> float | None:
    """
    評估候選形狀的內部接縫位置是否與實際方塊立體邊界梯度對齊。
    回傳 seam_grad / mid_grad 比值；若形狀無內部接縫（如 1x1、D2、D3）則回傳 None。
    """
    mh, mw = gy.shape
    if mh < 6 or mw < 6:
        return None

    cell_h = mh / float(shape.height)
    cell_w = mw / float(shape.width)

    h_seams: list[float] = []
    v_seams: list[float] = []
    mid_gy_vals: list[float] = []
    mid_gx_vals: list[float] = []

    cells = shape.cells
    for r, c in cells:
        y_mid0 = max(0, int(round((r + 0.35) * cell_h)))
        y_mid1 = min(mh, max(y_mid0 + 1, int(round((r + 0.65) * cell_h))))
        x_mid0 = max(0, int(round((c + 0.35) * cell_w)))
        x_mid1 = min(mw, max(x_mid0 + 1, int(round((c + 0.65) * cell_w))))
        mid_gy_vals.append(float(gy[y_mid0:y_mid1, x_mid0:x_mid1].mean()))
        mid_gx_vals.append(float(gx[y_mid0:y_mid1, x_mid0:x_mid1].mean()))

        if (r + 1, c) in cells:
            sy = int(round((r + 1) * cell_h))
            sx0 = max(0, int(round((c + 0.2) * cell_w)))
            sx1 = min(mw, max(sx0 + 1, int(round((c + 0.8) * cell_w))))
            h_seams.append(float(gy[max(0, sy - 1) : min(mh, sy + 2), sx0:sx1].mean()))

        if (r, c + 1) in cells:
            sx = int(round((c + 1) * cell_w))
            sy0 = max(0, int(round((r + 0.2) * cell_h)))
            sy1 = min(mh, max(sy0 + 1, int(round((r + 0.8) * cell_h))))
            v_seams.append(float(gx[sy0:sy1, max(0, sx - 1) : min(mw, sx + 2)].mean()))

    if not h_seams and not v_seams:
        return None

    ratios: list[float] = []
    if h_seams:
        mid_y = max(4.0, float(np.mean(mid_gy_vals)))
        ratios.append(float(np.mean(h_seams)) / mid_y)
    if v_seams:
        mid_x = max(4.0, float(np.mean(mid_gx_vals)))
        ratios.append(float(np.mean(v_seams)) / mid_x)
    return float(np.mean(ratios))


def match_mask_to_shape(
    binary_mask: np.ndarray,
    expected_cell_px: float | None = None,
    crop_bgr: np.ndarray | None = None,
) -> tuple[BlockShape, float]:
    """
    將裁切後的前景二值遮罩與標準形狀庫進行抗模糊比對。

    結合四項特徵：
    1. 縮放後的遮罩 IoU（交併比），對抗模糊與雜訊極具魯棒性
    2. 外框長寬比相符度
    3. （若提供 expected_cell_px）預期格數尺寸相符度，用於區分 1x1 / 2x2 / 3x3 與不同長度直線
    4. （若提供 crop_bgr 且畫面具可見方塊接縫）內部接縫梯度對齊度，精準區分 1x4 vs 1x5 等長條與實心矩形
    """
    if binary_mask.size == 0 or np.count_nonzero(binary_mask) == 0:
        return BlockShape(name="empty", cells=frozenset(), confidence=0.0), 0.0

    mask_bin = (binary_mask > 0).astype(np.uint8)
    mh, mw = mask_bin.shape[:2]
    mask_aspect = mw / max(1.0, float(mh))

    gy: np.ndarray | None = None
    gx: np.ndarray | None = None
    if crop_bgr is not None and crop_bgr.shape[:2] == (mh, mw) and mh >= 6 and mw >= 6:
        gray = cv2.cvtColor(crop_bgr, cv2.COLOR_BGR2GRAY).astype(np.float32)
        gy = np.abs(cv2.Sobel(gray, cv2.CV_32F, 0, 1, ksize=3))
        gx = np.abs(cv2.Sobel(gray, cv2.CV_32F, 1, 0, ksize=3))

    candidates: list[tuple[BlockShape, float, float, float | None, float | None]] = []
    max_seam_ratio = 0.0

    for shape in STANDARD_SHAPES:
        tmpl = _SHAPE_TEMPLATES[shape.name]
        th, tw = tmpl.shape

        # 1. 長寬比相符度（快速過濾明顯不符的形狀）
        shape_aspect = shape.width / max(1.0, float(shape.height))
        aspect_ratio = min(mask_aspect, shape_aspect) / max(mask_aspect, shape_aspect)
        if aspect_ratio < 0.55:
            continue

        # 2. 將輸入遮罩縮放到模板尺寸計算 IoU
        resized = cv2.resize(mask_bin, (tw, th), interpolation=cv2.INTER_AREA)
        resized_bin = (resized >= 0.45).astype(np.uint8)
        inter = int(np.logical_and(resized_bin, tmpl).sum())
        union = int(np.logical_or(resized_bin, tmpl).sum())
        iou = inter / max(1, union)

        # 3. 尺寸相符度（利用棋盤單格推算的預覽單格像素）
        size_score: float | None = None
        if expected_cell_px is not None and expected_cell_px > 2.0:
            est_w = mw / expected_cell_px
            est_h = mh / expected_cell_px
            err_w = abs(est_w - shape.width) / max(1.0, shape.width)
            err_h = abs(est_h - shape.height) / max(1.0, shape.height)
            size_score = max(0.0, 1.0 - 0.65 * (err_w + err_h))

        # 4. 內部方塊接縫對齊度（僅當影像具有足夠清晰的立體接縫時啟用）
        seam_ratio: float | None = None
        if gy is not None and gx is not None:
            seam_ratio = _compute_shape_seam_ratio(shape, gy, gx)
            if seam_ratio is not None and seam_ratio > max_seam_ratio:
                max_seam_ratio = seam_ratio

        candidates.append((shape, iou, aspect_ratio, size_score, seam_ratio))

    use_seams = max_seam_ratio >= 1.85
    best_shape = STANDARD_SHAPES[0]
    best_score = -1.0
    best_iou = 0.0

    for shape, iou, aspect_ratio, size_score, seam_ratio in candidates:
        if use_seams:
            if seam_ratio is None:
                seam_score = 0.30
            else:
                seam_score = float(np.clip((seam_ratio - 1.0) / 3.5, 0.0, 1.0))

            if size_score is not None:
                score = 0.42 * iou + 0.13 * aspect_ratio + 0.25 * size_score + 0.20 * seam_score
            else:
                score = 0.58 * iou + 0.17 * aspect_ratio + 0.25 * seam_score
        else:
            if size_score is not None:
                score = 0.52 * iou + 0.16 * aspect_ratio + 0.32 * size_score
            else:
                score = 0.78 * iou + 0.22 * aspect_ratio

        if score > best_score:
            best_score = score
            best_shape = shape
            best_iou = iou

    # 綜合信心度介於 0~1
    confidence = float(np.clip(min(best_score, best_iou * 1.08), 0.0, 1.0))
    return BlockShape(
        name=best_shape.name,
        cells=best_shape.cells,
        confidence=confidence,
    ), confidence
