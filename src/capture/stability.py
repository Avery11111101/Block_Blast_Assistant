"""畫面穩定性偵測器：過濾拖曳與消除動畫，僅在畫面靜止後觸發辨識。"""

from __future__ import annotations

import time

import cv2
import numpy as np


class FrameStabilityDetector:
    """透過降採樣幀差判斷畫面是否由變動轉為穩定。"""

    def __init__(
        self,
        motion_threshold: float = 3.2,
        change_from_last_threshold: float = 4.5,
        stable_seconds: float = 0.35,
    ) -> None:
        self.motion_threshold = motion_threshold
        self.change_from_last_threshold = change_from_last_threshold
        self.stable_seconds = stable_seconds

        self._prev_thumb: np.ndarray | None = None
        self._last_analyzed_thumb: np.ndarray | None = None
        self._stable_since: float | None = None
        self._has_triggered_current_still = False

    def reset(self) -> None:
        self._prev_thumb = None
        self._last_analyzed_thumb = None
        self._stable_since = None
        self._has_triggered_current_still = False

    @staticmethod
    def _to_thumb(frame_bgr: np.ndarray) -> np.ndarray:
        gray = cv2.cvtColor(frame_bgr, cv2.COLOR_BGR2GRAY)
        small = cv2.resize(gray, (64, 64), interpolation=cv2.INTER_AREA)
        return cv2.GaussianBlur(small, (3, 3), 0)

    def update(self, frame_bgr: np.ndarray, now: float | None = None) -> tuple[bool, str]:
        """
        輸入最新畫面，回傳 (是否應立即觸發辨識, 狀態描述)。
        """
        ts = time.monotonic() if now is None else now
        thumb = self._to_thumb(frame_bgr)

        if self._prev_thumb is None:
            self._prev_thumb = thumb
            self._stable_since = ts
            return False, "初始化監控中"

        frame_diff = float(np.mean(np.abs(thumb.astype(np.float32) - self._prev_thumb.astype(np.float32))))
        self._prev_thumb = thumb

        if frame_diff > self.motion_threshold:
            # 畫面正在變動（拖曳或消除動畫中）
            self._stable_since = None
            self._has_triggered_current_still = False
            return False, "偵測到畫面動畫中..."

        if self._stable_since is None:
            self._stable_since = ts
            return False, "等待畫面穩定..."

        if ts - self._stable_since < self.stable_seconds:
            return False, "等待畫面穩定..."

        if self._has_triggered_current_still:
            return False, "畫面穩定（已同步）"

        # 檢查與上次分析的畫面是否真的有實質差異
        if self._last_analyzed_thumb is not None:
            ref_diff = float(
                np.mean(np.abs(thumb.astype(np.float32) - self._last_analyzed_thumb.astype(np.float32)))
            )
            if ref_diff < self.change_from_last_threshold:
                self._has_triggered_current_still = True
                return False, "畫面無明顯變化"

        self._last_analyzed_thumb = thumb
        self._has_triggered_current_still = True
        return True, "畫面已穩定，觸發辨識"
