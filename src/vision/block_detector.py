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

        results: list[BlockShape | None] = []
        for slot_idx in range(3):
            x0 = int(slot_idx * w / 3.0)
            x1 = int((slot_idx + 1) * w / 3.0)
            slot_dist = dist_map[:, x0:x1]
            shape = self._detect_single_slot(
                slot_dist=slot_dist,
                threshold=colors.tray_delta_threshold,
                expected_cell_px=expected_cell_px,
                slot_index=slot_idx,
            )
            results.append(shape)
        return results

    def _detect_single_slot(
        self,
        slot_dist: np.ndarray,
        threshold: float,
        expected_cell_px: float | None,
        slot_index: int,
    ) -> BlockShape | None:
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

        shape, confidence = match_mask_to_shape(crop_mask, expected_cell_px=expected_cell_px)
        if shape.size == 0:
            return None
        return shape.with_slot(slot_index=slot_index, confidence=confidence)
