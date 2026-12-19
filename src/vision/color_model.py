"""CIE LAB 色彩空間轉換、距離計算與跨主題自適應校準。"""

from __future__ import annotations

import cv2
import numpy as np

from src.models import ColorCalibration

# L 通道在低畫質壓縮下較易波動，適度加權色度 (a, b) 提升抗亮度漂移能力
LAB_WEIGHTS = np.array([0.85, 1.15, 1.15], dtype=np.float32)


def bgr_to_lab(img_bgr: np.ndarray) -> np.ndarray:
    """將 BGR 影像轉換為 float32 CIE LAB 空間。"""
    return cv2.cvtColor(img_bgr, cv2.COLOR_BGR2LAB).astype(np.float32)


def lab_distance_map(lab_img: np.ndarray, ref_lab: tuple[float, float, float]) -> np.ndarray:
    """計算影像每個像素與參考 LAB 色彩的加權歐氏距離。"""
    ref = np.array(ref_lab, dtype=np.float32).reshape((1, 1, 3))
    diff = (lab_img - ref) * LAB_WEIGHTS.reshape((1, 1, 3))
    return np.sqrt(np.sum(diff * diff, axis=2))


def lab_distance_scalar(lab_a: tuple[float, float, float], lab_b: tuple[float, float, float]) -> float:
    """計算兩個單點 LAB 色彩的加權歐氏距離。"""
    dl = (lab_a[0] - lab_b[0]) * float(LAB_WEIGHTS[0])
    da = (lab_a[1] - lab_b[1]) * float(LAB_WEIGHTS[1])
    db = (lab_a[2] - lab_b[2]) * float(LAB_WEIGHTS[2])
    return float(np.sqrt(dl * dl + da * da + db * db))


def _extract_board_cell_features(board_bgr: np.ndarray) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
    """
    擷取 8×8 棋盤 64 格的核心 LAB、彩度 (chroma) 與內部紋理強度 (texture)。
    - 核心區域：每格中央 45%×45%，避開模糊邊緣與格線。
    - 紋理區域：每格內部 12%~88%，用於區分平滑空格與具立體高光/陰影/材質的方塊。
    """
    lab_img = bgr_to_lab(board_bgr)
    gray_img = cv2.cvtColor(board_bgr, cv2.COLOR_BGR2GRAY).astype(np.float32)
    bh, bw = lab_img.shape[:2]

    labs = np.zeros((64, 3), dtype=np.float32)
    chromas = np.zeros(64, dtype=np.float32)
    textures = np.zeros(64, dtype=np.float32)

    idx = 0
    for r in range(8):
        cy0 = int((r + 0.275) * bh / 8.0)
        cy1 = max(cy0 + 1, int((r + 0.725) * bh / 8.0))
        ty0 = int((r + 0.12) * bh / 8.0)
        ty1 = max(ty0 + 1, int((r + 0.88) * bh / 8.0))
        for c in range(8):
            cx0 = int((c + 0.275) * bw / 8.0)
            cx1 = max(cx0 + 1, int((c + 0.725) * bw / 8.0))
            tx0 = int((c + 0.12) * bw / 8.0)
            tx1 = max(tx0 + 1, int((c + 0.88) * bw / 8.0))

            med = np.median(lab_img[cy0:cy1, cx0:cx1].reshape(-1, 3), axis=0)
            labs[idx] = med
            chromas[idx] = float(np.hypot(med[1] - 128.0, med[2] - 128.0))

            tpatch = gray_img[ty0:ty1, tx0:tx1]
            lap = float(np.mean(np.abs(cv2.Laplacian(tpatch, cv2.CV_32F))))
            std = float(np.std(tpatch))
            textures[idx] = std + 0.5 * lap
            idx += 1

    return labs, chromas, textures


def _estimate_tray_background(tray_bgr: np.ndarray) -> tuple[tuple[float, float, float], float]:
    """從當前下方槽位影像的四週邊緣即時估算背景 LAB 色與自適應門檻。"""
    tray_lab = bgr_to_lab(tray_bgr)
    th, tw = tray_lab.shape[:2]

    top_band = tray_lab[: max(2, int(th * 0.12)), :, :].reshape(-1, 3)
    bot_band = tray_lab[min(th - 2, int(th * 0.88)) :, :, :].reshape(-1, 3)
    left_band = tray_lab[:, : max(2, int(tw * 0.05)), :].reshape(-1, 3)
    right_band = tray_lab[:, min(tw - 2, int(tw * 0.95)) :, :].reshape(-1, 3)
    border_pixels = np.concatenate([top_band, bot_band, left_band, right_band], axis=0)

    tray_bg_lab = tuple(float(v) for v in np.median(border_pixels, axis=0))
    bg_diff = (border_pixels - np.array(tray_bg_lab, dtype=np.float32)) * LAB_WEIGHTS
    bg_dists = np.sqrt(np.sum(bg_diff * bg_diff, axis=1))
    tray_noise = float(np.percentile(bg_dists, 92)) if bg_dists.size else 5.0
    tray_threshold = float(np.clip(max(20.0, tray_noise * 2.2 + 9.0), 20.0, 42.0))
    return tray_bg_lab, tray_threshold  # type: ignore[return-value]


def _discover_empty_board_cluster(
    labs: np.ndarray,
    chromas: np.ndarray,
    textures: np.ndarray,
    radius: float = 14.5,
) -> tuple[tuple[float, float, float], float]:
    """
    無先驗跨主題空格聚類（不預設顏色、不預設亮暗方向、不預設空格比例）：
    依據「低紋理平滑度 + 低彩度中性色 + 群內高度一致 + 合理規模」自動找出空格群。
    """
    diff = (labs[:, None, :] - labs[None, :, :]) * LAB_WEIGHTS
    dist_mat = np.sqrt(np.sum(diff * diff, axis=2))

    candidates: list[dict[str, object]] = []
    used_masks: list[np.ndarray] = []

    for i in range(64):
        members = np.where(dist_mat[i] <= radius)[0]
        if len(members) < 3:
            continue
        mask = np.zeros(64, dtype=bool)
        mask[members] = True
        if any(np.sum(mask & um) / max(1, np.sum(mask | um)) > 0.7 for um in used_masks):
            continue
        used_masks.append(mask)

        med_lab = np.median(labs[members], axis=0)
        m_diff = (labs[members] - med_lab) * LAB_WEIGHTS
        m_dists = np.sqrt(np.sum(m_diff * m_diff, axis=1))
        spread = float(np.percentile(m_dists, 90))
        candidates.append(
            {
                "count": int(len(members)),
                "med_lab": med_lab,
                "spread": spread,
                "chroma": float(np.median(chromas[members])),
                "texture": float(np.median(textures[members])),
            }
        )

    if not candidates:
        fallback_lab = tuple(float(v) for v in np.median(labs, axis=0))
        return fallback_lab, 20.0  # type: ignore[return-value]

    min_chroma = min(float(c["chroma"]) for c in candidates)
    max_chroma = max(float(c["chroma"]) for c in candidates)
    chroma_span = max(10.0, max_chroma - min_chroma)

    min_tex = min(float(c["texture"]) for c in candidates)
    max_tex = max(float(c["texture"]) for c in candidates)
    tex_span = max(5.0, max_tex - min_tex)

    best_cand = candidates[0]
    best_score = float("inf")
    for cand in candidates:
        norm_chroma = (float(cand["chroma"]) - min_chroma) / chroma_span
        norm_tex = (float(cand["texture"]) - min_tex) / tex_span
        norm_spread = min(1.0, float(cand["spread"]) / 12.0)
        size_bonus = min(1.0, float(np.log1p(int(cand["count"]))) / float(np.log1p(24.0)))
        score = 1.4 * norm_tex + 1.2 * norm_chroma + 0.5 * norm_spread - 0.7 * size_bonus
        if score < best_score:
            best_score = score
            best_cand = cand

    empty_lab = tuple(float(v) for v in best_cand["med_lab"])  # type: ignore[arg-type]
    board_noise = float(best_cand["spread"])
    board_threshold = float(np.clip(max(18.0, board_noise * 2.4 + 8.0), 18.0, 38.0))
    return empty_lab, board_threshold  # type: ignore[return-value]


def auto_calibrate_colors(board_bgr: np.ndarray, tray_bgr: np.ndarray) -> ColorCalibration:
    """從當前棋盤與下方槽位影像無先驗自動估算空格色與背景色（免手動取色、跨主題適用）。"""
    return adaptive_calibrate_colors(board_bgr, tray_bgr, prev_colors=None)


def adaptive_calibrate_colors(
    board_bgr: np.ndarray,
    tray_bgr: np.ndarray,
    prev_colors: ColorCalibration | None = None,
) -> ColorCalibration:
    """
    每幀動態自適應色彩校準：
    - 下方背景色永遠由當前畫面即時估算，立即跟隨主題變換。
    - 若偵測到遊戲風格主題切換（下方背景大幅變色或盤面無格匹配舊空格色），
      立即執行無先驗空格聚類重新鎖定新主題。
    - 若仍在同一主題內且盤面仍有空格匹配，則以匹配到的空格微調基準，
      確保高佔用率（滿盤只剩少數空格）時也不會誤把方塊當成空格。
    """
    tray_bg_lab, tray_threshold = _estimate_tray_background(tray_bgr)
    labs, chromas, textures = _extract_board_cell_features(board_bgr)
    tray_cell_scale = prev_colors.tray_cell_scale if prev_colors is not None else 0.52

    if prev_colors is not None:
        tray_shift = lab_distance_scalar(tray_bg_lab, prev_colors.tray_bg_lab)
        if tray_shift <= 16.0:
            prev_empty = np.array(prev_colors.empty_board_lab, dtype=np.float32)
            dists = np.sqrt(np.sum(((labs - prev_empty) * LAB_WEIGHTS) ** 2, axis=1))
            matched = np.where(dists <= 16.0)[0]
            if len(matched) >= 3:
                med_lab = np.median(labs[matched], axis=0)
                m_dists = np.sqrt(np.sum(((labs[matched] - med_lab) * LAB_WEIGHTS) ** 2, axis=1))
                board_noise = float(np.percentile(m_dists, 90))
                board_threshold = float(np.clip(max(18.0, board_noise * 2.4 + 8.0), 18.0, 38.0))
                return ColorCalibration(
                    empty_board_lab=tuple(float(v) for v in med_lab),  # type: ignore[arg-type]
                    tray_bg_lab=tray_bg_lab,
                    board_delta_threshold=board_threshold,
                    tray_delta_threshold=tray_threshold,
                    tray_cell_scale=tray_cell_scale,
                )
            if tray_shift <= 10.0 and len(matched) >= 1:
                # 主題未切換且盤面極滿（只剩 1~2 格空格），沿用上一幀穩定的棋盤空格色
                return ColorCalibration(
                    empty_board_lab=prev_colors.empty_board_lab,
                    tray_bg_lab=tray_bg_lab,
                    board_delta_threshold=prev_colors.board_delta_threshold,
                    tray_delta_threshold=tray_threshold,
                    tray_cell_scale=tray_cell_scale,
                )

    empty_board_lab, board_threshold = _discover_empty_board_cluster(labs, chromas, textures)
    return ColorCalibration(
        empty_board_lab=empty_board_lab,
        tray_bg_lab=tray_bg_lab,
        board_delta_threshold=board_threshold,
        tray_delta_threshold=tray_threshold,
        tray_cell_scale=tray_cell_scale,
    )
