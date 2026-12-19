"""低畫質、高斯模糊與 JPEG 壓縮情境下的視覺辨識整合測試。"""

from __future__ import annotations

import unittest

import cv2
import numpy as np

from src.models import BlockShape
from src.shapes import STANDARD_SHAPES
from src.vision.block_detector import BlockDetector
from src.vision.board_detector import BoardDetector
from src.vision.color_model import auto_calibrate_colors


def _degrade_image(img_bgr: np.ndarray) -> np.ndarray:
    """模擬低畫質手機鏡像：高斯模糊 (7×7) + JPEG quality=25 壓縮。"""
    blurred = cv2.GaussianBlur(img_bgr, (7, 7), 1.6)
    ok, enc = cv2.imencode(".jpg", blurred, [int(cv2.IMWRITE_JPEG_QUALITY), 25])
    assert ok
    decoded = cv2.imdecode(enc, cv2.IMREAD_COLOR)
    assert decoded is not None
    return decoded


def _render_synthetic_board(grid: list[list[bool]], cell_px: int = 36) -> np.ndarray:
    size = cell_px * 8
    # 深藍紫空格色（接近 Block Blast 真實風格，BGR 格式）
    img = np.full((size, size, 3), (85, 43, 37), dtype=np.uint8)
    palette = [
        (230, 120, 45),   # 藍
        (45, 195, 70),    # 綠
        (35, 135, 240),   # 橘
        (235, 210, 55),   # 青
    ]
    for r in range(8):
        for c in range(8):
            x0, y0 = c * cell_px, r * cell_px
            cv2.rectangle(img, (x0, y0), (x0 + cell_px - 1, y0 + cell_px - 1), (72, 37, 31), 1)
            if grid[r][c]:
                color = palette[(r + c) % len(palette)]
                cv2.rectangle(
                    img, (x0 + 2, y0 + 2), (x0 + cell_px - 3, y0 + cell_px - 3), color, -1
                )
    return img


def _render_synthetic_tray(
    shapes: list[BlockShape | None],
    width: int = 288,
    height: int = 110,
    cell_px: int = 18,
) -> np.ndarray:
    # 淺藍紫背景色（BGR）
    img = np.full((height, width, 3), (144, 83, 66), dtype=np.uint8)
    colors = [(235, 125, 45), (235, 210, 55), (45, 195, 70)]

    for slot_idx, shape in enumerate(shapes):
        if shape is None:
            continue
        slot_w = width // 3
        cx = slot_idx * slot_w + slot_w // 2
        cy = height // 2
        bw = shape.width * cell_px
        bh = shape.height * cell_px
        ox = cx - bw // 2
        oy = cy - bh // 2
        col = colors[slot_idx % len(colors)]
        for r, c in shape.cells:
            x0 = ox + c * cell_px
            y0 = oy + r * cell_px
            cv2.rectangle(img, (x0 + 1, y0 + 1), (x0 + cell_px - 2, y0 + cell_px - 2), col, -1)
    return img


class TestVisionBlur(unittest.TestCase):
    def test_board_and_tray_detection_under_heavy_blur(self) -> None:
        shape_map = {s.name: s for s in STANDARD_SHAPES}
        expected_grid = [[False] * 8 for _ in range(8)]
        for r in range(5, 8):
            for c in range(0, 3):
                expected_grid[r][c] = True
        for r in range(6, 8):
            for c in range(4, 7):
                expected_grid[r][c] = True

        expected_tray: list[BlockShape | None] = [
            shape_map["1x5_1"],  # 直條 5 格
            shape_map["L4_0"],   # L 形 4 格
            shape_map["2x2"],    # 2×2 正方形
        ]

        board_blur = _degrade_image(_render_synthetic_board(expected_grid, cell_px=36))
        tray_blur = _degrade_image(_render_synthetic_tray(expected_tray, width=288, height=110, cell_px=18))

        colors = auto_calibrate_colors(board_blur, tray_blur)
        board_det = BoardDetector().detect(board_blur, colors)
        tray_det = BlockDetector().detect_tray(tray_blur, colors, board_cell_px=36.0)

        self.assertEqual(board_det.grid, expected_grid)
        for idx, exp in enumerate(expected_tray):
            got = tray_det[idx]
            self.assertIsNotNone(got, f"Slot {idx} missed under blur")
            assert got is not None and exp is not None
            self.assertEqual(got.cells, exp.cells, f"Slot {idx}: expected {exp.name}, got {got.name}")


if __name__ == "__main__":
    unittest.main()
