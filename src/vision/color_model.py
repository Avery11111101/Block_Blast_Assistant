"""CIE LAB 色彩空間轉換、距離計算與自動背景取樣校準。"""

from __future__ import annotations

import cv2
import numpy as np

from src.models import ColorCalibration


def bgr_to_lab(img_bgr: np.ndarray) -> np.ndarray:
    """將 BGR 影像轉換為 float32 CIE LAB 空間。"""
    return cv2.cvtColor(img_bgr, cv2.COLOR_BGR2LAB).astype(np.float32)


def lab_distance_map(lab_img: np.ndarray, ref_lab: tuple[float, float, float]) -> np.ndarray:
    """計算影像每個像素與參考 LAB 色彩的加權歐氏距離。"""
    ref = np.array(ref_lab, dtype=np.float32).reshape((1, 1, 3))
    diff = lab_img - ref
    # L 通道在低畫質壓縮下較易波動，適度加權色度 (a, b) 提升抗亮度漂移能力
    weights = np.array([0.85, 1.15, 1.15], dtype=np.float32).reshape((1, 1, 3))
    weighted = diff * weights
    return np.sqrt(np.sum(weighted * weighted, axis=2))


def lab_distance_scalar(lab_a: tuple[float, float, float], lab_b: tuple[float, float, float]) -> float:
    """計算兩個單點 LAB 色彩的加權歐氏距離。"""
    dl = (lab_a[0] - lab_b[0]) * 0.85
    da = (lab_a[1] - lab_b[1]) * 1.15
    db = (lab_a[2] - lab_b[2]) * 1.15
    return float(np.sqrt(dl * dl + da * da + db * db))


def auto_calibrate_colors(board_bgr: np.ndarray, tray_bgr: np.ndarray) -> ColorCalibration:
    """
    從棋盤與下方槽位影像自動估算空格色與背景色（免手動取色）。
    - 棋盤空格：取 8×8 各格中央核心的中位數 LAB，挑選最暗前 45% 群體的中位數。
    - 下方背景：取槽位四週邊緣像素的中位數 LAB。
    """
    board_lab = bgr_to_lab(board_bgr)
    bh, bw = board_lab.shape[:2]
    cell_samples: list[np.ndarray] = []
    for r in range(8):
        y0 = int((r + 0.28) * bh / 8.0)
        y1 = max(y0 + 1, int((r + 0.72) * bh / 8.0))
        for c in range(8):
            x0 = int((c + 0.28) * bw / 8.0)
            x1 = max(x0 + 1, int((c + 0.72) * bw / 8.0))
            patch = board_lab[y0:y1, x0:x1]
            cell_samples.append(np.median(patch.reshape(-1, 3), axis=0))

    samples_arr = np.stack(cell_samples, axis=0)
    # 依亮度 L 排序，取較暗的 45% 作為空格樣本（即使棋盤已放滿一半也能正確找到空格色）
    order = np.argsort(samples_arr[:, 0])
    dark_count = max(8, int(len(order) * 0.45))
    dark_cells = samples_arr[order[:dark_count]]
    empty_board_lab = tuple(float(v) for v in np.median(dark_cells, axis=0))

    # 計算暗色群體內部離散度，自適應決定安全門檻
    dark_dists = [lab_distance_scalar(tuple(c), empty_board_lab) for c in dark_cells]  # type: ignore[arg-type]
    board_noise = float(np.percentile(dark_dists, 90)) if dark_dists else 5.0
    board_threshold = float(np.clip(max(18.0, board_noise * 2.4 + 8.0), 18.0, 38.0))

    # 下方槽位背景：取上下各 12% 與左右各 5% 邊緣像素
    tray_lab = bgr_to_lab(tray_bgr)
    th, tw = tray_lab.shape[:2]
    top_band = tray_lab[: max(2, int(th * 0.12)), :, :].reshape(-1, 3)
    bot_band = tray_lab[min(th - 2, int(th * 0.88)) :, :, :].reshape(-1, 3)
    left_band = tray_lab[:, : max(2, int(tw * 0.05)), :].reshape(-1, 3)
    right_band = tray_lab[:, min(tw - 2, int(tw * 0.95)) :, :].reshape(-1, 3)
    border_pixels = np.concatenate([top_band, bot_band, left_band, right_band], axis=0)
    tray_bg_lab = tuple(float(v) for v in np.median(border_pixels, axis=0))

    bg_diff = border_pixels - np.array(tray_bg_lab, dtype=np.float32)
    bg_dists = np.sqrt(np.sum((bg_diff * np.array([0.85, 1.15, 1.15])) ** 2, axis=1))
    tray_noise = float(np.percentile(bg_dists, 92)) if bg_dists.size else 5.0
    tray_threshold = float(np.clip(max(20.0, tray_noise * 2.2 + 9.0), 20.0, 42.0))

    return ColorCalibration(
        empty_board_lab=empty_board_lab,  # type: ignore[arg-type]
        tray_bg_lab=tray_bg_lab,  # type: ignore[arg-type]
        board_delta_threshold=board_threshold,
        tray_delta_threshold=tray_threshold,
    )
