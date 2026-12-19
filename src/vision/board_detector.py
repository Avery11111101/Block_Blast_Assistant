"""8×8 棋盤抗模糊辨識器（核心內縮中位數取樣 + 信心度評估）。"""

from __future__ import annotations

import numpy as np

from src.models import BoardDetection, ColorCalibration
from src.vision.color_model import bgr_to_lab, lab_distance_scalar


class BoardDetector:
    """
    透過每格中央 45%×45% 核心區域的 CIE LAB 中位數比對，
    避開模糊邊緣與格線暈染，準確判定 8×8 棋盤佔用狀態。
    """

    def __init__(self, core_margin_ratio: float = 0.275) -> None:
        self.core_margin_ratio = core_margin_ratio

    def detect(self, board_bgr: np.ndarray, colors: ColorCalibration) -> BoardDetection:
        if board_bgr.size == 0:
            empty_grid = [[False] * 8 for _ in range(8)]
            empty_conf = [[0.0] * 8 for _ in range(8)]
            return BoardDetection(grid=empty_grid, confidences=empty_conf)

        lab_img = bgr_to_lab(board_bgr)
        h, w = lab_img.shape[:2]
        m = self.core_margin_ratio
        threshold = colors.board_delta_threshold

        grid: list[list[bool]] = [[False] * 8 for _ in range(8)]
        confidences: list[list[float]] = [[0.0] * 8 for _ in range(8)]

        for r in range(8):
            y0 = int((r + m) * h / 8.0)
            y1 = max(y0 + 1, int((r + 1.0 - m) * h / 8.0))
            for c in range(8):
                x0 = int((c + m) * w / 8.0)
                x1 = max(x0 + 1, int((c + 1.0 - m) * w / 8.0))

                patch = lab_img[y0:y1, x0:x1]
                med_lab = tuple(float(v) for v in np.median(patch.reshape(-1, 3), axis=0))
                delta = lab_distance_scalar(med_lab, colors.empty_board_lab)  # type: ignore[arg-type]

                occupied = delta >= threshold
                margin = abs(delta - threshold) / max(8.0, threshold * 0.55)
                conf = float(np.clip(0.5 + 0.5 * np.tanh(margin), 0.0, 1.0))

                grid[r][c] = occupied
                confidences[r][c] = conf

        return BoardDetection(grid=grid, confidences=confidences)
