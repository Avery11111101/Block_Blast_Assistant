"""下方三槽位待放方塊的抗模糊辨識器（LAB 分割 + 形態學去噪 + 標準形狀庫 IoU 匹配）。"""

from __future__ import annotations

import cv2
import numpy as np

from src.models import BlockShape, ColorCalibration
from src.shapes import match_mask_to_shape
from src.vision.color_model import bgr_to_lab, lab_distance_map


class BlockDetector:
    """將下方區域切分為三個獨立槽位，並抵抗模糊進行方塊形狀辨識。"""

    def __init__(self, min_area_ratio: float = 0.008) -> None:
        self.min_area_ratio = min_area_ratio

    def detect_tray(
        self,
        tray_bgr: np.ndarray,
        colors: ColorCalibration,
        board_cell_px: float | None = None,
    ) -> list[BlockShape | None]:
        """回傳長度固定為 3 的清單；空槽位為 None。"""
        if tray_bgr.size == 0:
            return [None, None, None]

        # 輕度高斯平滑壓低 JPEG 塊狀雜訊
        smoothed = cv2.GaussianBlur(tray_bgr, (3, 3), 0)
        lab_img = bgr_to_lab(smoothed)
        dist_map = lab_distance_map(lab_img, colors.tray_bg_lab)

        h, w = dist_map.shape[:2]
        expected_cell_px = (
            board_cell_px * colors.tray_cell_scale
            if board_cell_px is not None and board_cell_px > 4.0
            else None
        )

        crops: list[tuple[np.ndarray, np.ndarray] | None] = []
        for slot_idx in range(3):
            x0 = int(slot_idx * w / 3.0)
            x1 = int((slot_idx + 1) * w / 3.0)
            slot_dist = dist_map[:, x0:x1]
            slot_bgr = tray_bgr[:, x0:x1]
            crops.append(
                self._extract_slot_crop(
                    slot_dist=slot_dist,
                    slot_bgr=slot_bgr,
                    threshold=colors.tray_delta_threshold,
                )
            )

        # 同畫面三個槽位共用相同的預覽單格大小：若有多個有效槽位，聯合微調單格尺度以抵抗棋盤邊框框選誤差
        active_indices = [idx for idx, item in enumerate(crops) if item is not None]
        if not active_indices:
            return [None, None, None]

        if expected_cell_px is not None and len(active_indices) >= 2:
            best_joint_score = -1.0
            best_results: list[BlockShape | None] = [None, None, None]
            for scale_factor in (0.78, 0.84, 0.90, 0.96, 1.00, 1.06, 1.12):
                cand_cell_px = expected_cell_px * scale_factor
                cand_results: list[BlockShape | None] = [None, None, None]
                total_conf = 0.0
                for idx in active_indices:
                    crop_mask, crop_bgr = crops[idx]  # type: ignore[misc]
                    shape, conf = match_mask_to_shape(
                        crop_mask, expected_cell_px=cand_cell_px, crop_bgr=crop_bgr
                    )
                    if shape.size > 0:
                        cand_results[idx] = shape.with_slot(slot_index=idx, confidence=conf)
                        total_conf += conf
                # 輕微偏好貼近先驗比例，避免無差異時過度偏移
                joint_score = total_conf - 0.05 * len(active_indices) * abs(scale_factor - 1.0)
                if joint_score > best_joint_score:
                    best_joint_score = joint_score
                    best_results = cand_results
            return best_results

        results: list[BlockShape | None] = [None, None, None]
        for idx in active_indices:
            crop_mask, crop_bgr = crops[idx]  # type: ignore[misc]
            shape, conf = match_mask_to_shape(
                crop_mask, expected_cell_px=expected_cell_px, crop_bgr=crop_bgr
            )
            if shape.size > 0:
                results[idx] = shape.with_slot(slot_index=idx, confidence=conf)
        return results

    def _extract_slot_crop(
        self,
        slot_dist: np.ndarray,
        slot_bgr: np.ndarray,
        threshold: float,
    ) -> tuple[np.ndarray, np.ndarray] | None:
        sh, sw = slot_dist.shape[:2]
        slot_area = max(1, sh * sw)

        raw_mask = (slot_dist >= threshold).astype(np.uint8) * 255

        # 形態學去噪：先閉運算填補模糊內部小縫，再開運算移除孤立雜點
        k_size = 3 if min(sh, sw) < 120 else 5
        kernel = cv2.getStructuringElement(cv2.MORPH_RECT, (k_size, k_size))
        cleaned = cv2.morphologyEx(raw_mask, cv2.MORPH_CLOSE, kernel)
        cleaned = cv2.morphologyEx(cleaned, cv2.MORPH_OPEN, kernel)

        num_labels, labels, stats, _ = cv2.connectedComponentsWithStats(cleaned, connectivity=8)
        min_comp_area = max(20, int(slot_area * self.min_area_ratio))

        valid_mask = np.zeros_like(cleaned)
        valid_count = 0
        for label_id in range(1, num_labels):
            area = int(stats[label_id, cv2.CC_STAT_AREA])
            if area >= min_comp_area:
                valid_mask[labels == label_id] = 255
                valid_count += 1

        if valid_count == 0:
            return None

        # 裁切出所有有效前景像素的緊密 Bounding Box（支援對角線方塊多連通分量合併）
        ys, xs = np.nonzero(valid_mask)
        y_min, y_max = int(ys.min()), int(ys.max()) + 1
        x_min, x_max = int(xs.min()), int(xs.max()) + 1
        crop_mask = valid_mask[y_min:y_max, x_min:x_max]
        crop_bgr = slot_bgr[y_min:y_max, x_min:x_max]
        return crop_mask, crop_bgr
