"""Windows 視窗枚舉與位置追蹤（支援 scrcpy、手機投影與模擬器）。"""

from __future__ import annotations

from dataclasses import dataclass

from src.models import Region

try:
    import win32gui
except ImportError:  # pragma: no cover
    win32gui = None


@dataclass(frozen=True)
class WindowInfo:
    hwnd: int
    title: str
    region: Region


def list_visible_windows() -> list[WindowInfo]:
    """列出目前畫面上可見、非最小化且具標題的視窗。"""
    if win32gui is None:
        return []

    results: list[WindowInfo] = []

    def _enum_cb(hwnd: int, _extra: object) -> None:
        if not win32gui.IsWindowVisible(hwnd) or win32gui.IsIconic(hwnd):
            return
        title = win32gui.GetWindowText(hwnd).strip()
        if not title:
            return
        try:
            left, top, right, bottom = win32gui.GetWindowRect(hwnd)
        except Exception:
            return
        w, h = right - left, bottom - top
        if w < 120 or h < 120:
            return
        results.append(WindowInfo(hwnd=hwnd, title=title, region=Region(left, top, w, h)))

    win32gui.EnumWindows(_enum_cb, None)
    results.sort(key=lambda item: item.title.lower())
    return results


def find_window_by_title(title_keyword: str) -> WindowInfo | None:
    """依標題完整或子字串查找可見視窗。"""
    if not title_keyword:
        return None
    windows = list_visible_windows()
    keyword_lower = title_keyword.lower()
    # 優先精準匹配
    for win in windows:
        if win.title.lower() == keyword_lower:
            return win
    # 次優先子字串匹配
    for win in windows:
        if keyword_lower in win.title.lower():
            return win
    return None
