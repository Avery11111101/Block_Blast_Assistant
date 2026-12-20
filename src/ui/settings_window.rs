//! 獨立設定與校準 Viewport 視窗（停靠於主視窗右側，不遮擋 8×8 棋盤）。

use egui::{Color32, Pos2, Rounding, Stroke, Vec2, ViewportBuilder, ViewportId};

use crate::automation::drag_debug::DragSessionDebugRecord;
use crate::automation::mouse_drag::AutoDragConfig;
use crate::models::DragMode;
use crate::ui::drag_debug_panel::{
    draw_drag_debug_panel, DragDebugAction, HoldCalibView, ManualTrainingView, VisualCalibView,
};
use crate::ui::tutorial_panel::{draw_tutorial_panel, TutorialAction};

const BG_ROOT: Color32 = Color32::from_rgb(11, 17, 32);
const BG_PANEL: Color32 = Color32::from_rgb(30, 41, 59);
const BG_CARD: Color32 = Color32::from_rgb(15, 23, 42);
const TEXT_MUTED: Color32 = Color32::from_rgb(148, 163, 184);

/// 獨立設定視窗的分頁。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsTab {
    #[default]
    Calibration,
    Tuning,
    Debug,
    Tutorial,
}

impl SettingsTab {
    fn label(self) -> &'static str {
        match self {
            Self::Calibration => "校準",
            Self::Tuning => "參數",
            Self::Debug => "紀錄",
            Self::Tutorial => "教學",
        }
    }
}

/// 傳入設定視窗的可變參數。
pub struct SettingsState<'a> {
    pub open: &'a mut bool,
    pub tab: &'a mut SettingsTab,
    pub auto_interval_sec: &'a mut f32,
    pub recalc_interval_sec: &'a mut f32,
    pub drag_mode: &'a mut DragMode,
    pub drag_hold_ms: &'a mut u64,
    pub drag_duration_ms: &'a mut u64,
    pub drag_offset_cells_y: &'a mut f32,
    pub drag_gain_x: &'a mut f32,
    pub drag_gain_y: &'a mut f32,
    pub drag_debug_enabled: &'a mut bool,
    pub drag_pre_focus_click: &'a mut bool,
}

/// 傳入設定視窗的唯讀執行快照。
pub struct SettingsSnapshot<'a> {
    pub has_profile: bool,
    pub can_run_step: bool,
    pub can_train_manual: bool,
    pub is_dragging: bool,
    pub calibrating_region: bool,
    pub sessions: &'a [DragSessionDebugRecord],
    pub current_config: AutoDragConfig,
    pub last_export_path: Option<&'a str>,
    pub hold_calib: HoldCalibView<'a>,
    pub visual_calib: VisualCalibView<'a>,
    pub training: ManualTrainingView<'a>,
}

/// 設定視窗回傳的操作事件。
pub enum SettingsAction {
    None,
    AutoIntervalChanged,
    RecalcIntervalChanged,
    DragModeChanged(DragMode),
    DragParamChanged,
    StartRegionSelect,
    Debug(DragDebugAction),
}

/// 若 `state.open` 為 true，開啟停靠在主視窗旁邊的獨立作業系統視窗（Viewport）。
pub fn show_settings_viewport(
    ctx: &egui::Context,
    state: SettingsState<'_>,
    snapshot: SettingsSnapshot<'_>,
) -> SettingsAction {
    if !*state.open {
        return SettingsAction::None;
    }

    let mut action = SettingsAction::None;
    let viewport_id = ViewportId::from_hash_of("block_blast_settings_viewport");

    let mut builder = ViewportBuilder::default()
        .with_title("設定與校準")
        .with_inner_size([390.0, 560.0])
        .with_min_inner_size([340.0, 420.0])
        .with_resizable(true);

    // 計算預設停靠位置：主視窗右側 + 8px
    if let Some(outer) = ctx.input(|i| i.viewport().outer_rect) {
        builder = builder.with_position(Pos2::new(outer.right() + 8.0, outer.top()));
    }

    ctx.show_viewport_immediate(viewport_id, builder, |ui_ctx, _class| {
        if ui_ctx.input(|i| i.viewport().close_requested()) {
            *state.open = false;
            return;
        }

        egui::TopBottomPanel::top("settings_tabs_bar")
            .frame(
                egui::Frame::none()
                    .fill(BG_CARD)
                    .inner_margin(egui::Margin::symmetric(8.0, 6.0)),
            )
            .show(ui_ctx, |ui| {
                ui.columns(4, |cols| {
                    let tabs = [
                        SettingsTab::Calibration,
                        SettingsTab::Tuning,
                        SettingsTab::Debug,
                        SettingsTab::Tutorial,
                    ];
                    for (idx, t) in tabs.iter().enumerate() {
                        let active = *state.tab == *t;
                        let btn = egui::Button::new(
                            egui::RichText::new(t.label())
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
                            .add_sized(Vec2::new(cols[idx].available_width(), 28.0), btn)
                            .clicked()
                        {
                            *state.tab = *t;
                        }
                    }
                });
            });

        egui::CentralPanel::default()
            .frame(
                egui::Frame::none()
                    .fill(BG_ROOT)
                    .inner_margin(egui::Margin::same(10.0)),
            )
            .show(ui_ctx, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| match *state.tab {
                        SettingsTab::Calibration => {
                            let act = draw_calibration_tab(ui, &mut *state.drag_mode, &snapshot);
                            if !matches!(act, SettingsAction::None) {
                                action = act;
                            }
                        }
                        SettingsTab::Tuning => {
                            let act = draw_tuning_tab(
                                ui,
                                state.auto_interval_sec,
                                state.recalc_interval_sec,
                                state.drag_hold_ms,
                                state.drag_duration_ms,
                                state.drag_offset_cells_y,
                                state.drag_gain_x,
                                state.drag_gain_y,
                            );
                            if !matches!(act, SettingsAction::None) {
                                action = act;
                            }
                        }
                        SettingsTab::Debug => {
                            let dbg_act = draw_drag_debug_panel(
                                ui,
                                state.drag_debug_enabled,
                                state.drag_pre_focus_click,
                                state.drag_mode,
                                snapshot.can_run_step,
                                snapshot.can_train_manual,
                                snapshot.is_dragging,
                                snapshot.sessions,
                                snapshot.current_config,
                                snapshot.last_export_path,
                                snapshot.hold_calib,
                                snapshot.visual_calib,
                                snapshot.training,
                                false,
                            );
                            if !matches!(dbg_act, DragDebugAction::None) {
                                action = SettingsAction::Debug(dbg_act);
                            }
                        }
                        SettingsTab::Tutorial => match draw_tutorial_panel(ui, snapshot.has_profile)
                        {
                            TutorialAction::None => {}
                            TutorialAction::StartRegionSelect => {
                                action = SettingsAction::StartRegionSelect;
                            }
                            TutorialAction::OpenCalibrationTab => {
                                *state.tab = SettingsTab::Calibration;
                            }
                        },
                    });
            });
    });

    action
}

fn draw_calibration_tab(
    ui: &mut egui::Ui,
    drag_mode: &mut DragMode,
    snapshot: &SettingsSnapshot<'_>,
) -> SettingsAction {
    let mut action = SettingsAction::None;

    // 拖曳模式選擇
    egui::Frame::none()
        .fill(BG_CARD)
        .rounding(Rounding::same(8.0))
        .inner_margin(egui::Margin::same(10.0))
        .show(ui, |ui| {
            ui.label(
                egui::RichText::new("拖曳模式")
                    .size(12.0)
                    .strong()
                    .color(TEXT_MUTED),
            )
            .on_hover_text("選擇自動拖曳時的定位方式");
            ui.add_space(4.0);
            ui.columns(2, |cols| {
                let prev = *drag_mode;
                let closed_active = *drag_mode == DragMode::VisualClosedLoop;
                let closed_btn = egui::Button::new(
                    egui::RichText::new(DragMode::VisualClosedLoop.label())
                        .size(11.5)
                        .color(if closed_active { Color32::WHITE } else { TEXT_MUTED }),
                )
                .fill(if closed_active {
                    Color32::from_rgb(13, 148, 136)
                } else {
                    BG_PANEL
                });
                if cols[0]
                    .add_sized(Vec2::new(cols[0].available_width(), 30.0), closed_btn)
                    .on_hover_text("抓起方塊後即時追蹤位置與大小，邊移動邊對齊目標格放下")
                    .clicked()
                {
                    *drag_mode = DragMode::VisualClosedLoop;
                }

                let open_active = *drag_mode == DragMode::FastOpenLoop;
                let open_btn = egui::Button::new(
                    egui::RichText::new(DragMode::FastOpenLoop.label())
                        .size(11.5)
                        .color(if open_active { Color32::WHITE } else { TEXT_MUTED }),
                )
                .fill(if open_active {
                    Color32::from_rgb(2, 132, 199)
                } else {
                    BG_PANEL
                });
                if cols[1]
                    .add_sized(Vec2::new(cols[1].available_width(), 30.0), open_btn)
                    .on_hover_text("直接依校準後的倍率與偏移一次平滑拖曳完成，速度較快")
                    .clicked()
                {
                    *drag_mode = DragMode::FastOpenLoop;
                }

                if *drag_mode != prev {
                    action = SettingsAction::DragModeChanged(*drag_mode);
                }
            });
        });

    ui.add_space(8.0);

    // 區域重新框選
    if draw_calib_card(
        ui,
        "遊戲區域框選",
        "重新指定 8×8 棋盤與下方三槽位位置",
        if snapshot.has_profile {
            "已設定"
        } else {
            "未設定"
        },
        if snapshot.has_profile {
            Color32::from_rgb(74, 222, 128)
        } else {
            Color32::from_rgb(250, 204, 21)
        },
        "重新框選",
        !snapshot.calibrating_region && !snapshot.is_dragging,
        Color32::from_rgb(2, 132, 199),
        None,
        "點後依序在畫面上框選「8×8 棋盤」與「下方三塊區域」",
        None,
    )
    .0
    {
        action = SettingsAction::StartRegionSelect;
    }

    ui.add_space(6.0);

    // 1. 視覺自動校正（推薦）
    let visual_status = if snapshot.visual_calib.active {
        format!(
            "進行中 {}/{}",
            snapshot.visual_calib.completed, snapshot.visual_calib.total
        )
    } else if snapshot.visual_calib.last_error.is_some() {
        "上次未完成".to_string()
    } else {
        "推薦".to_string()
    };
    let visual_subtitle = if snapshot.visual_calib.active {
        snapshot
            .visual_calib
            .phase_message
            .unwrap_or("自動抓取 2 塊方塊對齊並擬合參數")
    } else if let Some(err) = snapshot.visual_calib.last_error {
        err
    } else {
        snapshot
            .visual_calib
            .phase_message
            .unwrap_or("自動抓取 2 塊方塊對齊並擬合參數")
    };
    let visual_btn_text = if snapshot.visual_calib.active {
        "取消校正 (Esc)"
    } else {
        "開始自動校正"
    };
    let visual_enabled = snapshot.visual_calib.active
        || (snapshot.can_train_manual
            && !snapshot.is_dragging
            && !snapshot.hold_calib.active
            && !snapshot.training.active);
    let visual_accent = if !snapshot.visual_calib.active && snapshot.visual_calib.last_error.is_some() {
        Color32::from_rgb(245, 158, 11)
    } else {
        Color32::from_rgb(45, 212, 191)
    };
    if draw_calib_card(
        ui,
        "視覺自動校正",
        visual_subtitle,
        &visual_status,
        visual_accent,
        visual_btn_text,
        visual_enabled,
        if snapshot.visual_calib.active {
            Color32::from_rgb(220, 38, 38)
        } else {
            Color32::from_rgb(13, 148, 136)
        },
        if snapshot.visual_calib.active && snapshot.visual_calib.total > 0 {
            Some(snapshot.visual_calib.completed as f32 / snapshot.visual_calib.total as f32)
        } else {
            None
        },
        "全自動抓取並晃動對齊 2 塊不同象限方塊，落地驗證後自動擬合倍率與偏移",
        None,
    )
    .0
    {
        action = SettingsAction::Debug(if snapshot.visual_calib.active {
            DragDebugAction::CancelVisualCalibration
        } else {
            DragDebugAction::StartVisualCalibration
        });
    }

    ui.add_space(6.0);

    // 2. 按住不放校正
    let hold_status = if snapshot.hold_calib.active {
        format!(
            "停靠 {}/{}",
            snapshot.hold_calib.stop_index, snapshot.hold_calib.total_stops
        )
    } else {
        "高精度".to_string()
    };
    let hold_btn_text = if snapshot.hold_calib.active {
        "取消校正 (Esc)"
    } else {
        "按住不放校正"
    };
    let hold_enabled = snapshot.hold_calib.active
        || (snapshot.can_train_manual
            && !snapshot.is_dragging
            && !snapshot.visual_calib.active
            && !snapshot.training.active);
    if draw_calib_card(
        ui,
        "⚓ 按住不放校正",
        snapshot
            .hold_calib
            .message
            .unwrap_or("停在右下→上→左上量測倍率"),
        &hold_status,
        Color32::from_rgb(251, 146, 60),
        hold_btn_text,
        hold_enabled,
        if snapshot.hold_calib.active {
            Color32::from_rgb(220, 38, 38)
        } else {
            Color32::from_rgb(217, 119, 6)
        },
        if snapshot.hold_calib.active {
            Some(snapshot.hold_calib.hold_progress.clamp(0.0, 1.0))
        } else {
            None
        },
        "全程按住方塊不放，依序停在右下角→垂直上移→左上角；以最右下突出格精準量測間距與倍率，完成後自動切至絕對位置直達",
        None,
    )
    .0
    {
        action = SettingsAction::Debug(if snapshot.hold_calib.active {
            DragDebugAction::CancelHoldCalibration
        } else {
            DragDebugAction::StartHoldCalibration
        });
    }

    ui.add_space(6.0);

    // 3. 人工拖曳訓練
    let manual_status = if snapshot.training.active {
        format!(
            "範例 {}/{}",
            snapshot.training.samples.len(),
            snapshot.training.target_count
        )
    } else {
        "手動".to_string()
    };
    let manual_btn_text = if snapshot.training.active {
        "取消訓練"
    } else {
        "開始範例拖曳"
    };
    let manual_enabled = snapshot.training.active
        || (snapshot.can_train_manual
            && !snapshot.is_dragging
            && !snapshot.visual_calib.active
            && !snapshot.hold_calib.active);
    let extra_apply = if snapshot.training.active && !snapshot.training.samples.is_empty() {
        Some(format!("套用 ({})", snapshot.training.samples.len()))
    } else {
        None
    };
    let (manual_clicked, apply_clicked) = draw_calib_card(
        ui,
        "🎓 人工拖曳訓練",
        snapshot
            .training
            .hint
            .unwrap_or("親自示範 3 次拖曳，系統自動學習"),
        &manual_status,
        Color32::from_rgb(167, 139, 250),
        manual_btn_text,
        manual_enabled,
        if snapshot.training.active {
            Color32::from_rgb(220, 38, 38)
        } else {
            Color32::from_rgb(124, 58, 237)
        },
        if snapshot.training.active && snapshot.training.target_count > 0 {
            Some(snapshot.training.samples.len() as f32 / snapshot.training.target_count as f32)
        } else {
            None
        },
        "由你親自把方塊拖曳到指定棋盤位置 3 次作為範例，系統自動量測偏移與倍率",
        extra_apply.as_deref(),
    );
    if manual_clicked {
        action = SettingsAction::Debug(if snapshot.training.active {
            DragDebugAction::CancelManualTraining
        } else {
            DragDebugAction::StartManualTraining
        });
    } else if apply_clicked {
        action = SettingsAction::Debug(DragDebugAction::ApplyManualTraining);
    }

    if !snapshot.can_train_manual {
        ui.add_space(6.0);
        ui.label(
            egui::RichText::new("請先框選區域並辨識出至少 1 塊方塊")
                .size(11.0)
                .color(Color32::from_rgb(250, 204, 21)),
        );
    }

    action
}

#[allow(clippy::too_many_arguments)]
fn draw_calib_card(
    ui: &mut egui::Ui,
    title: &str,
    subtitle: &str,
    badge: &str,
    accent: Color32,
    button_label: &str,
    enabled: bool,
    btn_fill: Color32,
    progress: Option<f32>,
    hover_tip: &str,
    extra_btn_label: Option<&str>,
) -> (bool, bool) {
    let mut primary_clicked = false;
    let mut extra_clicked = false;
    let resp = egui::Frame::none()
        .fill(BG_CARD)
        .stroke(Stroke::new(1.0_f32, accent.linear_multiply(0.35)))
        .rounding(Rounding::same(8.0))
        .inner_margin(egui::Margin::same(10.0))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(title)
                        .size(12.5)
                        .strong()
                        .color(Color32::WHITE),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    egui::Frame::none()
                        .fill(accent.linear_multiply(0.18))
                        .rounding(Rounding::same(4.0))
                        .inner_margin(egui::Margin::symmetric(6.0, 2.0))
                        .show(ui, |ui| {
                            ui.label(egui::RichText::new(badge).size(10.5).color(accent));
                        });
                });
            });

            ui.label(egui::RichText::new(subtitle).size(11.0).color(TEXT_MUTED));

            if let Some(p) = progress {
                ui.add_space(4.0);
                ui.add(egui::ProgressBar::new(p).desired_height(6.0));
            }

            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let btn = egui::Button::new(
                    egui::RichText::new(button_label)
                        .size(11.5)
                        .strong()
                        .color(Color32::WHITE),
                )
                .fill(btn_fill);
                if ui.add_enabled(enabled, btn).clicked() {
                    primary_clicked = true;
                }

                if let Some(extra_label) = extra_btn_label {
                    let ebtn = egui::Button::new(
                        egui::RichText::new(extra_label)
                            .size(11.0)
                            .color(Color32::WHITE),
                    )
                    .fill(Color32::from_rgb(22, 163, 74));
                    if ui.add(ebtn).clicked() {
                        extra_clicked = true;
                    }
                }
            });
        });

    resp.response.on_hover_text(hover_tip);
    (primary_clicked, extra_clicked)
}

#[allow(clippy::too_many_arguments)]
fn draw_tuning_tab(
    ui: &mut egui::Ui,
    auto_interval_sec: &mut f32,
    recalc_interval_sec: &mut f32,
    drag_hold_ms: &mut u64,
    drag_duration_ms: &mut u64,
    drag_offset_cells_y: &mut f32,
    drag_gain_x: &mut f32,
    drag_gain_y: &mut f32,
) -> SettingsAction {
    let mut action = SettingsAction::None;

    // 偵測與計算
    egui::Frame::none()
        .fill(BG_CARD)
        .rounding(Rounding::same(8.0))
        .inner_margin(egui::Margin::same(10.0))
        .show(ui, |ui| {
            ui.label(
                egui::RichText::new("偵測與計算")
                    .size(12.0)
                    .strong()
                    .color(Color32::WHITE),
            );
            ui.add_space(6.0);

            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("追蹤間隔").size(11.5).color(TEXT_MUTED))
                    .on_hover_text("自動追蹤模式下，每隔幾秒擷取並檢查畫面是否穩定");
                let slider = egui::Slider::new(auto_interval_sec, 0.1..=2.0)
                    .step_by(0.05)
                    .show_value(false);
                if ui.add(slider).changed() {
                    *auto_interval_sec = auto_interval_sec.clamp(0.1, 2.0);
                    action = SettingsAction::AutoIntervalChanged;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        egui::RichText::new(format!("{:.2} 秒", *auto_interval_sec))
                            .strong()
                            .color(Color32::from_rgb(56, 189, 248)),
                    );
                });
            });

            ui.add_space(4.0);

            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("定期重算").size(11.5).color(TEXT_MUTED))
                    .on_hover_text("即使畫面沒變，每隔幾秒強制重新計算一次（設為 0 關閉）");
                let slider = egui::Slider::new(recalc_interval_sec, 0.0..=15.0)
                    .step_by(0.5)
                    .show_value(false);
                if ui.add(slider).changed() {
                    *recalc_interval_sec = recalc_interval_sec.clamp(0.0, 15.0);
                    action = SettingsAction::RecalcIntervalChanged;
                }
                let text = if *recalc_interval_sec <= 0.0 {
                    "關閉".to_string()
                } else {
                    format!("{:.1} 秒", *recalc_interval_sec)
                };
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        egui::RichText::new(text)
                            .strong()
                            .color(Color32::from_rgb(74, 222, 128)),
                    );
                });
            });
        });

    ui.add_space(8.0);

    // 拖曳參數
    egui::Frame::none()
        .fill(BG_CARD)
        .rounding(Rounding::same(8.0))
        .inner_margin(egui::Margin::same(10.0))
        .show(ui, |ui| {
            ui.label(
                egui::RichText::new("拖曳手感")
                    .size(12.0)
                    .strong()
                    .color(Color32::WHITE),
            );
            ui.add_space(6.0);

            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("長壓放大").size(11.5).color(TEXT_MUTED))
                    .on_hover_text("抓起方塊後先按住不動的時間，確保方塊放大至棋盤比例再開始移動");
                let mut hold_f = *drag_hold_ms as f32;
                if ui
                    .add(
                        egui::Slider::new(&mut hold_f, 60.0..=400.0)
                            .step_by(10.0)
                            .suffix(" ms"),
                    )
                    .changed()
                {
                    *drag_hold_ms = hold_f.round() as u64;
                    action = SettingsAction::DragParamChanged;
                }
            });

            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("移動速度").size(11.5).color(TEXT_MUTED))
                    .on_hover_text("數值越大移動越慢、每幀等待越久（利於鏡像畫面穩定與視覺追蹤）");
                let mut dur_f = *drag_duration_ms as f32;
                if ui
                    .add(
                        egui::Slider::new(&mut dur_f, 120.0..=1200.0)
                            .step_by(20.0)
                            .suffix(" ms"),
                    )
                    .changed()
                {
                    *drag_duration_ms = dur_f.round() as u64;
                    action = SettingsAction::DragParamChanged;
                }
            });

            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("拖曳偏移").size(11.5).color(TEXT_MUTED))
                    .on_hover_text("手指按住方塊時的垂直補償格數（負值代表方塊會浮在游標上方）");
                if ui
                    .add(
                        egui::Slider::new(drag_offset_cells_y, -4.0..=1.0)
                            .step_by(0.1)
                            .suffix(" 格"),
                    )
                    .changed()
                {
                    action = SettingsAction::DragParamChanged;
                }
            });

            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("水平倍率").size(11.5).color(TEXT_MUTED))
                    .on_hover_text("滑鼠水平位移對遊戲內方塊移動的放大倍率（快速盲拖模式下生效）");
                if ui
                    .add(
                        egui::Slider::new(drag_gain_x, 0.8..=2.2)
                            .step_by(0.05)
                            .suffix("x"),
                    )
                    .changed()
                {
                    action = SettingsAction::DragParamChanged;
                }
            });

            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("垂直倍率").size(11.5).color(TEXT_MUTED))
                    .on_hover_text("滑鼠垂直位移對遊戲內方塊移動的放大倍率（快速盲拖模式下生效）");
                if ui
                    .add(
                        egui::Slider::new(drag_gain_y, 0.8..=2.2)
                            .step_by(0.05)
                            .suffix("x"),
                    )
                    .changed()
                {
                    action = SettingsAction::DragParamChanged;
                }
            });
        });

    action
}
