"""高速螢幕擷取與多幀融合（抗低畫質壓縮雜訊）。"""

from __future__ import annotations

import ctypes
import threading
import time

import cv2
import mss
import numpy as np

from src.models import CalibrationProfile, Region
from src.capture.window_tracker import find_window_by_title


def enable_dpi_awareness() -> None:
    """啟用 Windows Per-Monitor DPI Awareness，避免座標縮放錯位。"""
    try:
        ctypes.windll.shcore.SetProcessDpiAwareness(2)
    except Exception:
        try:
            ctypes.windll.user32.SetProcessDPIAware()
        except Exception:
            pass


class ScreenCapturer:
    """執行緒安全的 mss 螢幕擷取封裝。"""

    def __init__(self) -> None:
        self._local = threading.local()

    def _get_sct(self) -> mss.mss:
        sct = getattr(self._local, "sct", None)
        if sct is None:
            sct = mss.mss()
            self._local.sct = sct
        return sct

    def capture_region(self, region: Region) -> np.ndarray:
        """擷取指定螢幕區域，回傳 BGR 格式 numpy 陣列。"""
        sct = self._get_sct()
        raw = sct.grab(region.to_mss_dict())
        img = np.asarray(raw, dtype=np.uint8)
        return cv2.cvtColor(img, cv2.COLOR_BGRA2BGR)

    def capture_fused(self, region: Region, frames: int = 3, interval: float = 0.025) -> np.ndarray:
        """連續擷取多幀並取中位數融合，有效抑制串流壓縮噪點與閃爍。"""
        if frames <= 1:
            return self.capture_region(region)
        samples: list[np.ndarray] = []
        for idx in range(frames):
            samples.append(self.capture_region(region))
            if idx < frames - 1 and interval > 0:
                time.sleep(interval)
        stacked = np.stack(samples, axis=0)
        return np.median(stacked, axis=0).astype(np.uint8)

    def resolve_regions(self, profile: CalibrationProfile) -> tuple[Region, Region]:
        """依據校準設定計算當下絕對螢幕座標（支援綁定視窗自動跟隨）。"""
        if profile.relative_to_window and profile.window_title:
            win = find_window_by_title(profile.window_title)
            if win is not None:
                return (
                    profile.board_region.offset(win.region.left, win.region.top),
                    profile.tray_region.offset(win.region.left, win.region.top),
                )
        return profile.board_region, profile.tray_region

    def capture_game_pair(
        self,
        profile: CalibrationProfile,
        fused_frames: int = 3,
    ) -> tuple[np.ndarray, np.ndarray]:
        """同時擷取棋盤區與下方三塊區的融合影像。"""
        board_reg, tray_reg = self.resolve_regions(profile)
        # 計算聯集框一次擷取，確保棋盤與方塊區來自同一時間點
        left = min(board_reg.left, tray_reg.left)
        top = min(board_reg.top, tray_reg.top)
        right = max(board_reg.left + board_reg.width, tray_reg.left + tray_reg.width)
        bottom = max(board_reg.top + board_reg.height, tray_reg.top + tray_reg.height)
        union_reg = Region(left, top, right - left, bottom - top)

        full = self.capture_fused(union_reg, frames=fused_frames)

        bx, by = board_reg.left - left, board_reg.top - top
        tx, ty = tray_reg.left - left, tray_reg.top - top
        board_img = full[by:by + board_reg.height, bx:bx + board_reg.width].copy()
        tray_img = full[ty:ty + tray_reg.height, tx:tx + tray_reg.width].copy()
        return board_img, tray_img
