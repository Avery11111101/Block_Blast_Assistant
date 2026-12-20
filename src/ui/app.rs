//! 獨立輔助視窗主控台（整合擷取、穩定監控、跨主題辨識、求解與互動修正）。

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use egui::{Color32, Rounding, Stroke, Vec2};

use crate::automation::drag_debug::{
    append_drag_session, export_human_readable_report, format_human_readable_report,
    load_recent_drag_sessions, update_session_tag, DragSessionDebugRecord,
};
use crate::automation::hold_calibrator::{spawn_hold_anchor_calibration, HoldCalibEvent};
use crate::automation::manual_trainer::{
    pick_training_target, spawn_manual_drag_watcher, summarize_training_samples, ManualDragSample,
    ManualTrainEvent, ManualTrainingTarget,
};
use crate::automation::mouse_drag::{execute_plan_drag_with_tracking, AutoDragConfig};
use crate::automation::visual_servo::{
    spawn_visual_auto_calibration, CalibrationTarget, VisualCalibEvent, VisualTrackOverlay,
};
#[cfg(target_os = "macos")]
use crate::capture::mac_permissions::{
    open_accessibility_settings, open_screen_recording_settings, request_accessibility_permission,
    request_screen_recording_permission,
};
use crate::capture::mac_permissions::{check_mac_permissions, MacPermissionStatus};
use crate::capture::screen_capture::ScreenCapturer;
use crate::capture::stability::FrameStabilityDetector;
use crate::capture::window_tracker::{find_window_by_title, list_visible_windows};
use crate::config::profile_store::{load_profile, save_profile};
use crate::models::{
    BlockShape, BoardDetection, CalibrationProfile, ColorCalibration, DragMode, Region,
    SolutionPlan,
};
use crate::solver::search::BlockBlastSolver;
use crate::ui::board_canvas::draw_board_canvas;
use crate::ui::drag_debug_panel::{
    DragDebugAction, HoldCalibView, ManualTrainingView, VisualCalibView,
};
use crate::ui::settings_window::{
    show_settings_viewport, SettingsAction, SettingsSnapshot, SettingsState, SettingsTab,
};
use crate::ui::fonts::configure_chinese_fonts;
use crate::ui::hotkey_listener::{start_hotkey_listener, HotkeyEvent};
use crate::ui::mac_overlay::{show_mac_overlay_viewport, MacOverlayCalibration};
#[cfg(target_os = "macos")]
use crate::ui::mac_permission_gate::{draw_mac_permission_gate, MacPermissionAction};
use crate::ui::tray_panel::{draw_shape_editor_window, draw_tray_panel, ShapeEditorState};
use crate::vision::block_detector::BlockDetector;
use crate::vision::board_detector::BoardDetector;
use crate::vision::color_model::{adaptive_calibrate_colors, auto_calibrate_colors};

const APP_TITLE: &str = "8×8 方塊消除指引助手";
const FULLSCREEN_LABEL: &str = "（全螢幕固定座標）";

const BG_ROOT: Color32 = Color32::from_rgb(11, 17, 32);
const BG_PANEL: Color32 = Color32::from_rgb(30, 41, 59);
const TEXT_PRIMARY: Color32 = Color32::from_rgb(226, 232, 240);
const TEXT_MUTED: Color32 = Color32::from_rgb(148, 163, 184);

#[derive(Debug, Clone)]
struct SharedRuntime {
    profile: Option<CalibrationProfile>,
    last_colors: Option<ColorCalibration>,
    auto_enabled: bool,
    detect_hz: f32,
    recalc_interval_sec: f32,
    reset_stability: bool,
    last_solve_at: Option<Instant>,
}

enum UiMessage {
    Status(String),
    SolveResult {
        detection: BoardDetection,
        tray_shapes: [Option<BlockShape>; 3],
        plan: Option<SolutionPlan>,
    },
    CalibrationDone {
        profile: Option<CalibrationProfile>,
        restore_auto: bool,
    },
    AutoDragDone {
        completed: usize,
        total: usize,
        error: Option<String>,
        debug_record: Option<DragSessionDebugRecord>,
        updated_config: Option<AutoDragConfig>,
    },
    TrackOverlay(Option<VisualTrackOverlay>),
    #[allow(dead_code)]
    ManualTrainEvent(ManualTrainEvent),
    #[allow(dead_code)]
    VisualCalibEvent(VisualCalibEvent),
    #[allow(dead_code)]
    HoldCalibEvent(HoldCalibEvent),
}

/// 8×8 方塊消除獨立輔助視窗應用程式。
pub struct AssistantApp {
    solver: BlockBlastSolver,

    // UI 狀態
    profile: Option<CalibrationProfile>,
    detection: Option<BoardDetection>,
    tray_shapes: [Option<BlockShape>; 3],
    plan: Option<SolutionPlan>,
    view_mode: usize,
    topmost: bool,
    auto_enabled: bool,
    detect_hz: f32,
    auto_interval_sec: f32,
    recalc_interval_sec: f32,
    auto_play_enabled: bool,
    drag_hold_ms: u64,
    drag_duration_ms: u64,
    drag_offset_cells_y: f32,
    drag_gain_x: f32,
    drag_gain_y: f32,
    drag_mode: DragMode,
    drag_debug_enabled: bool,
    drag_pre_focus_click: bool,
    drag_sessions: Vec<DragSessionDebugRecord>,
    #[allow(dead_code)]
    last_export_path: Option<String>,
    #[allow(dead_code)]
    visual_calib_active: bool,
    #[allow(dead_code)]
    visual_calib_completed: usize,
    #[allow(dead_code)]
    visual_calib_total: usize,
    #[allow(dead_code)]
    visual_calib_target: Option<CalibrationTarget>,
    #[allow(dead_code)]
    visual_calib_phase: Option<String>,
    #[allow(dead_code)]
    visual_calib_last_error: Option<String>,
    #[allow(dead_code)]
    visual_calib_cancel: Arc<AtomicBool>,
    hold_calib_active: bool,
    hold_calib_stop_index: usize,
    hold_calib_shape_name: Option<String>,
    hold_calib_anchor_cell: Option<(i32, i32)>,
    hold_calib_samples_count: usize,
    hold_calib_progress: f32,
    hold_calib_message: Option<String>,
    hold_calib_cancel: Arc<AtomicBool>,
    live_track: Option<VisualTrackOverlay>,
    #[allow(dead_code)]
    manual_training_active: bool,
    #[allow(dead_code)]
    manual_training_target_count: usize,
    #[allow(dead_code)]
    manual_training_samples: Vec<ManualDragSample>,
    #[allow(dead_code)]
    manual_training_target: Option<ManualTrainingTarget>,
    #[allow(dead_code)]
    manual_training_hint: Option<String>,
    #[allow(dead_code)]
    manual_training_cancel: Arc<AtomicBool>,
    selected_window: String,
    window_titles: Vec<String>,
    status_text: String,
    calibrating: bool,
    pending_mac_overlay: Option<(Instant, bool)>,
    mac_overlay: Option<MacOverlayCalibration>,
    mac_permissions: MacPermissionStatus,
    #[allow(dead_code)]
    services_started: bool,
    #[cfg(target_os = "macos")]
    mac_last_perm_check: Instant,
    #[cfg(target_os = "macos")]
    mac_initial_prompt_done: bool,
    #[cfg(target_os = "macos")]
    mac_perm_note: Option<String>,
    #[cfg(target_os = "macos")]
    mac_topmost_synced: bool,
    editor: Option<ShapeEditorState>,
    pending_profile_save_at: Option<Instant>,
    settings_open: bool,
    settings_tab: SettingsTab,
    pending_first_time_auto_calib: bool,
    calib_feedback_banner: Option<String>,

    // 背景執行緒通訊
    shared: Arc<Mutex<SharedRuntime>>,
    busy: Arc<AtomicBool>,
    auto_play_running: Arc<AtomicBool>,
    auto_play_abort: Arc<AtomicBool>,
    stop_flag: Arc<AtomicBool>,
    ui_tx: Sender<UiMessage>,
    ui_rx: Receiver<UiMessage>,
    #[allow(dead_code)]
    hotkey_tx: Sender<HotkeyEvent>,
    hotkey_rx: Receiver<HotkeyEvent>,
}

impl AssistantApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        configure_chinese_fonts(&cc.egui_ctx);

        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = BG_ROOT;
        visuals.window_fill = BG_PANEL;
        // 強制鎖定深色主題，避免 macOS/系統淺色模式下覆寫預設文字與控制項配色
        cc.egui_ctx.set_theme(egui::Theme::Dark);
        cc.egui_ctx.set_visuals_of(egui::Theme::Dark, visuals);

        let profile = load_profile(None);
        let pending_first_time_auto_calib = profile.is_none();
        let detect_hz = profile.as_ref().map_or(5.0, |p| p.detect_hz);
        let auto_interval_sec = (1.0 / detect_hz.max(0.5)).clamp(0.1, 2.0);
        let recalc_interval_sec = profile
            .as_ref()
            .map_or(3.0, |p| p.recalc_interval_sec)
            .clamp(0.0, 15.0);
        let drag_hold_ms = profile
            .as_ref()
            .map_or(160, |p| p.drag_hold_ms)
            .clamp(40, 500);
        let drag_duration_ms = profile
            .as_ref()
            .map_or(260, |p| p.drag_duration_ms)
            .clamp(80, 800);
        let drag_offset_cells_y = profile
            .as_ref()
            .map_or(-2.0, |p| p.drag_offset_cells_y)
            .clamp(-4.0, 1.5);
        let drag_gain_x = profile
            .as_ref()
            .map_or(1.45, |p| p.drag_gain_x)
            .clamp(0.8, 2.2);
        let drag_gain_y = profile
            .as_ref()
            .map_or(1.45, |p| p.drag_gain_y)
            .clamp(0.8, 2.2);
        let drag_mode = profile.as_ref().map_or_else(DragMode::default, |p| p.drag_mode);
        let last_colors = profile.as_ref().map(|p| p.colors);
        let selected_window = profile
            .as_ref()
            .filter(|p| p.relative_to_window)
            .and_then(|p| p.window_title.clone())
            .unwrap_or_else(|| FULLSCREEN_LABEL.to_string());

        let mac_permissions = check_mac_permissions();
        let permissions_ready = mac_permissions.all_granted();

        let status_text = if !permissions_ready {
            "請先完成 macOS 權限授權，授權後將自動啟用功能".to_string()
        } else if profile.is_some() {
            "已載入校準設定，按 F8 手動辨識或開啟自動追蹤".to_string()
        } else {
            "請先點擊「框選校準」指定遊戲棋盤與下方三塊區域".to_string()
        };

        let shared = Arc::new(Mutex::new(SharedRuntime {
            profile: profile.clone(),
            last_colors,
            auto_enabled: false,
            detect_hz,
            recalc_interval_sec,
            reset_stability: false,
            last_solve_at: None,
        }));
        let busy = Arc::new(AtomicBool::new(false));
        let auto_play_running = Arc::new(AtomicBool::new(false));
        let auto_play_abort = Arc::new(AtomicBool::new(false));
        let stop_flag = Arc::new(AtomicBool::new(false));

        let (ui_tx, ui_rx) = mpsc::channel();
        let (hotkey_tx, hotkey_rx) = mpsc::channel();

        if permissions_ready {
            start_hotkey_listener(hotkey_tx.clone(), Arc::clone(&stop_flag), cc.egui_ctx.clone());
            spawn_auto_monitor(
                Arc::clone(&shared),
                Arc::clone(&busy),
                Arc::clone(&auto_play_running),
                Arc::clone(&stop_flag),
                ui_tx.clone(),
                cc.egui_ctx.clone(),
            );
        }

        let mut app = Self {
            solver: BlockBlastSolver::default(),
            profile,
            detection: None,
            tray_shapes: [None, None, None],
            plan: None,
            view_mode: 0,
            topmost: true,
            auto_enabled: false,
            detect_hz,
            auto_interval_sec,
            recalc_interval_sec,
            auto_play_enabled: false,
            drag_hold_ms,
            drag_duration_ms,
            drag_offset_cells_y,
            drag_gain_x,
            drag_gain_y,
            drag_mode,
            drag_debug_enabled: true,
            drag_pre_focus_click: true,
            drag_sessions: load_recent_drag_sessions(12, None),
            last_export_path: None,
            visual_calib_active: false,
            visual_calib_completed: 0,
            visual_calib_total: 2,
            visual_calib_target: None,
            visual_calib_phase: None,
            visual_calib_last_error: None,
            visual_calib_cancel: Arc::new(AtomicBool::new(false)),
            hold_calib_active: false,
            hold_calib_stop_index: 0,
            hold_calib_shape_name: None,
            hold_calib_anchor_cell: None,
            hold_calib_samples_count: 0,
            hold_calib_progress: 0.0,
            hold_calib_message: None,
            hold_calib_cancel: Arc::new(AtomicBool::new(false)),
            live_track: None,
            manual_training_active: false,
            manual_training_target_count: 3,
            manual_training_samples: Vec::new(),
            manual_training_target: None,
            manual_training_hint: None,
            manual_training_cancel: Arc::new(AtomicBool::new(false)),
            selected_window,
            window_titles: Vec::new(),
            status_text,
            calibrating: false,
            pending_mac_overlay: None,
            mac_overlay: None,
            mac_permissions,
            services_started: permissions_ready,
            #[cfg(target_os = "macos")]
            mac_last_perm_check: Instant::now(),
            #[cfg(target_os = "macos")]
            mac_initial_prompt_done: false,
            #[cfg(target_os = "macos")]
            mac_perm_note: None,
            #[cfg(target_os = "macos")]
            mac_topmost_synced: false,
            editor: None,
            pending_profile_save_at: None,
            settings_open: false,
            settings_tab: SettingsTab::Calibration,
            pending_first_time_auto_calib,
            calib_feedback_banner: None,
            shared,
            busy,
            auto_play_running,
            auto_play_abort,
            stop_flag,
            ui_tx,
            ui_rx,
            hotkey_tx,
            hotkey_rx,
        };
        if permissions_ready {
            app.refresh_window_list();
        }
        app
    }

    #[cfg(target_os = "macos")]
    fn ensure_services_started(&mut self, ctx: &egui::Context) {
        if self.services_started {
            return;
        }
        start_hotkey_listener(
            self.hotkey_tx.clone(),
            Arc::clone(&self.stop_flag),
            ctx.clone(),
        );
        spawn_auto_monitor(
            Arc::clone(&self.shared),
            Arc::clone(&self.busy),
            Arc::clone(&self.auto_play_running),
            Arc::clone(&self.stop_flag),
            self.ui_tx.clone(),
            ctx.clone(),
        );
        self.refresh_window_list();
        self.services_started = true;
        self.status_text = if self.profile.is_some() {
            "已取得系統權限並載入校準設定，按 F8 手動辨識或開啟自動追蹤".to_string()
        } else {
            "已取得系統權限！請點擊「框選校準」指定遊戲棋盤與下方三塊區域".to_string()
        };
    }

    fn refresh_window_list(&mut self) {
        let windows = list_visible_windows();
        let mut titles = vec![FULLSCREEN_LABEL.to_string()];
        for w in windows {
            if w.title != APP_TITLE {
                titles.push(w.title);
            }
        }
        if !titles.contains(&self.selected_window) {
            self.selected_window = FULLSCREEN_LABEL.to_string();
        }
        self.window_titles = titles;
    }

    fn sync_shared(&self, reset_stability: bool) {
        if let Ok(mut guard) = self.shared.lock() {
            guard.profile = self.profile.clone();
            guard.auto_enabled = self.auto_enabled;
            guard.detect_hz = self.detect_hz;
            guard.recalc_interval_sec = self.recalc_interval_sec;
            if reset_stability {
                guard.reset_stability = true;
            }
        }
    }

    fn toggle_auto(&mut self) {
        self.auto_enabled = !self.auto_enabled;
        self.sync_shared(true);
        if self.auto_enabled {
            self.status_text = "自動追蹤已開啟：等待遊戲畫面穩定後自動更新".to_string();
        } else {
            self.status_text = "自動追蹤已暫停（可按 F8 手動計算）".to_string();
        }
    }

    fn trigger_manual_capture(&mut self, ctx: &egui::Context) {
        if self.profile.is_none() {
            self.status_text = "尚未校準：請先點擊「框選校準」指定棋盤與下方三塊區域".to_string();
            return;
        }
        let shared = Arc::clone(&self.shared);
        let busy = Arc::clone(&self.busy);
        let tx = self.ui_tx.clone();
        let repaint_ctx = ctx.clone();

        thread::spawn(move || {
            run_capture_and_solve(&shared, &busy, &tx, &repaint_ctx);
        });
    }

    fn start_calibration(&mut self, ctx: &egui::Context) {
        if self.calibrating {
            return;
        }
        self.calibrating = true;
        let was_auto = self.auto_enabled;
        self.auto_enabled = false;
        self.sync_shared(true);
        self.status_text = "請在螢幕上拖曳框選 8×8 棋盤與下方三塊區...".to_string();

        // 暫時最小化輔助視窗避免遮擋遊戲畫面
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));

        #[cfg(any(target_os = "macos", windows))]
        {
            self.pending_mac_overlay =
                Some((Instant::now() + Duration::from_millis(260), was_auto));
            ctx.request_repaint_after(Duration::from_millis(270));
            return;
        }

        #[cfg(not(any(windows, target_os = "macos")))]
        {
            let _ = self.ui_tx.send(UiMessage::CalibrationDone {
                profile: None,
                restore_auto: was_auto,
            });
        }
    }

    fn trigger_auto_drag(&mut self, ctx: &egui::Context, single_step_only: bool) {
        let Some(ref profile) = self.profile else {
            self.status_text = "尚未校準：請先框選棋盤與下方三塊區域".to_string();
            return;
        };
        let Some(ref plan) = self.plan else {
            self.status_text = "目前無可行解可執行拖曳".to_string();
            return;
        };
        if plan.steps.is_empty() {
            return;
        }
        if self
            .auto_play_running
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return;
        }

        self.auto_play_abort.store(false, Ordering::Relaxed);
        let profile = profile.clone();
        let plan = plan.clone();
        let mut config = AutoDragConfig {
            hold_ms: self.drag_hold_ms,
            duration_ms: self.drag_duration_ms,
            offset_cells_y: self.drag_offset_cells_y,
            gain_x: self.drag_gain_x,
            gain_y: self.drag_gain_y,
            mode: self.drag_mode,
            ..AutoDragConfig::default()
        };
        config.pre_focus_click = self.drag_pre_focus_click;
        let debug_enabled = self.drag_debug_enabled;
        let running = Arc::clone(&self.auto_play_running);
        let abort = Arc::clone(&self.auto_play_abort);
        let tx = self.ui_tx.clone();
        let repaint_ctx = ctx.clone();

        let planned_n = if single_step_only {
            1
        } else {
            plan.steps.len()
        };
        self.status_text = format!(
            "自動拖曳中（共 {} 步，按 Esc 可立即停止）...",
            planned_n
        );

        thread::spawn(move || {
            let capturer = ScreenCapturer::new();
            let (board_reg, tray_reg) = capturer.resolve_regions(&profile);
            let track_tx = tx.clone();
            let track_ctx = repaint_ctx.clone();
            let res = execute_plan_drag_with_tracking(
                &profile,
                board_reg,
                tray_reg,
                &plan,
                config,
                single_step_only,
                debug_enabled,
                &abort,
                move |ov| {
                    let _ = track_tx.send(UiMessage::TrackOverlay(Some(ov)));
                    track_ctx.request_repaint();
                },
            );
            running.store(false, Ordering::Release);
            let _ = tx.send(UiMessage::TrackOverlay(None));
            let msg = match res {
                Ok((record, updated_config)) => UiMessage::AutoDragDone {
                    completed: record.completed_steps,
                    total: record.total_planned_steps,
                    error: record.error.clone(),
                    debug_record: if debug_enabled { Some(record) } else { None },
                    updated_config,
                },
                Err(err) => UiMessage::AutoDragDone {
                    completed: 0,
                    total: planned_n,
                    error: Some(err),
                    debug_record: None,
                    updated_config: None,
                },
            };
            let _ = tx.send(msg);
            repaint_ctx.request_repaint();
        });
    }

    fn start_manual_training(&mut self, ctx: &egui::Context) {
        self.manual_training_cancel.store(true, Ordering::Release);
        self.manual_training_active = true;
        self.manual_training_samples.clear();
        self.manual_training_target = None;
        self.manual_training_hint =
            Some("請直接用滑鼠把指定槽位方塊拖到棋盤粉紅「目標」格後放開".to_string());
        self.arm_next_manual_training_step(ctx);
    }

    fn arm_next_manual_training_step(&mut self, ctx: &egui::Context) {
        let (Some(profile), Some(detection)) = (self.profile.clone(), self.detection.clone()) else {
            self.cancel_manual_training("缺少校準設定或棋盤辨識結果，無法進行訓練");
            return;
        };

        let capturer = ScreenCapturer::new();
        let (board_reg, tray_reg) = capturer.resolve_regions(&profile);
        let preferred = self.manual_training_samples.last().map(|s| s.slot_index);
        let Some(target) = pick_training_target(
            &detection,
            &self.tray_shapes,
            board_reg,
            tray_reg,
            preferred,
        ) else {
            self.manual_training_target = None;
            self.manual_training_hint =
                Some("目前槽位無可用方塊，請按 F8 或等待新方塊出現後自動接續".to_string());
            return;
        };

        self.status_text = format!(
            "🎓 訓練 {}/{}：請將槽位 {} ({}) 拖到棋盤 ({}, {})",
            self.manual_training_samples.len() + 1,
            self.manual_training_target_count,
            target.slot_index + 1,
            target.shape.name,
            target.target_row + 1,
            target.target_col + 1
        );
        self.manual_training_target = Some(target.clone());

        let cancel = Arc::new(AtomicBool::new(false));
        self.manual_training_cancel = Arc::clone(&cancel);
        let tx = self.ui_tx.clone();
        let repaint_ctx = ctx.clone();

        spawn_manual_drag_watcher(
            profile,
            target,
            detection,
            cancel,
            Box::new(move |event| {
                let _ = tx.send(UiMessage::ManualTrainEvent(event));
                repaint_ctx.request_repaint();
            }),
        );
    }

    fn cancel_manual_training(&mut self, msg: &str) {
        self.manual_training_cancel.store(true, Ordering::Release);
        self.manual_training_active = false;
        self.manual_training_target = None;
        self.manual_training_hint = None;
        self.status_text = msg.to_string();
    }

    fn finish_manual_training(&mut self) {
        self.manual_training_cancel.store(true, Ordering::Release);
        self.manual_training_active = false;
        self.manual_training_target = None;

        let cur_cfg = AutoDragConfig {
            hold_ms: self.drag_hold_ms,
            duration_ms: self.drag_duration_ms,
            offset_cells_y: self.drag_offset_cells_y,
            gain_x: self.drag_gain_x,
            gain_y: self.drag_gain_y,
            pre_focus_click: self.drag_pre_focus_click,
            mode: self.drag_mode,
            ..AutoDragConfig::default()
        };
        if let Some((next, summary)) =
            summarize_training_samples(&self.manual_training_samples, cur_cfg)
        {
            self.drag_hold_ms = next.hold_ms;
            self.drag_duration_ms = next.duration_ms;
            self.drag_offset_cells_y = next.offset_cells_y;
            self.drag_gain_x = next.gain_x;
            self.drag_gain_y = next.gain_y;
            if let Some(ref mut p) = self.profile {
                p.drag_hold_ms = next.hold_ms;
                p.drag_duration_ms = next.duration_ms;
                p.drag_offset_cells_y = next.offset_cells_y;
                p.drag_gain_x = next.gain_x;
                p.drag_gain_y = next.gain_y;
                self.pending_profile_save_at = Some(Instant::now() + Duration::from_millis(150));
            }
            self.manual_training_hint = None;
            self.status_text = summary;
        } else {
            self.status_text = "尚無有效訓練樣本".to_string();
        }
    }

    fn start_visual_calibration(&mut self, ctx: &egui::Context) {
        let Some(profile_clone) = self.profile.clone() else {
            self.status_text = "缺少校準設定，無法啟動視覺自動校正".to_string();
            return;
        };
        if self.manual_training_active {
            self.cancel_manual_training("切換至視覺自動校正");
        }
        self.visual_calib_cancel.store(true, Ordering::Release);
        let cancel = Arc::new(AtomicBool::new(false));
        self.visual_calib_cancel = Arc::clone(&cancel);
        self.visual_calib_active = true;
        self.visual_calib_completed = 0;
        self.visual_calib_total = 2;
        self.visual_calib_target = None;
        self.visual_calib_phase = Some("正在啟動視覺閉迴路校正...".to_string());
        self.visual_calib_last_error = None;
        self.status_text = "視覺自動校正中（共 2 塊不同象限，按 Esc 可取消）...".to_string();

        let capturer = ScreenCapturer::new();
        let (board_region, tray_region) = capturer.resolve_regions(&profile_clone);
        let base_config = AutoDragConfig {
            hold_ms: self.drag_hold_ms,
            duration_ms: self.drag_duration_ms,
            offset_cells_y: self.drag_offset_cells_y,
            gain_x: self.drag_gain_x,
            gain_y: self.drag_gain_y,
            pre_focus_click: self.drag_pre_focus_click,
            mode: DragMode::VisualClosedLoop,
            ..AutoDragConfig::default()
        };
        let (vtx, vrx) = mpsc::channel();
        let ui_tx = self.ui_tx.clone();
        let repaint_ctx = ctx.clone();

        spawn_visual_auto_calibration(
            profile_clone,
            board_region,
            tray_region,
            base_config,
            cancel,
            vtx,
        );

        thread::spawn(move || {
            while let Ok(ev) = vrx.recv() {
                let done = matches!(
                    ev,
                    VisualCalibEvent::Completed { .. } | VisualCalibEvent::Failed { .. }
                );
                let _ = ui_tx.send(UiMessage::VisualCalibEvent(ev));
                repaint_ctx.request_repaint();
                if done {
                    break;
                }
            }
        });
    }

    fn cancel_visual_calibration(&mut self, msg: &str) {
        self.visual_calib_cancel.store(true, Ordering::Release);
        self.visual_calib_active = false;
        self.visual_calib_target = None;
        self.visual_calib_phase = None;
        self.status_text = msg.to_string();
    }

    fn start_hold_calibration(&mut self, ctx: &egui::Context) {
        let Some(profile_clone) = self.profile.clone() else {
            self.status_text = "請先完成「框選校準」後再進行按住不放校正".to_string();
            return;
        };
        if self.manual_training_active {
            self.cancel_manual_training("已切換為按住不放校正");
        }
        if self.visual_calib_active {
            self.cancel_visual_calibration("已切換為按住不放校正");
        }
        self.auto_play_abort.store(true, Ordering::Relaxed);
        self.hold_calib_cancel = Arc::new(AtomicBool::new(false));
        self.hold_calib_active = true;
        self.hold_calib_stop_index = 0;
        self.hold_calib_shape_name = None;
        self.hold_calib_anchor_cell = None;
        self.hold_calib_samples_count = 0;
        self.hold_calib_progress = 0.0;
        self.hold_calib_message = Some("請在下方槽位按住任一方塊（全程不要放開）".to_string());
        self.status_text = "⚓ 已啟動按住不放校正：請先在下方槽位按住任一方塊".to_string();

        let capturer = ScreenCapturer::new();
        let (board_region, tray_region) = capturer.resolve_regions(&profile_clone);
        let base_config = AutoDragConfig {
            hold_ms: self.drag_hold_ms,
            duration_ms: self.drag_duration_ms,
            offset_cells_y: self.drag_offset_cells_y,
            gain_x: self.drag_gain_x,
            gain_y: self.drag_gain_y,
            pre_focus_click: self.drag_pre_focus_click,
            mode: self.drag_mode,
            ..AutoDragConfig::default()
        };
        let tray_shapes = self.tray_shapes.clone();
        let cancel = Arc::clone(&self.hold_calib_cancel);
        let (ev_tx, ev_rx) = mpsc::channel();
        spawn_hold_anchor_calibration(
            profile_clone,
            board_region,
            tray_region,
            tray_shapes,
            base_config,
            cancel,
            ev_tx,
        );

        let ui_tx = self.ui_tx.clone();
        let repaint_ctx = ctx.clone();
        thread::spawn(move || {
            while let Ok(ev) = ev_rx.recv() {
                let done = matches!(
                    ev,
                    HoldCalibEvent::Completed { .. } | HoldCalibEvent::Failed { .. }
                );
                let _ = ui_tx.send(UiMessage::HoldCalibEvent(ev));
                repaint_ctx.request_repaint();
                if done {
                    break;
                }
            }
        });
    }

    fn cancel_hold_calibration(&mut self, msg: &str) {
        self.hold_calib_cancel.store(true, Ordering::Release);
        self.hold_calib_active = false;
        self.hold_calib_progress = 0.0;
        self.hold_calib_message = None;
        self.live_track = None;
        self.status_text = msg.to_string();
    }

    fn recompute_from_current_state(&mut self) {
        let det = self
            .detection
            .get_or_insert_with(BoardDetection::empty);
        self.plan = self.solver.solve(det.to_bitboard(), &self.tray_shapes);
        self.update_status_from_plan();
    }

    fn update_status_from_plan(&mut self) {
        let active_count = self
            .tray_shapes
            .iter()
            .filter(|s| s.as_ref().is_some_and(|x| x.size() > 0))
            .count();
        if active_count == 0 {
            self.status_text = "等待新方塊出現或點擊下方槽位手動修正".to_string();
        } else if let Some(ref plan) = self.plan {
            let order: Vec<String> = plan
                .steps
                .iter()
                .map(|s| format!("槽位{}", s.slot_index + 1))
                .collect();
            self.status_text = format!(
                "建議順序：{}（可切換步驟 1/2/3 檢視消除細節）",
                order.join(" → ")
            );
        } else {
            self.status_text = "若辨識有誤差，請點擊棋盤格或下方方塊修正".to_string();
        }
    }

    fn poll_events(&mut self, ctx: &egui::Context) {
        while let Ok(ev) = self.hotkey_rx.try_recv() {
            match ev {
                HotkeyEvent::ManualSolve => self.trigger_manual_capture(ctx),
                HotkeyEvent::ToggleAuto => self.toggle_auto(),
                HotkeyEvent::EmergencyStop => {
                    self.auto_play_abort.store(true, Ordering::Relaxed);
                    self.visual_calib_cancel.store(true, Ordering::Relaxed);
                    self.hold_calib_cancel.store(true, Ordering::Relaxed);
                    if self.hold_calib_active {
                        self.hold_calib_active = false;
                        self.hold_calib_progress = 0.0;
                        self.hold_calib_message = None;
                        self.live_track = None;
                        self.status_text = "已透過 Esc 取消按住不放校正".to_string();
                    } else if self.visual_calib_active {
                        self.visual_calib_active = false;
                        self.visual_calib_target = None;
                        self.visual_calib_phase = None;
                        self.status_text = "已透過 Esc 取消視覺自動校正".to_string();
                    } else if self.auto_play_enabled {
                        self.auto_play_enabled = false;
                        self.status_text = "已透過 Esc 緊急停止自動拖曳".to_string();
                    }
                }
            }
        }

        while let Ok(msg) = self.ui_rx.try_recv() {
            match msg {
                UiMessage::Status(s) => self.status_text = s,
                UiMessage::SolveResult {
                    detection,
                    tray_shapes,
                    plan,
                } => {
                    let has_plan = plan.as_ref().is_some_and(|p| !p.steps.is_empty());
                    let has_tray_blocks = tray_shapes
                        .iter()
                        .any(|s| s.as_ref().is_some_and(|x| x.size() > 0));
                    self.detection = Some(detection);
                    self.tray_shapes = tray_shapes;
                    self.plan = plan;
                    self.update_status_from_plan();
                    if self.pending_first_time_auto_calib
                        && has_tray_blocks
                        && self.profile.is_some()
                        && !self.manual_training_active
                        && !self.visual_calib_active
                        && !self.hold_calib_active
                        && !self.auto_play_running.load(Ordering::Acquire)
                    {
                        self.pending_first_time_auto_calib = false;
                        self.status_text =
                            "首次使用已自動開啟「視覺自動校正」…".to_string();
                        self.start_visual_calibration(ctx);
                    } else if self.manual_training_active && self.manual_training_target.is_none() {
                        self.arm_next_manual_training_step(ctx);
                    } else if self.auto_play_enabled
                        && has_plan
                        && !self.manual_training_active
                        && !self.visual_calib_active
                        && !self.auto_play_running.load(Ordering::Acquire)
                    {
                        self.trigger_auto_drag(ctx, false);
                    }
                }
                UiMessage::ManualTrainEvent(ev) => {
                    match ev {
                        ManualTrainEvent::SampleRecorded(sample) => {
                            if self.manual_training_active {
                                self.manual_training_hint = Some(format!(
                                    "已記錄第 {} 次：offset_y={:+.2} 格, hold={}ms, drag={}ms",
                                    self.manual_training_samples.len() + 1,
                                    sample.offset_cells_y,
                                    sample.hold_ms,
                                    sample.duration_ms
                                ));
                                self.manual_training_samples.push(sample);
                                self.manual_training_target = None;
                                if self.manual_training_samples.len()
                                    >= self.manual_training_target_count
                                {
                                    self.finish_manual_training();
                                } else {
                                    self.status_text = format!(
                                        "🎓 已完成 {}/{} 次人工拖曳訓練，正在辨識下一題...",
                                        self.manual_training_samples.len(),
                                        self.manual_training_target_count
                                    );
                                    self.trigger_manual_capture(ctx);
                                }
                            }
                        }
                        ManualTrainEvent::RetryNeeded(msg) => {
                            if self.manual_training_active {
                                self.manual_training_hint = Some(msg.clone());
                                self.status_text = msg;
                                self.arm_next_manual_training_step(ctx);
                            }
                        }
                    }
                }
                UiMessage::VisualCalibEvent(ev) => match ev {
                    VisualCalibEvent::TargetSelected {
                        index,
                        total,
                        target,
                    } => {
                        if self.visual_calib_active {
                            self.visual_calib_total = total;
                            self.visual_calib_target = Some(target.clone());
                            self.visual_calib_phase = Some(format!(
                                "準備第 {index}/{total} 塊：槽位 {} ({})",
                                target.slot_index + 1,
                                target.shape.name
                            ));
                        }
                    }
                    VisualCalibEvent::PhaseUpdate {
                        index,
                        total,
                        message,
                    } => {
                        if self.visual_calib_active {
                            self.visual_calib_phase = Some(message.clone());
                            self.status_text = format!("校正 {index}/{total}：{message}");
                        }
                    }
                    VisualCalibEvent::TrackUpdate(ov) => {
                        self.live_track = Some(ov);
                    }
                    VisualCalibEvent::StepSucceeded {
                        completed,
                        total,
                        detail,
                    } => {
                        if self.visual_calib_active {
                            self.visual_calib_completed = completed;
                            self.visual_calib_total = total;
                            self.visual_calib_phase = Some(detail.clone());
                            self.status_text = detail;
                        }
                    }
                    VisualCalibEvent::Completed {
                        config,
                        samples_count: _,
                        summary,
                    } => {
                        self.visual_calib_active = false;
                        self.visual_calib_target = None;
                        self.visual_calib_phase = None;
                        self.drag_gain_x = config.gain_x;
                        self.drag_gain_y = config.gain_y;
                        self.drag_offset_cells_y = config.offset_cells_y;
                        if let Some(ref mut p) = self.profile {
                            p.drag_gain_x = config.gain_x;
                            p.drag_gain_y = config.gain_y;
                            p.drag_offset_cells_y = config.offset_cells_y;
                            self.pending_profile_save_at =
                                Some(Instant::now() + Duration::from_millis(120));
                        }
                        self.visual_calib_last_error = None;
                        self.status_text = format!("視覺自動校正完成！{summary}");
                        self.calib_feedback_banner = Some(
                            "自動校準完成！效果不佳可至「設定」改用其他方式。".to_string(),
                        );
                        self.trigger_manual_capture(ctx);
                    }
                    VisualCalibEvent::Failed { reason } => {
                        let was_cancelled = reason.contains("取消");
                        self.visual_calib_active = false;
                        self.visual_calib_target = None;
                        self.visual_calib_phase = None;
                        self.live_track = None;
                        if was_cancelled {
                            self.visual_calib_last_error = None;
                            self.status_text = format!("已取消視覺自動校正：{reason}");
                        } else {
                            self.visual_calib_last_error = Some(reason.clone());
                            self.status_text = format!("視覺自動校正未完成：{reason}");
                            self.calib_feedback_banner = Some(format!(
                                "校準未完成：{reason}"
                            ));
                        }
                    }
                },
                UiMessage::HoldCalibEvent(ev) => match ev {
                    HoldCalibEvent::StatusUpdate {
                        stop,
                        slot_index: _,
                        shape_name,
                        anchor_cell,
                        samples_count,
                        hold_progress,
                        message,
                    } => {
                        if self.hold_calib_active {
                            self.hold_calib_stop_index = stop.index();
                            if shape_name.is_some() {
                                self.hold_calib_shape_name = shape_name;
                            }
                            if anchor_cell.is_some() {
                                self.hold_calib_anchor_cell = anchor_cell;
                            }
                            self.hold_calib_samples_count = samples_count;
                            self.hold_calib_progress = hold_progress;
                            self.hold_calib_message = Some(message.clone());
                            self.status_text = message;
                        }
                    }
                    HoldCalibEvent::TrackUpdate(ov) => {
                        if self.hold_calib_active {
                            self.live_track = Some(ov);
                        }
                    }
                    HoldCalibEvent::Completed {
                        config,
                        samples_count: _,
                        summary,
                    } => {
                        self.hold_calib_active = false;
                        self.hold_calib_progress = 1.0;
                        self.hold_calib_message = None;
                        self.live_track = None;
                        self.drag_gain_x = config.gain_x;
                        self.drag_gain_y = config.gain_y;
                        self.drag_offset_cells_y = config.offset_cells_y;
                        self.drag_mode = config.mode;
                        if let Some(ref mut p) = self.profile {
                            p.drag_gain_x = config.gain_x;
                            p.drag_gain_y = config.gain_y;
                            p.drag_offset_cells_y = config.offset_cells_y;
                            p.drag_mode = config.mode;
                            self.pending_profile_save_at =
                                Some(Instant::now() + Duration::from_millis(120));
                        }
                        self.status_text = summary;
                        self.trigger_manual_capture(ctx);
                    }
                    HoldCalibEvent::Failed { reason } => {
                        self.hold_calib_active = false;
                        self.hold_calib_progress = 0.0;
                        self.hold_calib_message = None;
                        self.live_track = None;
                        self.status_text = format!("按住不放校正未完成：{reason}");
                    }
                },
                UiMessage::TrackOverlay(ov) => {
                    self.live_track = ov;
                }
                UiMessage::AutoDragDone {
                    completed,
                    total,
                    error,
                    debug_record,
                    updated_config,
                } => {
                    self.live_track = None;
                    if let Some(cfg) = updated_config {
                        self.drag_gain_x = cfg.gain_x;
                        self.drag_gain_y = cfg.gain_y;
                        self.drag_offset_cells_y = cfg.offset_cells_y;
                        if let Some(ref mut p) = self.profile {
                            p.drag_gain_x = cfg.gain_x;
                            p.drag_gain_y = cfg.gain_y;
                            p.drag_offset_cells_y = cfg.offset_cells_y;
                            let _ = save_profile(p, None);
                        }
                    }
                    self.sync_shared(true);
                    if let Some(rec) = debug_record {
                        let _ = append_drag_session(&rec, None);
                        self.drag_sessions.insert(0, rec);
                        self.drag_sessions.truncate(12);
                    }
                    if let Some(err) = error {
                        self.auto_play_enabled = false;
                        self.status_text = format!("自動拖曳失敗：{err}");
                    } else if completed < total {
                        let step_reason = self
                            .drag_sessions
                            .first()
                            .and_then(|s| s.steps.iter().rev().find_map(|st| st.failure_reason.as_deref()));
                        self.status_text = match step_reason {
                            Some(r) => format!("已中斷自動拖曳（{completed}/{total}）：{r}"),
                            None => format!("已中斷自動拖曳（完成 {completed}/{total} 步）"),
                        };
                    } else {
                        self.status_text =
                            format!("自動放置完成（{completed}/{total} 步），等待下一輪方塊");
                    }
                }
                UiMessage::CalibrationDone {
                    profile,
                    restore_auto,
                } => {
                    self.calibrating = false;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);

                    if let Some(p) = profile {
                        let colors = p.colors;
                        self.profile = Some(p);
                        if let Ok(mut guard) = self.shared.lock() {
                            guard.profile = self.profile.clone();
                            guard.last_colors = Some(colors);
                            guard.reset_stability = true;
                        }
                        self.status_text = "校準完成並已儲存！正在進行首次辨識與計算...".to_string();
                        self.trigger_manual_capture(ctx);
                    } else {
                        self.auto_enabled = restore_auto;
                        self.sync_shared(true);
                        self.status_text = "已取消校準".to_string();
                    }
                }
            }
        }

        // 延遲擷取主螢幕截圖後開啟等比縮放框選預覽底圖
        #[cfg(any(target_os = "macos", windows))]
        if let Some((deadline, restore_auto)) = self.pending_mac_overlay {
            if Instant::now() >= deadline {
                self.pending_mac_overlay = None;
                let capturer = ScreenCapturer::new();
                let (screen_bounds, bg_texture, capture_error) = match capturer.capture_main_display()
                {
                    Ok((bounds, bgr)) => {
                        let mut rgba = Vec::with_capacity(bgr.width * bgr.height * 4);
                        for px in bgr.data.chunks_exact(3) {
                            rgba.push(px[2]);
                            rgba.push(px[1]);
                            rgba.push(px[0]);
                            rgba.push(255);
                        }
                        let color_img =
                            egui::ColorImage::from_rgba_unmultiplied([bgr.width, bgr.height], &rgba);
                        let tex = ctx.load_texture(
                            "mac_overlay_screen_bg",
                            color_img,
                            egui::TextureOptions::LINEAR,
                        );
                        (Some(bounds), Some(tex), None)
                    }
                    Err(err) => (None, None, Some(err)),
                };

                self.mac_overlay = Some(MacOverlayCalibration {
                    step: 0,
                    drag_start: None,
                    drag_current: None,
                    board_region: None,
                    restore_auto,
                    screen_bounds,
                    bg_texture,
                    capture_error,
                    viewport_initialized: false,
                });
                ctx.request_repaint();
            } else {
                ctx.request_repaint_after(Duration::from_millis(50));
            }
        }

        // Debounce 寫回辨識頻率至設定檔
        if let Some(deadline) = self.pending_profile_save_at {
            if Instant::now() >= deadline {
                self.pending_profile_save_at = None;
                if let Some(ref p) = self.profile {
                    let _ = save_profile(p, None);
                }
            } else {
                ctx.request_repaint_after(Duration::from_millis(120));
            }
        }
    }
}

impl eframe::App for AssistantApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        #[cfg(target_os = "macos")]
        {
            if !self.mac_permissions.all_granted() {
                // 尚未完成授權前，強制維持一般視窗層級，避免最上層置頂擋到系統授權對話框
                ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(
                    egui::WindowLevel::Normal,
                ));
                self.mac_topmost_synced = false;

                if !self.mac_initial_prompt_done {
                    self.mac_initial_prompt_done = true;
                    if !self.mac_permissions.screen_recording {
                        let _ = request_screen_recording_permission();
                    } else if !self.mac_permissions.accessibility {
                        let _ = request_accessibility_permission();
                    }
                    self.mac_permissions = check_mac_permissions();
                } else if self.mac_last_perm_check.elapsed() >= Duration::from_millis(800) {
                    self.mac_last_perm_check = Instant::now();
                    self.mac_permissions = check_mac_permissions();
                }

                if self.mac_permissions.all_granted() {
                    self.mac_perm_note = None;
                    self.ensure_services_started(ctx);
                } else {
                    ctx.request_repaint_after(Duration::from_millis(800));
                }
            }

            if self.mac_permissions.all_granted() {
                self.ensure_services_started(ctx);
                if !self.mac_topmost_synced {
                    self.mac_topmost_synced = true;
                    let level = if self.topmost {
                        egui::WindowLevel::AlwaysOnTop
                    } else {
                        egui::WindowLevel::Normal
                    };
                    ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(level));
                }
            }
        }

        if self.mac_permissions.all_granted() {
            self.poll_events(ctx);
        }

        // 底部狀態列
        egui::TopBottomPanel::bottom("status_bar")
            .frame(
                egui::Frame::none()
                    .fill(Color32::from_rgb(15, 23, 42))
                    .inner_margin(egui::Margin::symmetric(10.0, 5.0)),
            )
            .show(ctx, |ui| {
                ui.label(
                    egui::RichText::new(&self.status_text)
                        .size(11.5)
                        .color(TEXT_MUTED),
                );
            });

        egui::CentralPanel::default()
            .frame(
                egui::Frame::none()
                    .fill(BG_ROOT)
                    .inner_margin(egui::Margin::same(8.0)),
            )
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                #[cfg(target_os = "macos")]
                if !self.mac_permissions.all_granted() {
                    match draw_mac_permission_gate(
                        ui,
                        self.mac_permissions,
                        self.mac_perm_note.as_deref(),
                    ) {
                        MacPermissionAction::None => {}
                        MacPermissionAction::RequestScreenRecording => {
                            let granted = request_screen_recording_permission();
                            self.mac_permissions = check_mac_permissions();
                            if !granted && !self.mac_permissions.screen_recording {
                                self.mac_perm_note = Some(
                                    "已送出螢幕錄製請求；若系統未彈窗，請點擊「開啟系統設定」手動勾選，並重新啟動本 App。"
                                        .to_string(),
                                );
                                open_screen_recording_settings();
                            }
                        }
                        MacPermissionAction::OpenScreenRecordingSettings => {
                            open_screen_recording_settings();
                        }
                        MacPermissionAction::RequestAccessibility => {
                            let _ = request_accessibility_permission();
                            self.mac_permissions = check_mac_permissions();
                            if !self.mac_permissions.accessibility {
                                self.mac_perm_note = Some(
                                    "請在系統「輔助使用」清單勾選 Block Blast Assistant，勾選後將自動解鎖。"
                                        .to_string(),
                                );
                            }
                        }
                        MacPermissionAction::OpenAccessibilitySettings => {
                            open_accessibility_settings();
                        }
                        MacPermissionAction::Recheck => {
                            self.mac_permissions = check_mac_permissions();
                            if self.mac_permissions.all_granted() {
                                self.mac_perm_note = None;
                            } else {
                                self.mac_perm_note = Some(
                                    "尚未偵測到全部權限；若剛開啟「螢幕錄製」，請重啟 App 後再試。"
                                        .to_string(),
                                );
                            }
                        }
                    }
                    if self.mac_permissions.all_granted() {
                        self.ensure_services_started(ctx);
                    }
                    return;
                }

                // 1. 極簡頂部控制面板
                egui::Frame::none()
                    .fill(BG_PANEL)
                    .rounding(Rounding::same(6.0))
                    .inner_margin(egui::Margin::same(8.0))
                    .show(ui, |ui| {
                        // Row 1: 綁定視窗 + 置頂 / 教學 / 設定
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new("視窗").size(12.0).color(TEXT_MUTED))
                                .on_hover_text("選擇要追蹤與操作的遊戲或鏡像視窗");
                            egui::ComboBox::from_id_salt("window_selector")
                                .width(165.0)
                                .selected_text(&self.selected_window)
                                .show_ui(ui, |ui| {
                                    for title in &self.window_titles {
                                        ui.selectable_value(
                                            &mut self.selected_window,
                                            title.clone(),
                                            title,
                                        );
                                    }
                                });

                            if ui.button("↻").on_hover_text("重新整理視窗清單").clicked() {
                                self.refresh_window_list();
                            }

                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                let settings_btn = egui::Button::new(
                                    egui::RichText::new("⚙")
                                        .size(13.5)
                                        .color(if self.settings_open {
                                            Color32::WHITE
                                        } else {
                                            TEXT_MUTED
                                        }),
                                )
                                .fill(if self.settings_open {
                                    Color32::from_rgb(2, 132, 199)
                                } else {
                                    Color32::from_rgb(51, 65, 85)
                                });
                                if ui
                                    .add(settings_btn)
                                    .on_hover_text("開啟 / 關閉「設定與校準」視窗")
                                    .clicked()
                                {
                                    self.settings_open = !self.settings_open;
                                }

                                let help_btn = egui::Button::new(
                                    egui::RichText::new("?").size(13.0).strong().color(Color32::WHITE),
                                )
                                .fill(Color32::from_rgb(51, 65, 85));
                                if ui
                                    .add(help_btn)
                                    .on_hover_text("開啟使用教學")
                                    .clicked()
                                {
                                    self.settings_open = true;
                                    self.settings_tab = SettingsTab::Tutorial;
                                }

                                if ui
                                    .checkbox(
                                        &mut self.topmost,
                                        egui::RichText::new("置頂")
                                            .size(12.0)
                                            .color(TEXT_PRIMARY),
                                    )
                                    .on_hover_text("將輔助視窗保持在最上層")
                                    .changed()
                                {
                                    let level = if self.topmost {
                                        egui::WindowLevel::AlwaysOnTop
                                    } else {
                                        egui::WindowLevel::Normal
                                    };
                                    ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(
                                        level,
                                    ));
                                }
                            });
                        });

                        ui.add_space(6.0);

                        // Row 2: 框選區域 / 立即計算 / 自動追蹤
                        ui.horizontal(|ui| {
                            let cal_btn = egui::Button::new(
                                egui::RichText::new("框選區域")
                                    .strong()
                                    .color(Color32::WHITE),
                            )
                            .fill(Color32::from_rgb(2, 132, 199));
                            if ui
                                .add_enabled(!self.calibrating, cal_btn)
                                .on_hover_text("依序框選「8×8 棋盤」與「下方三塊區域」")
                                .clicked()
                            {
                                self.start_calibration(ctx);
                            }

                            let solve_btn = egui::Button::new(
                                egui::RichText::new("計算 (F8)")
                                    .strong()
                                    .color(Color32::WHITE),
                            )
                            .fill(Color32::from_rgb(22, 163, 74));
                            if ui
                                .add_enabled(!self.calibrating, solve_btn)
                                .on_hover_text("立即擷取畫面並計算最佳放置順序")
                                .clicked()
                            {
                                self.trigger_manual_capture(ctx);
                            }

                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                let calib_running = self.visual_calib_active
                                    || self.hold_calib_active
                                    || self.manual_training_active;
                                let prev = self.auto_enabled;
                                let auto_label = if calib_running {
                                    "自動追蹤（暫停中）"
                                } else {
                                    "自動追蹤 (F9)"
                                };
                                let auto_color = if calib_running {
                                    TEXT_MUTED
                                } else {
                                    Color32::from_rgb(56, 189, 248)
                                };
                                let resp = ui.add_enabled(
                                    !calib_running,
                                    egui::Checkbox::new(
                                        &mut self.auto_enabled,
                                        egui::RichText::new(auto_label).strong().color(auto_color),
                                    ),
                                );
                                resp.on_hover_text(if calib_running {
                                    "校準進行中，已暫停背景自動追蹤以免干擾畫面判定"
                                } else {
                                    "畫面穩定後自動重新辨識並計算"
                                });
                                if !calib_running && self.auto_enabled != prev {
                                    self.sync_shared(true);
                                    self.status_text = if self.auto_enabled {
                                        "自動追蹤已開啟：等待遊戲畫面穩定後自動更新".to_string()
                                    } else {
                                        "自動追蹤已暫停（可按 F8 手動計算）".to_string()
                                    };
                                }
                            });
                        });

                        ui.add_space(6.0);

                        // Row 3: 自動拖曳開關 / 執行或停止
                        let is_dragging = self.auto_play_running.load(Ordering::Acquire);
                        ui.horizontal(|ui| {
                            ui.checkbox(
                                &mut self.auto_play_enabled,
                                egui::RichText::new("自動拖曳")
                                    .strong()
                                    .color(Color32::from_rgb(250, 204, 21)),
                            )
                            .on_hover_text("計算完成後自動將方塊拖曳至目標位置（詳細模式與參數請至右上角 ⚙ 設定）");

                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if is_dragging {
                                    let stop_btn = egui::Button::new(
                                        egui::RichText::new("停止 (Esc)")
                                            .strong()
                                            .color(Color32::WHITE),
                                    )
                                    .fill(Color32::from_rgb(220, 38, 38));
                                    if ui
                                        .add(stop_btn)
                                        .on_hover_text("立即中止目前自動拖曳")
                                        .clicked()
                                    {
                                        self.auto_play_abort.store(true, Ordering::Relaxed);
                                        self.auto_play_enabled = false;
                                    }
                                } else {
                                    let drag_btn = egui::Button::new(
                                        egui::RichText::new("執行本輪")
                                            .strong()
                                            .color(Color32::WHITE),
                                    )
                                    .fill(Color32::from_rgb(14, 116, 144));
                                    if ui
                                        .add_enabled(self.plan.is_some(), drag_btn)
                                        .on_hover_text("依目前規劃結果執行本回合 3 步拖曳")
                                        .clicked()
                                    {
                                        self.trigger_auto_drag(ctx, false);
                                    }
                                }
                            });
                        });
                    });

                // 動態精簡提示列：首次未框選區域 / 校準進行中 / 校準後回饋提示
                if self.profile.is_none() {
                    ui.add_space(4.0);
                    egui::Frame::none()
                        .fill(Color32::from_rgb(30, 58, 138))
                        .rounding(Rounding::same(6.0))
                        .inner_margin(egui::Margin::symmetric(8.0, 6.0))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new("請先框選「8×8 棋盤」與「下方三塊」區域")
                                        .size(11.5)
                                        .color(Color32::WHITE),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        let btn = egui::Button::new(
                                            egui::RichText::new("立即框選")
                                                .size(11.0)
                                                .strong()
                                                .color(Color32::WHITE),
                                        )
                                        .fill(Color32::from_rgb(2, 132, 199));
                                        if ui.add_enabled(!self.calibrating, btn).clicked() {
                                            self.start_calibration(ctx);
                                        }
                                    },
                                );
                            });
                        });
                } else if self.visual_calib_active
                    || self.hold_calib_active
                    || self.manual_training_active
                {
                    ui.add_space(4.0);
                    egui::Frame::none()
                        .fill(Color32::from_rgb(17, 94, 89))
                        .rounding(Rounding::same(6.0))
                        .inner_margin(egui::Margin::symmetric(8.0, 6.0))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let label = if self.visual_calib_active {
                                    format!(
                                        "視覺自動校正中 ({}/{})",
                                        self.visual_calib_completed, self.visual_calib_total
                                    )
                                } else if self.hold_calib_active {
                                    format!(
                                        "⚓ 按住不放校正中 ({}/3)",
                                        self.hold_calib_stop_index
                                    )
                                } else {
                                    format!(
                                        "🎓 人工拖曳訓練中 ({}/{})",
                                        self.manual_training_samples.len(),
                                        self.manual_training_target_count
                                    )
                                };
                                ui.label(
                                    egui::RichText::new(label)
                                        .size(11.5)
                                        .strong()
                                        .color(Color32::WHITE),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        let stop_btn = egui::Button::new(
                                            egui::RichText::new("停止 (Esc)")
                                                .size(11.0)
                                                .color(Color32::WHITE),
                                        )
                                        .fill(Color32::from_rgb(220, 38, 38));
                                        if ui.add(stop_btn).clicked() {
                                            if self.visual_calib_active {
                                                self.cancel_visual_calibration("已取消視覺自動校正");
                                            } else if self.hold_calib_active {
                                                self.cancel_hold_calibration("已取消按住不放校正");
                                            } else {
                                                self.cancel_manual_training("已取消人工拖曳訓練");
                                            }
                                        }
                                    },
                                );
                            });
                        });
                } else if let Some(msg) = self.calib_feedback_banner.clone() {
                    ui.add_space(4.0);
                    egui::Frame::none()
                        .fill(Color32::from_rgb(30, 41, 59))
                        .stroke(Stroke::new(1.0_f32, Color32::from_rgb(56, 189, 248)))
                        .rounding(Rounding::same(6.0))
                        .inner_margin(egui::Margin::symmetric(8.0, 6.0))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new(msg)
                                        .size(11.0)
                                        .color(Color32::from_rgb(226, 232, 240)),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui.button(egui::RichText::new("×").size(12.0)).clicked() {
                                            self.calib_feedback_banner = None;
                                        }
                                        let open_btn = egui::Button::new(
                                            egui::RichText::new("開啟校準")
                                                .size(11.0)
                                                .color(Color32::WHITE),
                                        )
                                        .fill(Color32::from_rgb(2, 132, 199));
                                        if ui.add(open_btn).clicked() {
                                            self.settings_open = true;
                                            self.settings_tab = SettingsTab::Calibration;
                                            self.calib_feedback_banner = None;
                                        }
                                    },
                                );
                            });
                        });
                }

                ui.add_space(6.0);

                // 2. 求解摘要
                let active_count = self
                    .tray_shapes
                    .iter()
                    .filter(|s| s.as_ref().is_some_and(|x| x.size() > 0))
                    .count();
                let (summary_text, summary_color) = if active_count == 0 && self.detection.is_none()
                {
                    (
                        "尚未計算放置方案".to_string(),
                        Color32::from_rgb(56, 189, 248),
                    )
                } else if active_count == 0 {
                    (
                        "未偵測到下方待放方塊（可點擊槽位手動設定）".to_string(),
                        Color32::from_rgb(250, 204, 21),
                    )
                } else if let Some(ref plan) = self.plan {
                    let combo_tag = if plan.total_lines_cleared > 0 {
                        "🔥 維持 Combo"
                    } else {
                        "保命佈局"
                    };
                    let clear_tag = if plan.is_all_clear {
                        " ｜ 全清！"
                    } else {
                        ""
                    };
                    (
                        format!(
                            "{combo_tag} ｜ 預計消除 {} 排{clear_tag} ｜ {:.1} ms",
                            plan.total_lines_cleared, plan.elapsed_ms
                        ),
                        if plan.total_lines_cleared > 0 {
                            Color32::from_rgb(74, 222, 128)
                        } else {
                            Color32::from_rgb(56, 189, 248)
                        },
                    )
                } else {
                    (
                        "本回合無可行解（三塊無法全部放入）".to_string(),
                        Color32::from_rgb(248, 113, 113),
                    )
                };

                ui.label(
                    egui::RichText::new(summary_text)
                        .size(13.5)
                        .strong()
                        .color(summary_color),
                );

                ui.add_space(4.0);

                // 檢視模式切換
                ui.columns(4, |cols| {
                    let labels = ["總覽 1→2→3", "步驟 1", "步驟 2", "步驟 3"];
                    for (idx, label) in labels.iter().enumerate() {
                        let active = self.view_mode == idx;
                        let btn = egui::Button::new(
                            egui::RichText::new(*label)
                                .size(12.0)
                                .strong()
                                .color(if active { Color32::WHITE } else { TEXT_MUTED }),
                        )
                        .fill(if active {
                            Color32::from_rgb(2, 132, 199)
                        } else {
                            BG_PANEL
                        })
                        .stroke(Stroke::NONE);
                        if cols[idx]
                            .add_sized(Vec2::new(cols[idx].available_width(), 26.0), btn)
                            .clicked()
                        {
                            self.view_mode = idx;
                        }
                    }
                });

                ui.add_space(6.0);

                // 3. 互動式 8×8 棋盤畫布
                let mut toggled_cell = None;
                let training_overlay = self
                    .visual_calib_target
                    .as_ref()
                    .map(|t| (t.target_row, t.target_col, &t.shape))
                    .or_else(|| {
                        self.manual_training_target
                            .as_ref()
                            .map(|t| (t.target_row, t.target_col, &t.shape))
                    });
                ui.vertical_centered(|ui| {
                    toggled_cell = draw_board_canvas(
                        ui,
                        self.detection.as_ref(),
                        self.plan.as_ref(),
                        self.view_mode,
                        44.0,
                        training_overlay,
                        self.live_track.as_ref(),
                    );
                });
                if let Some((r, c)) = toggled_cell {
                    let det = self.detection.get_or_insert_with(BoardDetection::empty);
                    det.grid[r][c] = !det.grid[r][c];
                    det.confidences[r][c] = 1.0;
                    self.recompute_from_current_state();
                }

                ui.vertical_centered(|ui| {
                    ui.label(
                        egui::RichText::new(
                            "提示：辨識若有誤差，可直接點擊棋盤格翻轉或點擊下方方塊修正",
                        )
                        .size(11.0)
                        .color(TEXT_MUTED),
                    );
                });

                ui.add_space(4.0);

                // 4. 下方三槽位面板
                if let Some(slot_idx) =
                    draw_tray_panel(ui, &self.tray_shapes, self.plan.as_ref())
                {
                    self.editor =
                        Some(ShapeEditorState::open(slot_idx, self.tray_shapes[slot_idx].as_ref()));
                }
                    });
            });

        // 5×5 方塊手動編輯彈窗
        if let Some((slot_idx, new_shape)) = draw_shape_editor_window(ctx, &mut self.editor) {
            self.tray_shapes[slot_idx] = new_shape;
            self.recompute_from_current_state();
        }

        // 等比縮放截圖預覽框選覆蓋層
        self.render_mac_overlay(ctx);

        // 獨立設定與校準 Viewport 視窗（停靠於主視窗右側）
        self.render_settings_viewport(ctx);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.stop_flag.store(true, Ordering::Relaxed);
    }
}

impl AssistantApp {
    fn render_settings_viewport(&mut self, ctx: &egui::Context) {
        if !self.settings_open {
            return;
        }
        let is_dragging = self.auto_play_running.load(Ordering::Acquire);
        let cur_cfg = AutoDragConfig {
            hold_ms: self.drag_hold_ms,
            duration_ms: self.drag_duration_ms,
            offset_cells_y: self.drag_offset_cells_y,
            gain_x: self.drag_gain_x,
            gain_y: self.drag_gain_y,
            pre_focus_click: self.drag_pre_focus_click,
            ..AutoDragConfig::default()
        };
        let can_train_manual = self.profile.is_some()
            && self.detection.is_some()
            && self
                .tray_shapes
                .iter()
                .any(|s| s.as_ref().is_some_and(|x| x.size() > 0));

        let action = show_settings_viewport(
            ctx,
            SettingsState {
                open: &mut self.settings_open,
                tab: &mut self.settings_tab,
                auto_interval_sec: &mut self.auto_interval_sec,
                recalc_interval_sec: &mut self.recalc_interval_sec,
                drag_mode: &mut self.drag_mode,
                drag_hold_ms: &mut self.drag_hold_ms,
                drag_duration_ms: &mut self.drag_duration_ms,
                drag_offset_cells_y: &mut self.drag_offset_cells_y,
                drag_gain_x: &mut self.drag_gain_x,
                drag_gain_y: &mut self.drag_gain_y,
                drag_debug_enabled: &mut self.drag_debug_enabled,
                drag_pre_focus_click: &mut self.drag_pre_focus_click,
            },
            SettingsSnapshot {
                has_profile: self.profile.is_some(),
                can_run_step: self.plan.is_some() && self.profile.is_some(),
                can_train_manual,
                is_dragging,
                calibrating_region: self.calibrating,
                sessions: &self.drag_sessions,
                current_config: cur_cfg,
                last_export_path: self.last_export_path.as_deref(),
                hold_calib: HoldCalibView {
                    active: self.hold_calib_active,
                    stop_index: self.hold_calib_stop_index,
                    total_stops: 3,
                    shape_name: self.hold_calib_shape_name.as_deref(),
                    anchor_cell: self.hold_calib_anchor_cell,
                    samples_count: self.hold_calib_samples_count,
                    hold_progress: self.hold_calib_progress,
                    message: self.hold_calib_message.as_deref(),
                },
                visual_calib: VisualCalibView {
                    active: self.visual_calib_active,
                    completed: self.visual_calib_completed,
                    total: self.visual_calib_total,
                    current_target: self.visual_calib_target.as_ref(),
                    phase_message: self.visual_calib_phase.as_deref(),
                    last_error: self.visual_calib_last_error.as_deref(),
                },
                training: ManualTrainingView {
                    active: self.manual_training_active,
                    target_count: self.manual_training_target_count,
                    samples: &self.manual_training_samples,
                    current_target: self.manual_training_target.as_ref(),
                    hint: self.manual_training_hint.as_deref(),
                },
            },
        );

        match action {
            SettingsAction::None => {}
            SettingsAction::AutoIntervalChanged => {
                self.auto_interval_sec = self.auto_interval_sec.clamp(0.1, 2.0);
                self.detect_hz = (1.0 / self.auto_interval_sec).clamp(0.5, 10.0);
                if let Some(ref mut p) = self.profile {
                    p.detect_hz = self.detect_hz;
                    self.pending_profile_save_at =
                        Some(Instant::now() + Duration::from_millis(400));
                }
                self.sync_shared(false);
            }
            SettingsAction::RecalcIntervalChanged => {
                self.recalc_interval_sec = self.recalc_interval_sec.clamp(0.0, 15.0);
                if let Some(ref mut p) = self.profile {
                    p.recalc_interval_sec = self.recalc_interval_sec;
                    self.pending_profile_save_at =
                        Some(Instant::now() + Duration::from_millis(400));
                }
                self.sync_shared(false);
            }
            SettingsAction::DragModeChanged(mode) => {
                if let Some(ref mut p) = self.profile {
                    p.drag_mode = mode;
                    let _ = save_profile(p, None);
                }
                self.status_text = format!("已切換拖曳模式：{}", mode.label());
            }
            SettingsAction::DragParamChanged => {
                if let Some(ref mut p) = self.profile {
                    p.drag_hold_ms = self.drag_hold_ms;
                    p.drag_duration_ms = self.drag_duration_ms;
                    p.drag_offset_cells_y = self.drag_offset_cells_y;
                    p.drag_gain_x = self.drag_gain_x;
                    p.drag_gain_y = self.drag_gain_y;
                    self.pending_profile_save_at =
                        Some(Instant::now() + Duration::from_millis(400));
                }
            }
            SettingsAction::StartRegionSelect => {
                self.start_calibration(ctx);
            }
            SettingsAction::Debug(dbg_act) => {
                self.handle_drag_debug_action(ctx, dbg_act);
            }
        }
    }

    fn handle_drag_debug_action(&mut self, ctx: &egui::Context, action: DragDebugAction) {
        match action {
            DragDebugAction::None => {}
            DragDebugAction::StartHoldCalibration => {
                self.start_hold_calibration(ctx);
            }
            DragDebugAction::CancelHoldCalibration => {
                self.cancel_hold_calibration("已取消按住不放校正");
            }
            DragDebugAction::StartVisualCalibration => {
                self.start_visual_calibration(ctx);
            }
            DragDebugAction::CancelVisualCalibration => {
                self.cancel_visual_calibration("已取消視覺自動校正");
            }
            DragDebugAction::DragModeChanged(mode) => {
                if let Some(ref mut p) = self.profile {
                    p.drag_mode = mode;
                    self.pending_profile_save_at =
                        Some(Instant::now() + Duration::from_millis(120));
                }
                self.status_text = format!("已切換拖曳模式：{}", mode.label());
            }
            DragDebugAction::StartManualTraining => {
                self.start_manual_training(ctx);
            }
            DragDebugAction::CancelManualTraining => {
                self.cancel_manual_training("已取消人工拖曳訓練");
            }
            DragDebugAction::ApplyManualTraining => {
                self.finish_manual_training();
            }
            DragDebugAction::RunSingleStepTest => {
                self.trigger_auto_drag(ctx, true);
            }
            DragDebugAction::ExportReport => {
                match export_human_readable_report(&self.drag_sessions, None) {
                    Ok(path) => {
                        let p = path.display().to_string();
                        self.status_text = format!("已匯出拖曳 Debug 報告：{p}");
                        self.last_export_path = Some(p);
                    }
                    Err(err) => {
                        self.status_text = format!("匯出報告失敗：{err}");
                    }
                }
            }
            DragDebugAction::CopyReport => {
                let text = format_human_readable_report(&self.drag_sessions);
                ctx.copy_text(text);
                self.status_text =
                    "已將完整 Debug 報告複製到剪貼簿，可直接貼上！".to_string();
            }
            DragDebugAction::RevealExportPath => {
                if let Some(ref p) = self.last_export_path {
                    let _ = std::process::Command::new("open").arg("-R").arg(p).spawn();
                }
            }
            DragDebugAction::TagSession { session_id, tag } => {
                let _ = update_session_tag(session_id, tag, "", None);
                if let Some(rec) = self
                    .drag_sessions
                    .iter_mut()
                    .find(|s| s.session_id == session_id)
                {
                    rec.user_tag = tag;
                }
                self.status_text = format!("已標記測試結果：{}", tag.label());
            }
            DragDebugAction::ApplySuggestedConfig { config, reason } => {
                self.drag_hold_ms = config.hold_ms;
                self.drag_duration_ms = config.duration_ms;
                self.drag_offset_cells_y = config.offset_cells_y;
                self.drag_gain_x = config.gain_x;
                self.drag_gain_y = config.gain_y;
                self.drag_pre_focus_click = config.pre_focus_click;
                if let Some(ref mut p) = self.profile {
                    p.drag_hold_ms = config.hold_ms;
                    p.drag_duration_ms = config.duration_ms;
                    p.drag_offset_cells_y = config.offset_cells_y;
                    p.drag_gain_x = config.gain_x;
                    p.drag_gain_y = config.gain_y;
                    self.pending_profile_save_at =
                        Some(Instant::now() + Duration::from_millis(200));
                }
                self.status_text = format!("已套用訓練建議：{reason}");
            }
        }
    }

    fn render_mac_overlay(&mut self, ctx: &egui::Context) {
        let Some(mut overlay) = self.mac_overlay.take() else {
            return;
        };

        let finish_with = show_mac_overlay_viewport(ctx, &mut overlay);

        if let Some((board_reg, tray_reg, restore_auto)) = finish_with {
            let selected_title = self.selected_window.clone();
            let detect_hz = self.detect_hz;
            let recalc_interval_sec = self.recalc_interval_sec;
            let drag_hold_ms = self.drag_hold_ms;
            let drag_duration_ms = self.drag_duration_ms;
            let drag_offset_cells_y = self.drag_offset_cells_y;
            let drag_gain_x = self.drag_gain_x;
            let drag_gain_y = self.drag_gain_y;
            let drag_mode = self.drag_mode;
            let tx = self.ui_tx.clone();
            let repaint_ctx = ctx.clone();

            thread::spawn(move || {
                thread::sleep(Duration::from_millis(120));
                let new_profile = build_calibrated_profile(
                    board_reg,
                    tray_reg,
                    &selected_title,
                    detect_hz,
                    recalc_interval_sec,
                    drag_hold_ms,
                    drag_duration_ms,
                    drag_offset_cells_y,
                    drag_gain_x,
                    drag_gain_y,
                    drag_mode,
                );
                let _ = tx.send(UiMessage::CalibrationDone {
                    profile: new_profile,
                    restore_auto,
                });
                repaint_ctx.request_repaint();
            });
        } else {
            self.mac_overlay = Some(overlay);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn build_calibrated_profile(
    board_reg: Option<Region>,
    tray_reg: Option<Region>,
    selected_title: &str,
    detect_hz: f32,
    recalc_interval_sec: f32,
    drag_hold_ms: u64,
    drag_duration_ms: u64,
    drag_offset_cells_y: f32,
    drag_gain_x: f32,
    drag_gain_y: f32,
    drag_mode: DragMode,
) -> Option<CalibrationProfile> {
    let (abs_board, abs_tray) = (board_reg?, tray_reg?);
    let capturer = ScreenCapturer::new();
    let colors = match (
        capturer.capture_fused(abs_board, 3, 25),
        capturer.capture_fused(abs_tray, 3, 25),
    ) {
        (Ok(b_img), Ok(t_img)) => auto_calibrate_colors(&b_img, &t_img),
        _ => ColorCalibration::default(),
    };

    let win_info = if selected_title != FULLSCREEN_LABEL {
        find_window_by_title(selected_title)
    } else {
        None
    };

    let profile = if let Some(win) = win_info {
        CalibrationProfile {
            window_title: Some(win.title),
            relative_to_window: true,
            detect_hz,
            recalc_interval_sec,
            drag_hold_ms,
            drag_duration_ms,
            drag_offset_cells_y,
            drag_gain_x,
            drag_gain_y,
            drag_mode,
            board_region: abs_board.offset(-win.region.left, -win.region.top),
            tray_region: abs_tray.offset(-win.region.left, -win.region.top),
            colors,
        }
    } else {
        CalibrationProfile {
            window_title: None,
            relative_to_window: false,
            detect_hz,
            recalc_interval_sec,
            drag_hold_ms,
            drag_duration_ms,
            drag_offset_cells_y,
            drag_gain_x,
            drag_gain_y,
            drag_mode,
            board_region: abs_board,
            tray_region: abs_tray,
            colors,
        }
    };
    let _ = save_profile(&profile, None);
    Some(profile)
}

fn run_capture_and_solve(
    shared: &Arc<Mutex<SharedRuntime>>,
    busy: &Arc<AtomicBool>,
    tx: &Sender<UiMessage>,
    repaint_ctx: &egui::Context,
) {
    if busy
        .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
        .is_err()
    {
        return;
    }

    let result = (|| -> Result<(), String> {
        let (profile, prev_colors) = {
            let guard = shared
                .lock()
                .map_err(|_| "狀態鎖定失敗".to_string())?;
            let Some(p) = guard.profile.clone() else {
                return Ok(());
            };
            let prev = guard.last_colors.unwrap_or(p.colors);
            (p, prev)
        };

        let _ = tx.send(UiMessage::Status(
            "擷取多幀並進行抗模糊辨識中...".to_string(),
        ));
        repaint_ctx.request_repaint();

        let capturer = ScreenCapturer::new();
        let (board_img, tray_img) = capturer.capture_game_pair(&profile, 3)?;

        let active_colors = adaptive_calibrate_colors(&board_img, &tray_img, Some(&prev_colors));
        if let Ok(mut guard) = shared.lock() {
            guard.last_colors = Some(active_colors);
        }

        let detection = BoardDetector::default().detect(&board_img, &active_colors);
        let board_cell_px = board_img.width as f32 / 8.0;
        let tray_shapes = BlockDetector::default().detect_tray(
            &tray_img,
            &active_colors,
            Some(board_cell_px),
        );
        let plan = BlockBlastSolver::default().solve(detection.to_bitboard(), &tray_shapes);

        let _ = tx.send(UiMessage::SolveResult {
            detection,
            tray_shapes,
            plan,
        });
        repaint_ctx.request_repaint();
        Ok(())
    })();

    if let Err(err) = result {
        let _ = tx.send(UiMessage::Status(format!("辨識失敗：{err}")));
        repaint_ctx.request_repaint();
    }

    if let Ok(mut guard) = shared.lock() {
        guard.last_solve_at = Some(Instant::now());
    }
    busy.store(false, Ordering::Release);
}

fn spawn_auto_monitor(
    shared: Arc<Mutex<SharedRuntime>>,
    busy: Arc<AtomicBool>,
    auto_play_running: Arc<AtomicBool>,
    stop_flag: Arc<AtomicBool>,
    tx: Sender<UiMessage>,
    repaint_ctx: egui::Context,
) {
    thread::spawn(move || {
        let capturer = ScreenCapturer::new();
        let mut stability = FrameStabilityDetector::default();

        while !stop_flag.load(Ordering::Relaxed) {
            let (
                auto_enabled,
                profile,
                detect_hz,
                recalc_interval_sec,
                should_reset,
                last_solve_at,
            ) = {
                let Ok(mut guard) = shared.lock() else {
                    thread::sleep(Duration::from_millis(150));
                    continue;
                };
                let reset = guard.reset_stability;
                guard.reset_stability = false;
                (
                    guard.auto_enabled,
                    guard.profile.clone(),
                    guard.detect_hz,
                    guard.recalc_interval_sec,
                    reset,
                    guard.last_solve_at,
                )
            };

            if should_reset {
                stability.reset();
            }

            // 自動拖曳進行中暫停背景辨識與重算，避免被抓起的方塊被誤判並覆蓋目標步驟
            if auto_play_running.load(Ordering::Acquire) {
                stability.reset();
                thread::sleep(Duration::from_millis(120));
                continue;
            }

            if !auto_enabled {
                thread::sleep(Duration::from_millis(120));
                continue;
            }
            let Some(profile) = profile else {
                thread::sleep(Duration::from_millis(150));
                continue;
            };

            let interval_sec = 1.0f64 / (detect_hz as f64).max(0.5);
            stability.stable_seconds = (interval_sec * 1.8).clamp(0.15, 0.40);

            let (board_reg, tray_reg) = capturer.resolve_regions(&profile);
            let left = board_reg.left.min(tray_reg.left);
            let top = board_reg.top.min(tray_reg.top);
            let right = (board_reg.left + board_reg.width).max(tray_reg.left + tray_reg.width);
            let bottom = (board_reg.top + board_reg.height).max(tray_reg.top + tray_reg.height);
            let probe_reg = Region::new(left, top, right - left, bottom - top);

            if let Ok(probe) = capturer.capture_region(probe_reg) {
                let (should_trigger, msg) = stability.update(&probe, None);
                let is_stable_idle = matches!(msg, "畫面穩定（已同步）" | "畫面無明顯變化");
                let periodic_due = is_stable_idle
                    && recalc_interval_sec > 0.0
                    && last_solve_at
                        .is_some_and(|t| t.elapsed() >= Duration::from_secs_f32(recalc_interval_sec));

                if should_trigger || periodic_due {
                    run_capture_and_solve(&shared, &busy, &tx, &repaint_ctx);
                } else {
                    let _ = tx.send(UiMessage::Status(format!("自動追蹤：{msg}")));
                    repaint_ctx.request_repaint();
                }
            }

            // 以小步休眠讓停止或頻率調整即時生效
            let target_ms = (interval_sec * 1000.0).round() as u64;
            let mut slept = 0u64;
            while slept < target_ms && !stop_flag.load(Ordering::Relaxed) {
                let step = (target_ms - slept).min(50);
                thread::sleep(Duration::from_millis(step));
                slept += step;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn mac_overlay_viewport_id_compiles() {
        let id = egui::ViewportId::from_hash_of("mac_region_selector");
        assert_ne!(id, egui::ViewportId::ROOT);
    }
}
