"""獨立輔助視窗主控台（整合擷取、穩定監控、辨識、求解與互動修正）。"""

from __future__ import annotations

import threading
import time
import tkinter as tk
from tkinter import messagebox, ttk

from src.capture.screen_capture import ScreenCapturer
from src.capture.stability import FrameStabilityDetector
from src.capture.window_tracker import find_window_by_title, list_visible_windows
from src.config.profile_store import load_profile, save_profile
from src.models import (
    BlockShape,
    BoardDetection,
    CalibrationProfile,
    ColorCalibration,
    Region,
    SolutionPlan,
)
from src.solver.search import BlockBlastSolver
from src.ui.board_canvas import BoardCanvas
from src.ui.hotkey_listener import GlobalHotkeyListener
from src.ui.region_selector import select_screen_region
from src.ui.tray_panel import TrayPanel
from src.vision.block_detector import BlockDetector
from src.vision.board_detector import BoardDetector
from src.vision.color_model import adaptive_calibrate_colors, auto_calibrate_colors

BG_ROOT = "#0b1120"
BG_PANEL = "#1e293b"
TEXT_PRIMARY = "#f8fafc"
TEXT_MUTED = "#94a3b8"


class AssistantMainWindow:
    """8×8 方塊消除獨立輔助視窗。"""

    def __init__(self) -> None:
        self.root = tk.Tk()
        self.root.title("8×8 方塊消除指引助手")
        self.root.configure(bg=BG_ROOT)
        self.root.resizable(False, False)

        # 核心引擎元件
        self._capturer = ScreenCapturer()
        self._stability = FrameStabilityDetector()
        self._board_detector = BoardDetector()
        self._block_detector = BlockDetector()
        self._solver = BlockBlastSolver()

        # 狀態資料
        self._profile: CalibrationProfile | None = load_profile()
        self._last_colors: ColorCalibration | None = (
            self._profile.colors if self._profile is not None else None
        )
        self._detection: BoardDetection | None = None
        self._tray_shapes: list[BlockShape | None] = [None, None, None]
        self._plan: SolutionPlan | None = None
        self._view_mode = 0

        # 執行緒與控制旗標
        self._detect_hz: float = self._profile.detect_hz if self._profile is not None else 5.0
        self._auto_enabled = tk.BooleanVar(value=False)
        self._topmost_var = tk.BooleanVar(value=True)
        self._window_var = tk.StringVar(value="（全螢幕固定座標）")
        self._freq_var = tk.DoubleVar(value=self._detect_hz)
        self._freq_save_after_id: str | None = None
        self._stop_event = threading.Event()
        self._busy_lock = threading.Lock()
        self._apply_stability_tuning()

        self._build_ui()
        self._apply_topmost()
        self._refresh_window_list()

        if self._profile is not None:
            if self._profile.relative_to_window and self._profile.window_title:
                self._window_var.set(self._profile.window_title)
            self._set_status("已載入校準設定，按 F8 手動辨識或開啟自動追蹤")
        else:
            self._set_status("請先點擊「框選校準」指定遊戲棋盤與下方三塊區域")

        # 啟動全域快捷鍵與背景自動監控執行緒
        self._hotkeys = GlobalHotkeyListener(
            on_manual_solve=lambda: self.root.after(0, self.trigger_manual_capture),
            on_toggle_auto=lambda: self.root.after(0, self._toggle_auto_from_hotkey),
        )
        self._hotkeys.start()

        self._monitor_thread = threading.Thread(target=self._auto_monitor_loop, daemon=True)
        self._monitor_thread.start()
        self.root.protocol("WM_DELETE_WINDOW", self._on_close)

    def _build_ui(self) -> None:
        # 1. 頂部來源與校準控制列
        top_bar = tk.Frame(self.root, bg=BG_PANEL, padx=10, pady=8)
        top_bar.pack(fill=tk.X, padx=8, pady=(8, 4))

        row1 = tk.Frame(top_bar, bg=BG_PANEL)
        row1.pack(fill=tk.X)

        tk.Label(
            row1, text="綁定視窗：", bg=BG_PANEL, fg=TEXT_MUTED,
            font=("Microsoft JhengHei UI", 9),
        ).pack(side=tk.LEFT)

        self._win_combo = ttk.Combobox(
            row1, textvariable=self._window_var, width=24, state="readonly",
        )
        self._win_combo.pack(side=tk.LEFT, padx=(2, 4))

        tk.Button(
            row1, text="↻", bg="#334155", fg=TEXT_PRIMARY, relief=tk.FLAT,
            width=3, command=self._refresh_window_list,
        ).pack(side=tk.LEFT)

        tk.Checkbutton(
            row1, text="置頂", variable=self._topmost_var,
            bg=BG_PANEL, fg=TEXT_PRIMARY, selectcolor="#0f172a",
            activebackground=BG_PANEL, activeforeground=TEXT_PRIMARY,
            font=("Microsoft JhengHei UI", 9),
            command=self._apply_topmost,
        ).pack(side=tk.RIGHT)

        row2 = tk.Frame(top_bar, bg=BG_PANEL)
        row2.pack(fill=tk.X, pady=(8, 0))

        tk.Button(
            row2, text="📐 框選校準", bg="#0284c7", fg="#ffffff", relief=tk.FLAT,
            padx=10, pady=4, font=("Microsoft JhengHei UI", 9, "bold"),
            command=self._start_calibration,
        ).pack(side=tk.LEFT)

        tk.Button(
            row2, text="🔍 立即計算 (F8)", bg="#16a34a", fg="#ffffff", relief=tk.FLAT,
            padx=10, pady=4, font=("Microsoft JhengHei UI", 9, "bold"),
            command=self.trigger_manual_capture,
        ).pack(side=tk.LEFT, padx=6)

        tk.Checkbutton(
            row2, text="自動追蹤 (F9)", variable=self._auto_enabled,
            bg=BG_PANEL, fg="#38bdf8", selectcolor="#0f172a",
            activebackground=BG_PANEL, activeforeground="#38bdf8",
            font=("Microsoft JhengHei UI", 9, "bold"),
            command=self._on_auto_toggled,
        ).pack(side=tk.RIGHT)

        row3 = tk.Frame(top_bar, bg=BG_PANEL)
        row3.pack(fill=tk.X, pady=(6, 0))

        tk.Label(
            row3, text="辨識頻率：", bg=BG_PANEL, fg=TEXT_MUTED,
            font=("Microsoft JhengHei UI", 9),
        ).pack(side=tk.LEFT)

        self._freq_scale = tk.Scale(
            row3,
            from_=0.5,
            to=10.0,
            resolution=0.5,
            orient=tk.HORIZONTAL,
            variable=self._freq_var,
            showvalue=False,
            bg=BG_PANEL,
            fg=TEXT_PRIMARY,
            troughcolor="#0f172a",
            activebackground="#38bdf8",
            highlightthickness=0,
            bd=0,
            length=155,
            command=self._on_freq_changed,
        )
        self._freq_scale.pack(side=tk.LEFT, padx=(4, 8), fill=tk.X, expand=True)

        self._freq_label = tk.Label(
            row3,
            text=self._format_freq_text(self._detect_hz),
            bg=BG_PANEL,
            fg="#38bdf8",
            width=15,
            anchor="e",
            font=("Microsoft JhengHei UI", 9, "bold"),
        )
        self._freq_label.pack(side=tk.RIGHT)

        # 2. 求解摘要與檢視模式切換
        summary_bar = tk.Frame(self.root, bg=BG_ROOT, padx=10, pady=4)
        summary_bar.pack(fill=tk.X)

        self._summary_label = tk.Label(
            summary_bar, text="尚未計算放置方案", bg=BG_ROOT, fg="#38bdf8",
            font=("Microsoft JhengHei UI", 10, "bold"),
        )
        self._summary_label.pack(anchor="w")

        mode_bar = tk.Frame(self.root, bg=BG_ROOT, padx=10, pady=2)
        mode_bar.pack(fill=tk.X)

        self._mode_buttons: list[tk.Button] = []
        for idx, label in enumerate(("總覽 1→2→3", "步驟 1", "步驟 2", "步驟 3")):
            btn = tk.Button(
                mode_bar, text=label, relief=tk.FLAT, padx=10, pady=3,
                font=("Microsoft JhengHei UI", 9, "bold"),
                command=lambda m=idx: self._set_view_mode(m),
            )
            btn.pack(side=tk.LEFT, expand=True, fill=tk.X, padx=2)
            self._mode_buttons.append(btn)
        self._update_mode_buttons()

        # 3. 互動式 8×8 棋盤畫布
        canvas_wrap = tk.Frame(self.root, bg=BG_ROOT, padx=8, pady=4)
        canvas_wrap.pack()
        self._board_canvas = BoardCanvas(
            canvas_wrap, cell_size=46, on_toggle_cell=self._on_toggle_board_cell
        )
        self._board_canvas.pack()

        tk.Label(
            self.root,
            text="💡 辨識若有誤差：直接點擊上方棋盤格翻轉，或點擊下方方塊修正即刻重算",
            bg=BG_ROOT, fg=TEXT_MUTED, font=("Microsoft JhengHei UI", 8),
        ).pack(pady=(0, 4))

        # 4. 下方三槽位面板
        self._tray_panel = TrayPanel(self.root, on_shape_edited=self._on_tray_shape_edited)
        self._tray_panel.pack(fill=tk.X, padx=8, pady=(2, 6))

        # 5. 底部狀態列
        self._status_var = tk.StringVar(value="就緒")
        tk.Label(
            self.root, textvariable=self._status_var, anchor="w",
            bg="#0f172a", fg=TEXT_MUTED, padx=10, pady=5,
            font=("Microsoft JhengHei UI", 8),
        ).pack(fill=tk.X, side=tk.BOTTOM)

    def _apply_topmost(self) -> None:
        self.root.attributes("-topmost", bool(self._topmost_var.get()))

    @staticmethod
    def _format_freq_text(hz: float) -> str:
        interval = 1.0 / max(0.5, hz)
        return f"{hz:.1f} Hz ({interval:.2f}s)"

    def _apply_stability_tuning(self) -> None:
        """依據辨識頻率同步調整畫面靜止判定時間，使高頻更即時、低頻更省資源。"""
        interval = 1.0 / max(0.5, self._detect_hz)
        self._stability.stable_seconds = max(0.15, min(0.40, interval * 1.8))

    def _on_freq_changed(self, value: str) -> None:
        try:
            hz = max(0.5, min(10.0, float(value)))
        except ValueError:
            return
        self._detect_hz = hz
        self._apply_stability_tuning()
        self._freq_label.configure(text=self._format_freq_text(hz))
        if self._profile is not None:
            self._profile.detect_hz = hz
            if self._freq_save_after_id is not None:
                self.root.after_cancel(self._freq_save_after_id)
            self._freq_save_after_id = self.root.after(400, self._save_profile_if_ready)

    def _save_profile_if_ready(self) -> None:
        self._freq_save_after_id = None
        if self._profile is not None:
            save_profile(self._profile)

    def _set_status(self, text: str) -> None:
        self._status_var.set(text)

    def _refresh_window_list(self) -> None:
        windows = list_visible_windows()
        titles = ["（全螢幕固定座標）"] + [
            w.title for w in windows if w.title != self.root.title()
        ]
        self._win_combo["values"] = titles
        if self._window_var.get() not in titles:
            self._window_var.set(titles[0])

    def _set_view_mode(self, mode: int) -> None:
        self._view_mode = mode
        self._update_mode_buttons()
        self._board_canvas.set_view_mode(mode)

    def _update_mode_buttons(self) -> None:
        for idx, btn in enumerate(self._mode_buttons):
            if idx == self._view_mode:
                btn.configure(bg="#0284c7", fg="#ffffff")
            else:
                btn.configure(bg="#1e293b", fg=TEXT_MUTED)

    def _on_auto_toggled(self) -> None:
        self._stability.reset()
        if self._auto_enabled.get():
            self._set_status("自動追蹤已開啟：等待遊戲畫面穩定後自動更新")
        else:
            self._set_status("自動追蹤已暫停（可按 F8 手動計算）")

    def _toggle_auto_from_hotkey(self) -> None:
        self._auto_enabled.set(not self._auto_enabled.get())
        self._on_auto_toggled()

    def _start_calibration(self) -> None:
        """兩步驟螢幕框選校準：1. 框選 8×8 棋盤  2. 框選下方三塊區。"""
        was_auto = self._auto_enabled.get()
        self._auto_enabled.set(False)
        self.root.withdraw()

        def _after_board(board_reg: Region | None) -> None:
            if board_reg is None:
                self.root.deiconify()
                self._auto_enabled.set(was_auto)
                self._set_status("已取消校準")
                return

            def _after_tray(tray_reg: Region | None) -> None:
                self.root.deiconify()
                if tray_reg is None:
                    self._auto_enabled.set(was_auto)
                    self._set_status("已取消校準")
                    return
                self._finalize_calibration(board_reg, tray_reg)

            select_screen_region(
                self.root,
                prompt_text="步驟 2/2：請框選「下方三個待放方塊」的完整區域",
                on_selected=_after_tray,
            )

        select_screen_region(
            self.root,
            prompt_text="步驟 1/2：請緊貼邊緣框選「8×8 棋盤」範圍",
            on_selected=_after_board,
        )

    def _finalize_calibration(self, abs_board: Region, abs_tray: Region) -> None:
        # 擷取當前畫面自動校準 LAB 背景與空格色
        board_img = self._capturer.capture_fused(abs_board, frames=3)
        tray_img = self._capturer.capture_fused(abs_tray, frames=3)
        colors = auto_calibrate_colors(board_img, tray_img)

        selected_title = self._window_var.get()
        win_info = None
        if selected_title and selected_title != "（全螢幕固定座標）":
            win_info = find_window_by_title(selected_title)

        if win_info is not None:
            profile = CalibrationProfile(
                window_title=win_info.title,
                relative_to_window=True,
                detect_hz=self._detect_hz,
                board_region=abs_board.offset(-win_info.region.left, -win_info.region.top),
                tray_region=abs_tray.offset(-win_info.region.left, -win_info.region.top),
                colors=colors,
            )
        else:
            profile = CalibrationProfile(
                window_title=None,
                relative_to_window=False,
                detect_hz=self._detect_hz,
                board_region=abs_board,
                tray_region=abs_tray,
                colors=colors,
            )

        self._profile = profile
        self._last_colors = colors
        save_profile(profile)
        self._stability.reset()
        self._set_status("校準完成並已儲存！正在進行首次辨識與計算...")
        self.trigger_manual_capture()

    def trigger_manual_capture(self) -> None:
        if self._profile is None:
            messagebox.showinfo("尚未校準", "請先點擊「框選校準」指定遊戲棋盤與下方三塊區域。")
            return
        threading.Thread(target=self._run_capture_and_solve, daemon=True).start()

    def _run_capture_and_solve(self) -> None:
        if not self._busy_lock.acquire(blocking=False):
            return
        try:
            profile = self._profile
            if profile is None:
                return
            self.root.after(0, lambda: self._set_status("擷取多幀並進行抗模糊辨識中..."))
            board_img, tray_img = self._capturer.capture_game_pair(profile, fused_frames=3)
            # 每幀動態適應遊戲主題色彩，不依賴首次校準寫死的背景色
            active_colors = adaptive_calibrate_colors(
                board_img,
                tray_img,
                prev_colors=self._last_colors or profile.colors,
            )
            self._last_colors = active_colors
            detection = self._board_detector.detect(board_img, active_colors)
            board_cell_px = board_img.shape[1] / 8.0
            tray_shapes = self._block_detector.detect_tray(
                tray_img, active_colors, board_cell_px=board_cell_px
            )
            plan = self._solver.solve(detection.to_bitboard(), tray_shapes)
            self.root.after(0, lambda: self._apply_results(detection, tray_shapes, plan))
        except Exception as exc:
            err_msg = f"辨識失敗：{exc}"
            self.root.after(0, lambda: self._set_status(err_msg))
        finally:
            self._busy_lock.release()

    def _auto_monitor_loop(self) -> None:
        while not self._stop_event.is_set():
            if not self._auto_enabled.get() or self._profile is None:
                self._stop_event.wait(0.15)
                continue
            try:
                board_reg, tray_reg = self._capturer.resolve_regions(self._profile)
                left = min(board_reg.left, tray_reg.left)
                top = min(board_reg.top, tray_reg.top)
                right = max(board_reg.left + board_reg.width, tray_reg.left + tray_reg.width)
                bottom = max(board_reg.top + board_reg.height, tray_reg.top + tray_reg.height)
                probe = self._capturer.capture_region(Region(left, top, right - left, bottom - top))
                should_trigger, status_msg = self._stability.update(probe)
                if should_trigger:
                    self._run_capture_and_solve()
                else:
                    self.root.after(0, lambda m=status_msg: self._set_status(f"自動追蹤：{m}"))
            except Exception:
                pass
            interval = 1.0 / max(0.5, self._detect_hz)
            self._stop_event.wait(interval)

    def _apply_results(
        self,
        detection: BoardDetection,
        tray_shapes: list[BlockShape | None],
        plan: SolutionPlan | None,
    ) -> None:
        self._detection = detection
        self._tray_shapes = tray_shapes
        self._plan = plan
        self._render_all()

    def _recompute_from_current_state(self) -> None:
        if self._detection is None:
            self._detection = BoardDetection.from_bitboard(0)
        self._plan = self._solver.solve(self._detection.to_bitboard(), self._tray_shapes)
        self._render_all()

    def _render_all(self) -> None:
        self._board_canvas.set_state(self._detection, self._plan, self._view_mode)
        self._tray_panel.update_tray(self._tray_shapes, self._plan)

        active_count = sum(1 for s in self._tray_shapes if s is not None and s.size > 0)
        if active_count == 0:
            self._summary_label.configure(text="未偵測到下方待放方塊（可點擊槽位手動設定）", fg="#facc15")
            self._set_status("等待新方塊出現或手動修正")
        elif self._plan is None:
            self._summary_label.configure(text="⚠️ 本回合無可行解（三塊無法全部放入）", fg="#f87171")
            self._set_status("若辨識有誤差，請點擊棋盤格或下方方塊修正")
        else:
            combo_tag = "🔥 維持 Combo" if self._plan.total_lines_cleared > 0 else "🛡️ 保命佈局"
            clear_tag = " ｜ 🌟 全清！" if self._plan.is_all_clear else ""
            self._summary_label.configure(
                text=(
                    f"{combo_tag} ｜ 預計消除 {self._plan.total_lines_cleared} 排"
                    f"{clear_tag} ｜ {self._plan.elapsed_ms:.0f} ms"
                ),
                fg="#4ade80" if self._plan.total_lines_cleared > 0 else "#38bdf8",
            )
            order_text = " → ".join(f"槽位{s.slot_index + 1}" for s in self._plan.steps)
            self._set_status(f"建議順序：{order_text}（可切換步驟 1/2/3 檢視消除細節）")

    def _on_toggle_board_cell(self, r: int, c: int) -> None:
        if self._detection is None:
            self._detection = BoardDetection.from_bitboard(0)
        self._detection.grid[r][c] = not self._detection.grid[r][c]
        self._detection.confidences[r][c] = 1.0
        self._recompute_from_current_state()

    def _on_tray_shape_edited(self, slot_index: int, new_shape: BlockShape | None) -> None:
        while len(self._tray_shapes) < 3:
            self._tray_shapes.append(None)
        self._tray_shapes[slot_index] = new_shape
        self._recompute_from_current_state()

    def _on_close(self) -> None:
        self._stop_event.set()
        self._hotkeys.stop()
        self.root.destroy()

    def run(self) -> None:
        self.root.mainloop()
