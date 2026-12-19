"""標準形狀庫與抗模糊 IoU 模板比對單元測試。"""

from __future__ import annotations

import unittest

import cv2
import numpy as np

from src.shapes import STANDARD_SHAPES, match_mask_to_shape, shape_to_template


class TestShapes(unittest.TestCase):
    def test_standard_library_non_empty(self) -> None:
        self.assertGreaterEqual(len(STANDARD_SHAPES), 35)

    def test_blurred_mask_matching(self) -> None:
        cell_px = 18
        targets = ["1x4_1", "2x2", "3x3", "L3_0", "T4_0", "S4_0"]
        shape_map = {s.name: s for s in STANDARD_SHAPES}

        for name in targets:
            expected = shape_map[name]
            tmpl = shape_to_template(expected, cell_px=cell_px) * 255
            # 模擬低畫質模糊：邊緣補白後做高斯模糊再二值化
            padded = cv2.copyMakeBorder(tmpl, 4, 4, 4, 4, cv2.BORDER_CONSTANT, value=0)
            blurred = cv2.GaussianBlur(padded, (7, 7), 1.8)
            noisy_mask = (blurred > 110).astype(np.uint8) * 255
            ys, xs = np.nonzero(noisy_mask)
            crop = noisy_mask[ys.min():ys.max() + 1, xs.min():xs.max() + 1]

            matched, conf = match_mask_to_shape(crop, expected_cell_px=float(cell_px))
            self.assertEqual(matched.cells, expected.cells, f"Failed matching {name}, got {matched.name}")
            self.assertGreater(conf, 0.70)


if __name__ == "__main__":
    unittest.main()
