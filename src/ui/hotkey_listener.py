"""Windows 輕量全域快捷鍵監聽器（免系統管理員權限，支援 F8 / F9）。"""

from __future__ import annotations

import threading
import time
from typing import Callable

try:
    import win32api
    import win32con
except ImportError:  # pragma: no cover
    win32api = None
    win32con = None


class GlobalHotkeyListener:
    """背景監聽全域按鍵（邊緣觸發，避免長按連發）。"""

    def __init__(
        self,
        on_manual_solve: Callable[[], None],
        on_toggle_auto: Callable[[], None],
    ) -> None:
        self._on_manual_solve = on_manual_solve
        self._on_toggle_auto = on_toggle_auto
        self._stop_event = threading.Event()
        self._thread: threading.Thread | None = None

    def start(self) -> None:
        if win32api is None or win32con is None:
            return
        if self._thread is not None and self._thread.is_alive():
            return
        self._stop_event.clear()
        self._thread = threading.Thread(target=self._loop, daemon=True)
        self._thread.start()

    def stop(self) -> None:
        self._stop_event.set()

    def _loop(self) -> None:
        assert win32api is not None and win32con is not None
        prev_f8 = False
        prev_f9 = False
        while not self._stop_event.is_set():
            f8_down = bool(win32api.GetAsyncKeyState(win32con.VK_F8) & 0x8000)
            f9_down = bool(win32api.GetAsyncKeyState(win32con.VK_F9) & 0x8000)

            if f8_down and not prev_f8:
                self._on_manual_solve()
            if f9_down and not prev_f9:
                self._on_toggle_auto()

            prev_f8 = f8_down
            prev_f9 = f9_down
            time.sleep(0.05)
