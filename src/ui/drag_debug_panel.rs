//! 自動拖曳訓練 Debug 面板 UI（單步測試、結果標記、自動校準建議與報告匯出）。

use egui::{Color32, Rounding, Vec2};

use crate::automation::drag_debug::{
    suggest_calibrated_config, DragOutcomeTag, DragSessionDebugRecord,
};
use crate::automation::manual_trainer::{ManualDragSample, ManualTrainingTarget};
use crate::automation::mouse_drag::AutoDragConfig;
use crate::automation::visual_servo::CalibrationTarget;
use crate::models::DragMode;

const TEXT_MUTED: Color32 = Color32::from_rgb(148, 163, 184);

/// Debug 面板在單幀中觸發的使用者操作事件。
pub enum DragDebugAction {
    None,
    RunSingleStepTest,
    ExportReport,
    CopyReport,
    RevealExportPath,
    StartVisualCalibration,
    CancelVisualCalibration,
    StartHoldCalibration,
    CancelHoldCalibration,
    StartManualTraining,
    CancelManualTraining,
    ApplyManualTraining,
    DragModeChanged(DragMode),
    TagSession {
        session_id: u64,
        tag: DragOutcomeTag,
    },
    ApplySuggestedConfig {
        config: AutoDragConfig,
        reason: String,
    },
}

/// 按住不放停頓校正面板所需的唯讀顯示快照。
#[derive(Clone, Copy)]
pub struct HoldCalibView<'a> {
    pub active: bool,
    pub stop_index: usize,
    pub total_stops: usize,
    pub shape_name: Option<&'a str>,
    pub anchor_cell: Option<(i32, i32)>,
    pub samples_count: usize,
    pub hold_progress: f32,
    pub message: Option<&'a str>,
}

/// 視覺自動校正面板所需的唯讀顯示快照。
#[derive(Clone, Copy)]
pub struct VisualCalibView<'a> {
    pub active: bool,
    pub completed: usize,
    pub total: usize,
    pub current_target: Option<&'a CalibrationTarget>,
    pub phase_message: Option<&'a str>,
    pub last_error: Option<&'a str>,
}

/// 人工拖曳訓練面板所需的唯讀顯示快照。
#[derive(Clone, Copy)]
pub struct ManualTrainingView<'a> {
    pub active: bool,
    pub target_count: usize,
    pub samples: &'a [ManualDragSample],
    pub current_target: Option<&'a ManualTrainingTarget>,
    pub hint: Option<&'a str>,
}

/// 繪製可折疊的「自動拖曳訓練 Debug」區塊，回傳使用者觸發的操作。
#[allow(clippy::too_many_arguments)]
pub fn draw_drag_debug_panel(
    ui: &mut egui::Ui,
    drag_debug_enabled: &mut bool,
    drag_pre_focus_click: &mut bool,
    drag_mode: &mut DragMode,
    can_run_step: bool,
    can_train_manual: bool,
    is_dragging: bool,
    sessions: &[DragSessionDebugRecord],
    current_config: AutoDragConfig,
    last_export_path: Option<&str>,
    hold_calib: HoldCalibView<'_>,
    visual_calib: VisualCalibView<'_>,
    training: ManualTrainingView<'_>,
    show_calibration_controls: bool,
) -> DragDebugAction {
    let mut action = DragDebugAction::None;

    ui.add_space(4.0);
    egui::CollapsingHeader::new(
        egui::RichText::new("自動拖曳訓練 Debug / Log 匯出")
            .size(12.0)
            .strong()
            .color(Color32::from_rgb(125, 211, 252)),
    )
    .default_open(true)
    .show(ui, |ui| {
        if show_calibration_controls {
            ui.horizontal_wrapped(|ui| {
                ui.label(egui::RichText::new("拖曳模式：").size(11.5).color(TEXT_MUTED));
                let prev_mode = *drag_mode;
                if ui
                    .selectable_label(
                        *drag_mode == DragMode::FastOpenLoop,
                        egui::RichText::new(DragMode::FastOpenLoop.label()).size(11.0),
                    )
                    .clicked()
                {
                    *drag_mode = DragMode::FastOpenLoop;
                }
                if ui
                    .selectable_label(
                        *drag_mode == DragMode::VisualClosedLoop,
                        egui::RichText::new(DragMode::VisualClosedLoop.label()).size(11.0),
                    )
                    .on_hover_text("拖曳中即時追蹤浮空方塊、棋盤邊晃動量測並連續 2 幀對齊才放開")
                    .clicked()
                {
                    *drag_mode = DragMode::VisualClosedLoop;
                }
                if *drag_mode != prev_mode {
                    action = DragDebugAction::DragModeChanged(*drag_mode);
                }
            });
        }

        ui.horizontal_wrapped(|ui| {
            ui.checkbox(
                drag_debug_enabled,
                egui::RichText::new("啟用視覺驗證與 Log 紀錄").size(11.5),
            );
            ui.checkbox(
                drag_pre_focus_click,
                egui::RichText::new("拖曳前點擊喚醒視窗").size(11.5),
            );
        });

        ui.horizontal_wrapped(|ui| {
            if show_calibration_controls {
                let hold_text = if hold_calib.active {
                    format!(
                        "⚓ 校正中 ({}/{})",
                        hold_calib.stop_index, hold_calib.total_stops
                    )
                } else {
                    "⚓ 按住不放校正 (右下→上→左上)".to_string()
                };
                let hold_btn = egui::Button::new(
                    egui::RichText::new(hold_text)
                        .size(11.5)
                        .color(Color32::WHITE),
                )
                .fill(if hold_calib.active {
                    Color32::from_rgb(180, 83, 9)
                } else {
                    Color32::from_rgb(217, 119, 6)
                });
                if !hold_calib.active {
                    if ui
                        .add_enabled(
                            can_train_manual && !is_dragging && !visual_calib.active && !training.active,
                            hold_btn,
                        )
                        .on_hover_text("全程按住方塊不放，依序停在右下角→垂直上移→左上角；以最右下突出格精準量測間距與倍率，完成後自動切至絕對位置直達")
                        .clicked()
                    {
                        action = DragDebugAction::StartHoldCalibration;
                    }
                } else {
                    ui.add_enabled(false, hold_btn);
                    if ui
                        .button(egui::RichText::new("× 取消按住校正 (Esc)").size(11.0))
                        .clicked()
                    {
                        action = DragDebugAction::CancelHoldCalibration;
                    }
                }

                let calib_text = if visual_calib.active {
                    format!("校正中 ({}/{})", visual_calib.completed, visual_calib.total)
                } else {
                    "視覺自動校正 (2塊)".to_string()
                };
                let calib_btn = egui::Button::new(
                    egui::RichText::new(calib_text)
                        .size(11.5)
                        .color(Color32::WHITE),
                )
                .fill(if visual_calib.active {
                    Color32::from_rgb(14, 116, 144)
                } else {
                    Color32::from_rgb(13, 148, 136)
                });
                if !visual_calib.active {
                    if ui
                        .add_enabled(
                            can_train_manual && !is_dragging && !training.active && !hold_calib.active,
                            calib_btn,
                        )
                        .on_hover_text("全自動抓取並晃動對齊 2 塊不同象限方塊，落地驗證後自動擬合倍率與偏移")
                        .clicked()
                    {
                        action = DragDebugAction::StartVisualCalibration;
                    }
                } else {
                    ui.add_enabled(false, calib_btn);
                    if ui
                        .button(egui::RichText::new("× 取消校正 (Esc)").size(11.0))
                        .clicked()
                    {
                        action = DragDebugAction::CancelVisualCalibration;
                    }
                }

                let train_btn_text = if training.active {
                    format!(
                        "🎓 範例中 ({}/{})",
                        training.samples.len(),
                        training.target_count
                    )
                } else {
                    "🎓 範例拖曳 (3次)".to_string()
                };
                let train_btn = egui::Button::new(
                    egui::RichText::new(train_btn_text)
                        .size(11.5)
                        .color(Color32::WHITE),
                )
                .fill(if training.active {
                    Color32::from_rgb(190, 24, 93)
                } else {
                    Color32::from_rgb(124, 58, 237)
                });
                if !training.active {
                    if ui
                        .add_enabled(
                            can_train_manual && !is_dragging && !visual_calib.active && !hold_calib.active,
                            train_btn,
                        )
                        .on_hover_text("由你親自把方塊拖曳到指定棋盤位置 3 次作為範例，系統自動量測偏移與倍率")
                        .clicked()
                    {
                        action = DragDebugAction::StartManualTraining;
                    }
                } else {
                    ui.add_enabled(false, train_btn);
                    if ui
                        .button(egui::RichText::new("× 取消訓練").size(11.0))
                        .clicked()
                    {
                        action = DragDebugAction::CancelManualTraining;
                    }
                    if !training.samples.is_empty()
                        && ui
                            .button(
                                egui::RichText::new(format!("提前套用 ({}筆)", training.samples.len()))
                                    .size(11.0)
                                    .color(Color32::from_rgb(74, 222, 128)),
                            )
                            .clicked()
                    {
                        action = DragDebugAction::ApplyManualTraining;
                    }
                }
            }

            let test_btn = egui::Button::new(
                egui::RichText::new("單步測試 (第1塊)")
                    .size(11.5)
                    .color(Color32::WHITE),
            )
            .fill(Color32::from_rgb(3, 105, 161));
            if ui
                .add_enabled(
                    can_run_step && !is_dragging && !training.active && !visual_calib.active,
                    test_btn,
                )
                .clicked()
            {
                action = DragDebugAction::RunSingleStepTest;
            }

            let export_btn = egui::Button::new(
                egui::RichText::new("匯出 Debug Log")
                    .size(11.5)
                    .color(Color32::WHITE),
            )
            .fill(Color32::from_rgb(51, 65, 85));
            if ui
                .add_enabled(!sessions.is_empty(), export_btn)
                .clicked()
            {
                action = DragDebugAction::ExportReport;
            }

            let copy_btn = egui::Button::new(
                egui::RichText::new("複製報告")
                    .size(11.5)
                    .color(Color32::WHITE),
            )
            .fill(Color32::from_rgb(51, 65, 85));
            if ui
                .add_enabled(!sessions.is_empty(), copy_btn)
                .clicked()
            {
                action = DragDebugAction::CopyReport;
            }
        });

        if hold_calib.active {
            ui.add_space(4.0);
            egui::Frame::none()
                .fill(Color32::from_rgb(56, 36, 12))
                .rounding(Rounding::same(4.0))
                .inner_margin(egui::Margin::same(6.0))
                .show(ui, |ui| {
                    let meta = match (hold_calib.shape_name, hold_calib.anchor_cell) {
                        (Some(name), Some((ar, ac))) => format!(
                            "⚓ 按住不放校正 {}/{}｜方塊 {}｜最右下基準格 ({}, {})｜已採樣 {} 筆",
                            hold_calib.stop_index,
                            hold_calib.total_stops,
                            name,
                            ar,
                            ac,
                            hold_calib.samples_count
                        ),
                        _ => format!(
                            "⚓ 按住不放校正 {}/{}｜已採樣 {} 筆",
                            hold_calib.stop_index, hold_calib.total_stops, hold_calib.samples_count
                        ),
                    };
                    ui.label(
                        egui::RichText::new(meta)
                            .size(11.5)
                            .strong()
                            .color(Color32::from_rgb(253, 224, 71)),
                    );
                    if let Some(msg) = hold_calib.message {
                        ui.label(
                            egui::RichText::new(msg)
                                .size(11.0)
                                .color(Color32::from_rgb(241, 245, 249)),
                        );
                    }
                    if hold_calib.hold_progress > 0.01 {
                        ui.add(
                            egui::ProgressBar::new(hold_calib.hold_progress.clamp(0.0, 1.0))
                                .text(format!("停頓確認 {:.0}%", hold_calib.hold_progress * 100.0)),
                        );
                    }
                });
        }

        if visual_calib.active {
            ui.add_space(4.0);
            egui::Frame::none()
                .fill(Color32::from_rgb(19, 44, 56))
                .rounding(Rounding::same(4.0))
                .inner_margin(egui::Margin::same(6.0))
                .show(ui, |ui| {
                    if let Some(t) = visual_calib.current_target {
                        ui.label(
                            egui::RichText::new(format!(
                                "視覺自動校正 {}/{}：槽位 {} ({}) → 目標格 (第 {} 列, 第 {} 欄)",
                                (visual_calib.completed + 1).min(visual_calib.total),
                                visual_calib.total,
                                t.slot_index + 1,
                                t.shape.name,
                                t.target_row + 1,
                                t.target_col + 1,
                            ))
                            .size(11.5)
                            .strong()
                            .color(Color32::from_rgb(103, 232, 249)),
                        );
                    }
                    if let Some(msg) = visual_calib.phase_message {
                        ui.label(
                            egui::RichText::new(msg)
                                .size(11.0)
                                .color(Color32::from_rgb(226, 232, 240)),
                        );
                    }
                });
        }

        if training.active {
            ui.add_space(4.0);
            egui::Frame::none()
                .fill(Color32::from_rgb(49, 16, 47))
                .rounding(Rounding::same(4.0))
                .inner_margin(egui::Margin::same(6.0))
                .show(ui, |ui| {
                    if let Some(t) = training.current_target {
                        ui.label(
                            egui::RichText::new(format!(
                                "第 {}/{} 次：請人工將【槽位 {} ({})】拖到棋盤粉紅「目標」格 (第 {} 列, 第 {} 欄)",
                                training.samples.len() + 1,
                                training.target_count,
                                t.slot_index + 1,
                                t.shape.name,
                                t.target_row + 1,
                                t.target_col + 1,
                            ))
                            .size(11.5)
                            .strong()
                            .color(Color32::from_rgb(249, 168, 212)),
                        );
                    } else {
                        ui.label(
                            egui::RichText::new("正在等待或辨識下一組可拖曳方塊...")
                                .size(11.0)
                                .color(Color32::from_rgb(250, 204, 21)),
                        );
                    }
                    if let Some(h) = training.hint {
                        ui.label(
                            egui::RichText::new(h)
                                .size(10.5)
                                .color(Color32::from_rgb(226, 232, 240)),
                        );
                    }
                    for (i, s) in training.samples.iter().enumerate() {
                        ui.label(
                            egui::RichText::new(format!(
                                "  樣本 #{} [{}]：offset_y={:+.2}格 | hold={}ms | drag={}ms{}",
                                i + 1,
                                s.shape_name,
                                s.offset_cells_y,
                                s.hold_ms,
                                s.duration_ms,
                                if s.used_actual_cells { "" } else { " (消排推算)" }
                            ))
                            .size(10.0)
                            .color(Color32::from_rgb(167, 243, 208)),
                        );
                    }
                });
        }

        if let Some(path) = last_export_path {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    egui::RichText::new(format!("已匯出：{path}"))
                        .size(10.5)
                        .color(Color32::from_rgb(74, 222, 128)),
                );
                if ui
                    .button(egui::RichText::new("打開所在位置").size(10.5))
                    .clicked()
                {
                    action = DragDebugAction::RevealExportPath;
                }
            });
        }

        if let Some(latest) = sessions.first() {
            ui.add_space(4.0);
            egui::Frame::none()
                .fill(Color32::from_rgb(15, 23, 42))
                .rounding(Rounding::same(4.0))
                .inner_margin(egui::Margin::same(6.0))
                .show(ui, |ui| {
                    ui.label(
                        egui::RichText::new(format!(
                            "最近測試 (#{})：完成 {}/{} 步｜目前標記：{}",
                            latest.session_id % 100_000,
                            latest.completed_steps,
                            latest.total_planned_steps,
                            latest.user_tag.label()
                        ))
                        .size(11.0)
                        .color(Color32::from_rgb(226, 232, 240)),
                    );

                    if let Some(ref err) = latest.error {
                        ui.label(
                            egui::RichText::new(format!("中斷原因：{err}"))
                                .size(10.5)
                                .color(Color32::from_rgb(248, 113, 113)),
                        );
                    }
                    if let Some(st) = latest.steps.first() {
                        ui.label(
                            egui::RichText::new(format!(
                                "第1步 [{}] 槽位清空={:?}｜偏差 dRow={:?} dCol={:?}",
                                st.shape_name,
                                st.tray_emptied,
                                st.estimated_delta_row,
                                st.estimated_delta_col
                            ))
                            .size(10.5)
                            .color(TEXT_MUTED),
                        );
                        if let Some(ref reason) = st.failure_reason {
                            ui.label(
                                egui::RichText::new(format!("步驟狀態：{reason}"))
                                    .size(10.5)
                                    .color(Color32::from_rgb(251, 191, 36)),
                            );
                        }
                    }

                    ui.add_space(3.0);
                    ui.label(
                        egui::RichText::new("標記本次結果（供分析與自動訓練）：")
                            .size(10.5)
                            .color(TEXT_MUTED),
                    );
                    ui.horizontal_wrapped(|ui| {
                        let tags = [
                            (DragOutcomeTag::Success, "成功"),
                            (DragOutcomeTag::MissedGrab, "沒抓到"),
                            (DragOutcomeTag::DroppedEarly, "半路掉"),
                            (DragOutcomeTag::OffsetTooHigh, "放太高"),
                            (DragOutcomeTag::OffsetTooLow, "放太低"),
                        ];
                        for (tag, label) in tags {
                            let selected = latest.user_tag == tag;
                            let btn = egui::Button::new(
                                egui::RichText::new(label).size(10.5).color(if selected {
                                    Color32::WHITE
                                } else {
                                    Color32::from_rgb(203, 213, 225)
                                }),
                            )
                            .min_size(Vec2::new(0.0, 22.0))
                            .fill(if selected {
                                Color32::from_rgb(2, 132, 199)
                            } else {
                                Color32::from_rgb(30, 41, 59)
                            });
                            if ui.add(btn).clicked() {
                                action = DragDebugAction::TagSession {
                                    session_id: latest.session_id,
                                    tag,
                                };
                            }
                        }
                    });
                });

            if let Some((suggested, reason)) = suggest_calibrated_config(sessions, current_config) {
                ui.add_space(4.0);
                let apply_btn = egui::Button::new(
                    egui::RichText::new("套用自動訓練建議參數")
                        .size(11.0)
                        .color(Color32::WHITE),
                )
                .fill(Color32::from_rgb(5, 150, 105));
                if ui.add(apply_btn).on_hover_text(&reason).clicked() {
                    action = DragDebugAction::ApplySuggestedConfig {
                        config: suggested,
                        reason,
                    };
                }
            }
        } else {
            ui.label(
                egui::RichText::new("尚無拖曳測試紀錄，請先辨識棋盤後按「單步測試」")
                    .size(10.5)
                    .color(TEXT_MUTED),
            );
        }
    });

    action
}
