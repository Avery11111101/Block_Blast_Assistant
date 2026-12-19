//! macOS 啟動權限授權引導面板。

use egui::{Color32, Rounding};

use crate::capture::mac_permissions::MacPermissionStatus;

const BG_PANEL: Color32 = Color32::from_rgb(30, 41, 59);
const TEXT_MUTED: Color32 = Color32::from_rgb(148, 163, 184);

/// 使用者在 macOS 權限引導畫面觸發的動作。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MacPermissionAction {
    None,
    RequestScreenRecording,
    OpenScreenRecordingSettings,
    RequestAccessibility,
    OpenAccessibilitySettings,
    Recheck,
}

/// 繪製 macOS 權限授權引導畫面（未完成授權前阻擋主功能與視窗置頂）。
pub fn draw_mac_permission_gate(
    ui: &mut egui::Ui,
    status: MacPermissionStatus,
    note: Option<&str>,
) -> MacPermissionAction {
    let mut action = MacPermissionAction::None;

    egui::Frame::none()
        .fill(BG_PANEL)
        .rounding(Rounding::same(8.0))
        .inner_margin(egui::Margin::same(14.0))
        .show(ui, |ui| {
            ui.label(
                egui::RichText::new("🔐 macOS 權限授權檢查")
                    .size(16.0)
                    .strong()
                    .color(Color32::WHITE),
            );
            ui.add_space(6.0);
            ui.label(
                egui::RichText::new(
                    "請先完成以下兩項系統權限授權，授權完成後才會啟用辨識、熱鍵與自動操作功能。\n授權期間視窗已暫停最上層置頂，避免遮擋系統授權提示框。",
                )
                .size(12.0)
                .color(TEXT_MUTED),
            );
            ui.add_space(12.0);

            // 1. 螢幕錄製
            action = draw_permission_card(
                ui,
                "1. 螢幕錄製（Screen Recording）",
                "用於擷取遊戲棋盤與下方三塊區域畫面。",
                status.screen_recording,
                "🔐 請求螢幕錄製權限",
                MacPermissionAction::RequestScreenRecording,
                MacPermissionAction::OpenScreenRecordingSettings,
            )
            .or_else_action(action);

            ui.add_space(10.0);

            // 2. 輔助使用
            action = draw_permission_card(
                ui,
                "2. 輔助使用（Accessibility）",
                "用於自動拖曳放置方塊與偵測 F8 / F9 / ESC 快捷鍵。",
                status.accessibility,
                "🔐 請求輔助使用權限",
                MacPermissionAction::RequestAccessibility,
                MacPermissionAction::OpenAccessibilitySettings,
            )
            .or_else_action(action);

            ui.add_space(12.0);

            ui.horizontal(|ui| {
                let recheck_btn = egui::Button::new(
                    egui::RichText::new("🔄 重新檢查權限")
                        .strong()
                        .color(Color32::WHITE),
                )
                .fill(Color32::from_rgb(2, 132, 199));
                if ui.add(recheck_btn).clicked() {
                    action = MacPermissionAction::Recheck;
                }
                ui.label(
                    egui::RichText::new("（系統也會自動偵測授權狀態）")
                        .size(11.0)
                        .color(TEXT_MUTED),
                );
            });

            if let Some(msg) = note {
                ui.add_space(8.0);
                ui.label(
                    egui::RichText::new(msg)
                        .size(11.5)
                        .color(Color32::from_rgb(251, 191, 36)),
                );
            }

            ui.add_space(8.0);
            ui.label(
                egui::RichText::new(
                    "💡 提示：macOS 初次開啟「螢幕錄製」權限後，可能需要關閉並重新啟動本 App 才會生效。",
                )
                .size(11.0)
                .color(TEXT_MUTED),
            );
        });

    action
}

fn draw_permission_card(
    ui: &mut egui::Ui,
    title: &str,
    desc: &str,
    granted: bool,
    request_label: &str,
    request_action: MacPermissionAction,
    settings_action: MacPermissionAction,
) -> MacPermissionAction {
    let mut action = MacPermissionAction::None;

    egui::Frame::none()
        .fill(Color32::from_rgb(15, 23, 42))
        .rounding(Rounding::same(6.0))
        .inner_margin(egui::Margin::same(10.0))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(title).size(13.0).strong().color(Color32::WHITE));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if granted {
                        ui.label(
                            egui::RichText::new("✅ 已授權")
                                .size(12.0)
                                .strong()
                                .color(Color32::from_rgb(74, 222, 128)),
                        );
                    } else {
                        ui.label(
                            egui::RichText::new("⚠️ 尚未授權")
                                .size(12.0)
                                .strong()
                                .color(Color32::from_rgb(251, 191, 36)),
                        );
                    }
                });
            });

            ui.add_space(4.0);
            ui.label(egui::RichText::new(desc).size(11.5).color(TEXT_MUTED));

            if !granted {
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let req_btn = egui::Button::new(
                        egui::RichText::new(request_label)
                            .size(12.0)
                            .strong()
                            .color(Color32::WHITE),
                    )
                    .fill(Color32::from_rgb(22, 163, 74));
                    if ui.add(req_btn).clicked() {
                        action = request_action;
                    }

                    if ui.button("⚙️ 開啟系統設定").clicked() {
                        action = settings_action;
                    }
                });
            }
        });

    action
}

trait ActionExt {
    fn or_else_action(self, prev: MacPermissionAction) -> MacPermissionAction;
}

impl ActionExt for MacPermissionAction {
    fn or_else_action(self, prev: MacPermissionAction) -> MacPermissionAction {
        if self != MacPermissionAction::None {
            self
        } else {
            prev
        }
    }
}
