"""低畫質、高斯模糊與 JPEG 壓縮情境下的視覺辨識整合測試。"""

from __future__ import annotations

import unittest

import cv2
import numpy as np

from src.models import BlockShape
from src.shapes import STANDARD_SHAPES
from src.vision.block_detector import BlockDetector
from src.vision.board_detector import BoardDetector
from src.vision.color_model import adaptive_calibrate_colors, auto_calibrate_colors


def _degrade_image(img_bgr: np.ndarray) -> np.ndarray:
    """模擬低畫質手機鏡像：高斯模糊 (7×7) + JPEG quality=25 壓縮。"""
    blurred = cv2.GaussianBlur(img_bgr, (7, 7), 1.6)
    ok, enc = cv2.imencode(".jpg", blurred, [int(cv2.IMWRITE_JPEG_QUALITY), 25])
    assert ok
    decoded = cv2.imdecode(enc, cv2.IMREAD_COLOR)
    assert decoded is not None
    return decoded


def _render_synthetic_board(
    grid: list[list[bool]],
    cell_px: int = 36,
    empty_bgr: tuple[int, int, int] = (85, 43, 37),
    line_bgr: tuple[int, int, int] = (72, 37, 31),
) -> np.ndarray:
    size = cell_px * 8
    img = np.full((size, size, 3), empty_bgr, dtype=np.uint8)
    palette = [
        (230, 120, 45),   # 藍
        (45, 195, 70),    # 綠
        (35, 135, 240),   # 橘
        (235, 210, 55),   # 青
    ]
    for r in range(8):
        for c in range(8):
            x0, y0 = c * cell_px, r * cell_px
            cv2.rectangle(img, (x0, y0), (x0 + cell_px - 1, y0 + cell_px - 1), line_bgr, 1)
            if grid[r][c]:
                color = palette[(r + c) % len(palette)]
                cv2.rectangle(
                    img, (x0 + 2, y0 + 2), (x0 + cell_px - 3, y0 + cell_px - 3), color, -1
                )
                # 模擬真實方塊的立體高光與陰影邊框
                cv2.line(img, (x0 + 3, y0 + 3), (x0 + cell_px - 4, y0 + 3), (255, 255, 255), 1)
                cv2.line(
                    img,
                    (x0 + 3, y0 + cell_px - 4),
                    (x0 + cell_px - 4, y0 + cell_px - 4),
                    (30, 30, 30),
                    1,
                )
    return img


def _render_synthetic_tray(
    shapes: list[BlockShape | None],
    width: int = 288,
    height: int = 110,
    cell_px: int = 18,
    bg_bgr: tuple[int, int, int] = (144, 83, 66),
) -> np.ndarray:
    img = np.full((height, width, 3), bg_bgr, dtype=np.uint8)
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

    def test_dynamic_theme_switching_and_light_theme(self) -> None:
        """驗證遊戲主題從深藍切換為木頭棕、淺米白（空格比方塊亮）時能即時自動適應。"""
        shape_map = {s.name: s for s in STANDARD_SHAPES}
        # 故意製造高佔用率（超過 60% 佔用，只剩 24 格空）
        expected_grid = [[False] * 8 for _ in range(8)]
        for r in range(8):
            for c in range(8):
                if (r < 5) or (r == 5 and c < 4):
                    expected_grid[r][c] = True
        expected_grid[0][3] = False
        expected_grid[1][4] = False
        expected_grid[2][3] = False
        expected_grid[3][3] = False

        expected_tray: list[BlockShape | None] = [
            shape_map["Z4_1"],
            shape_map["1x4_1"],
            shape_map["2x2"],
        ]

        # 1. 先在深藍主題校準取得舊顏色
        blue_board = _render_synthetic_board(expected_grid, empty_bgr=(85, 43, 37), line_bgr=(72, 37, 31))
        blue_tray = _render_synthetic_tray(expected_tray, bg_bgr=(144, 83, 66))
        prev_colors = auto_calibrate_colors(blue_board, blue_tray)

        # 2. 主題切換清單：暖棕木頭主題、淺米白主題（空格更亮）、暗黑霓虹主題
        themes = [
            ("warm_wood", (49, 89, 118), (35, 74, 96), (85, 144, 194)),
            ("light_paper", (232, 236, 240), (205, 210, 216), (242, 245, 248)),
            ("dark_neon", (28, 28, 32), (18, 18, 22), (42, 42, 48)),
        ]

        for name, empty_bgr, line_bgr, bg_bgr in themes:
            board_img = _degrade_image(
                _render_synthetic_board(expected_grid, empty_bgr=empty_bgr, line_bgr=line_bgr)
            )
            tray_img = _degrade_image(_render_synthetic_tray(expected_tray, bg_bgr=bg_bgr))

            # 傳入前一個主題的 prev_colors，驗證能自動偵測主題變更並即時重校準
            active_colors = adaptive_calibrate_colors(board_img, tray_img, prev_colors=prev_colors)
            board_det = BoardDetector().detect(board_img, active_colors)
            tray_det = BlockDetector().detect_tray(tray_img, active_colors, board_cell_px=36.0)

            self.assertEqual(board_det.grid, expected_grid, f"Theme {name} board mismatch")
            for idx, exp in enumerate(expected_tray):
                got = tray_det[idx]
                self.assertIsNotNone(got, f"Theme {name} slot {idx} missed")
                assert got is not None and exp is not None
                self.assertEqual(
                    got.cells, exp.cells, f"Theme {name} slot {idx}: expected {exp.name}, got {got.name}"
                )
            prev_colors = active_colors

    def test_loose_board_crop_and_long_bar_disambiguation(self) -> None:
        """驗證當棋盤框選偏寬（含外框 +10%）時，1x5 直條不會被誤判為 1x4。"""
        shape_map = {s.name: s for s in STANDARD_SHAPES}
        expected_tray: list[BlockShape | None] = [
            shape_map["2x3_1"],
            shape_map["J4_0"],
            shape_map["1x5_1"],
        ]
        # 繪製具立體接縫的方塊（模擬真實遊戲），且單格約為棋盤單格的 0.46 倍
        tray_img = np.full((150, 312, 3), (85, 144, 194), dtype=np.uint8)
        colors_bgr = [(45, 135, 240), (220, 190, 55), (210, 95, 185)]
        cell_px = 18
        for slot_idx, shape in enumerate(expected_tray):
            assert shape is not None
            slot_w = 312 // 3
            ox = slot_idx * slot_w + slot_w // 2 - (shape.width * cell_px) // 2
            oy = 75 - (shape.height * cell_px) // 2
            col = colors_bgr[slot_idx]
            for r, c in shape.cells:
                x0, y0 = ox + c * cell_px, oy + r * cell_px
                cv2.rectangle(tray_img, (x0, y0), (x0 + cell_px - 1, y0 + cell_px - 1), col, -1)
                # 模擬真實方塊的立體高光與陰影接縫
                cv2.rectangle(tray_img, (x0, y0), (x0 + cell_px - 1, y0 + cell_px - 1), (40, 40, 40), 1)
                cv2.line(tray_img, (x0 + 1, y0 + 1), (x0 + cell_px - 2, y0 + 1), (245, 245, 245), 1)

        board_img = _render_synthetic_board([[False] * 8 for _ in range(8)], cell_px=39)
        cal = auto_calibrate_colors(board_img, tray_img)
        # 故意傳入偏大 +10% 的 board_cell_px（模擬框選包含棋盤外框）
        tray_det = BlockDetector().detect_tray(tray_img, cal, board_cell_px=42.8)
        for idx, exp in enumerate(expected_tray):
            got = tray_det[idx]
            self.assertIsNotNone(got, f"Slot {idx} missed")
            assert got is not None and exp is not None
            self.assertEqual(got.cells, exp.cells, f"Slot {idx}: expected {exp.name}, got {got.name}")


if __name__ == "__main__":
    unittest.main()
