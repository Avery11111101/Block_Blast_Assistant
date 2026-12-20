//! 精簡圖示化「使用教學」分頁（以視覺卡片與快捷鍵呈現，避免冗長說明文字）。

use egui::{Color32, Rounding, Stroke, Vec2};

const BG_CARD: Color32 = Color32::from_rgb(15, 23, 42);
const TEXT_MUTED: Color32 = Color32::from_rgb(148, 163, 184);
const ACCENT_BLUE: Color32 = Color32::from_rgb(56, 189, 248);
const ACCENT_GREEN: Color32 = Color32::from_rgb(74, 222, 128);
const ACCENT_AMBER: Color32 = Color32::from_rgb(250, 204, 21);

/// 教學面板觸發的快速操作。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TutorialAction {
    None,
    StartRegionSelect,
    OpenCalibrationTab,
}

/// 繪製「使用教學」分頁內容。
pub fn draw_tutorial_panel(ui: &mut egui::Ui, has_profile: bool) -> TutorialAction {
    let mut action = TutorialAction::None;

    ui.label(
        egui::RichText::new("4 步快速上手")
            .size(14.0)
            .strong()
            .color(Color32::WHITE),
    );
    ui.add_space(6.0);

    let step1_done = has_profile;
    draw_step_card(
        ui,
        "1",
        "綁定視窗",
        "選擇遊戲或鏡像視窗（可按 ↻ 刷新）",
        "固定全螢幕座標亦可直接使用，若視窗會移動建議先綁定。",
        ACCENT_BLUE,
        false,
        None,
    );
    ui.add_space(6.0);

    let step2_btn = if draw_step_card(
        ui,
        "2",
        "框選區域",
        "依序框選「8×8 棋盤」與「下方三塊」",
        "只需設定一次，座標與配色會自動儲存到設定檔。",
        if step1_done { ACCENT_GREEN } else { ACCENT_AMBER },
        step1_done,
        Some(if step1_done { "重新框選" } else { "立即框選" }),
    ) {
        true
    } else {
        false
    };
    if step2_btn {
        action = TutorialAction::StartRegionSelect;
    }
    ui.add_space(6.0);

    let step3_btn = draw_step_card(
        ui,
        "3",
        "自動校準",
        "首次框選後自動啟動視覺校準",
        "若覺得拖曳效果不理想，可隨時切換到「校準」分頁改用其他方式（按住校正／範例拖曳）。",
        Color32::from_rgb(45, 212, 191),
        false,
        Some("前往校準"),
    );
    if step3_btn {
        action = TutorialAction::OpenCalibrationTab;
    }
    ui.add_space(6.0);

    draw_step_card(
        ui,
        "4",
        "計算與自動拖曳",
        "F8 計算｜F9 自動追蹤｜開啟自動拖曳",
        "辨識若有誤差，直接點主畫面棋盤格翻轉，或點下方槽位手動修正方塊。",
        Color32::from_rgb(167, 139, 250),
        false,
        None,
    );

    ui.add_space(10.0);
    ui.separator();
    ui.add_space(6.0);

    // 快捷鍵膠囊列
    ui.label(
        egui::RichText::new("快捷鍵")
            .size(12.0)
            .strong()
            .color(TEXT_MUTED),
    );
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        draw_key_chip(ui, "F8", "立即計算");
        draw_key_chip(ui, "F9", "自動追蹤");
        draw_key_chip(ui, "Esc", "停止拖曳／校正");
    });

    ui.add_space(10.0);
    egui::Frame::none()
        .fill(Color32::from_rgb(17, 24, 39))
        .stroke(Stroke::new(1.0_f32, Color32::from_rgb(51, 65, 85)))
        .rounding(Rounding::same(6.0))
        .inner_margin(egui::Margin::same(8.0))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("[提示]").size(11.5).strong().color(Color32::from_rgb(56, 189, 248)));
                ui.label(
                    egui::RichText::new("主畫面提示：滑鼠移到任何按鈕或滑桿上可查看說明。")
                        .size(11.5)
                        .color(TEXT_MUTED),
                );
            });
        });

    action
}

#[allow(clippy::too_many_arguments)]
fn draw_step_card(
    ui: &mut egui::Ui,
    num: &str,
    title: &str,
    subtitle: &str,
    hover_tip: &str,
    accent: Color32,
    done: bool,
    button_label: Option<&str>,
) -> bool {
    let mut clicked = false;
    let frame_resp = egui::Frame::none()
        .fill(BG_CARD)
        .stroke(Stroke::new(1.0_f32, accent.linear_multiply(0.45)))
        .rounding(Rounding::same(8.0))
        .inner_margin(egui::Margin::same(8.0))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(24.0), egui::Sense::hover());
                ui.painter().circle_filled(
                    rect.center(),
                    11.0,
                    accent.linear_multiply(0.22),
                );
                ui.painter().circle_stroke(rect.center(), 11.0, Stroke::new(1.2_f32, accent));
                ui.painter().text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    if done { "✓" } else { num },
                    egui::FontId::proportional(12.5),
                    accent,
                );

                ui.add_space(4.0);
                ui.vertical(|ui| {
                    ui.label(
                        egui::RichText::new(title)
                            .size(12.5)
                            .strong()
                            .color(Color32::WHITE),
                    );
                    ui.label(egui::RichText::new(subtitle).size(11.0).color(TEXT_MUTED));
                });

                if let Some(btn_text) = button_label {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let btn = egui::Button::new(
                            egui::RichText::new(btn_text)
                                .size(11.0)
                                .color(Color32::WHITE),
                        )
                        .fill(accent.linear_multiply(0.55));
                        if ui.add(btn).clicked() {
                            clicked = true;
                        }
                    });
                }
            });
        });
    frame_resp.response.on_hover_text(hover_tip);
    clicked
}

fn draw_key_chip(ui: &mut egui::Ui, key: &str, desc: &str) {
    egui::Frame::none()
        .fill(Color32::from_rgb(30, 41, 59))
        .stroke(Stroke::new(1.0_f32, Color32::from_rgb(71, 85, 105)))
        .rounding(Rounding::same(5.0))
        .inner_margin(egui::Margin::symmetric(7.0, 4.0))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                ui.label(
                    egui::RichText::new(key)
                        .size(11.0)
                        .strong()
                        .color(ACCENT_BLUE),
                );
                ui.label(egui::RichText::new(desc).size(11.0).color(TEXT_MUTED));
            });
        });
}
