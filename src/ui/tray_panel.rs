//! 下方三槽位方塊預覽面板與 5×5 快速手動修正彈窗。

use std::collections::HashSet;

use egui::{Align2, Color32, FontId, Pos2, Rect, Rounding, Sense, Stroke, Vec2};

use crate::models::{BlockShape, SolutionPlan};
use crate::shapes::{find_shape_by_cells, quick_pick_shapes};
use crate::ui::board_canvas::STEP_PALETTE;

const BG_CARD: Color32 = Color32::from_rgb(15, 23, 42);
const TEXT_MUTED: Color32 = Color32::from_rgb(148, 163, 184);
const BORDER_IDLE: Color32 = Color32::from_rgb(51, 65, 85);

/// 5×5 方塊手動編輯器狀態。
#[derive(Debug, Clone)]
pub struct ShapeEditorState {
    pub slot_index: usize,
    pub cells: HashSet<(i32, i32)>,
}

impl ShapeEditorState {
    pub fn open(slot_index: usize, current: Option<&BlockShape>) -> Self {
        let cells = current
            .map(|s| s.cells.iter().copied().collect())
            .unwrap_or_default();
        Self { slot_index, cells }
    }
}

/// 繪製下方三個待放槽位卡片；若使用者點擊任一槽位，回傳該槽位索引以開啟編輯器。
pub fn draw_tray_panel(
    ui: &mut egui::Ui,
    shapes: &[Option<BlockShape>; 3],
    plan: Option<&SolutionPlan>,
) -> Option<usize> {
    let mut clicked_slot = None;

    ui.columns(3, |cols| {
        for idx in 0..3 {
            let ui = &mut cols[idx];
            let shape = shapes[idx].as_ref().filter(|s| s.size() > 0);
            let step_idx = plan.and_then(|p| {
                p.steps
                    .iter()
                    .position(|step| step.slot_index == idx as i32)
            });

            let is_low_conf = shape.is_some_and(|s| s.confidence < 0.70);
            let low_conf_color = Color32::from_rgb(245, 158, 11);

            let (title, title_color, fill, border) = match (shape, step_idx) {
                (None, _) => (
                    format!("槽位 {}（空）", idx + 1),
                    TEXT_MUTED,
                    Color32::from_rgb(71, 85, 105),
                    BORDER_IDLE,
                ),
                (Some(s), Some(si)) => {
                    let (f, b, _) = STEP_PALETTE[si % STEP_PALETTE.len()];
                    let warn = if is_low_conf { " !" } else { "" };
                    (
                        format!(
                            "第 {} 步 · {} ({}%){}",
                            si + 1,
                            s.name,
                            (s.confidence * 100.0) as i32,
                            warn,
                        ),
                        if is_low_conf { low_conf_color } else { b },
                        f,
                        if is_low_conf { low_conf_color } else { b },
                    )
                }
                (Some(s), None) => {
                    let warn = if is_low_conf { " !" } else { "" };
                    (
                        format!(
                            "槽位 {} · {} ({}%){}",
                            idx + 1,
                            s.name,
                            (s.confidence * 100.0) as i32,
                            warn,
                        ),
                        if is_low_conf {
                            low_conf_color
                        } else {
                            Color32::from_rgb(250, 204, 21)
                        },
                        Color32::from_rgb(100, 116, 139),
                        if is_low_conf {
                            low_conf_color
                        } else {
                            Color32::from_rgb(250, 204, 21)
                        },
                    )
                }
            };

            egui::Frame::none()
                .fill(BG_CARD)
                .rounding(Rounding::same(6.0))
                .stroke(Stroke::new(1.2_f32, border))
                .inner_margin(egui::Margin::same(6.0))
                .show(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        ui.label(
                            egui::RichText::new(title)
                                .size(11.5)
                                .strong()
                                .color(title_color),
                        );

                        let preview_size = Vec2::new(108.0, 86.0);
                        let (rect, resp) = ui.allocate_exact_size(preview_size, Sense::click());
                        let painter = ui.painter_at(rect);

                        if let Some(s) = shape {
                            let max_dim = s.width().max(s.height()).max(1) as f32;
                            let px = (70.0 / max_dim).min(18.0);
                            let total_w = s.width() as f32 * px;
                            let total_h = s.height() as f32 * px;
                            let ox = rect.center().x - total_w * 0.5;
                            let oy = rect.center().y - total_h * 0.5;

                            for &(r, c) in &s.cells {
                                let cr = Rect::from_min_size(
                                    Pos2::new(ox + c as f32 * px, oy + r as f32 * px),
                                    Vec2::splat(px),
                                )
                                .shrink(1.0);
                                painter.rect_filled(cr, Rounding::same(2.0), fill);
                                painter.rect_stroke(
                                    cr,
                                    Rounding::same(2.0),
                                    Stroke::new(1.5_f32, border),
                                );
                            }
                        } else {
                            painter.text(
                                rect.center(),
                                Align2::CENTER_CENTER,
                                "點擊新增",
                                FontId::proportional(12.0),
                                Color32::from_rgb(71, 85, 105),
                            );
                        }

                        if resp.clicked() {
                            clicked_slot = Some(idx);
                        }
                    });
                });
        }
    });

    clicked_slot
}

/// 繪製 5×5 方塊手動編輯彈窗。
/// 若使用者按下確認或清空槽位，回傳 `Some((slot_index, new_shape))` 並關閉視窗。
pub fn draw_shape_editor_window(
    ctx: &egui::Context,
    editor_opt: &mut Option<ShapeEditorState>,
) -> Option<(usize, Option<BlockShape>)> {
    let mut confirmed: Option<(usize, Option<BlockShape>)> = None;
    let mut keep_open = true;

    if let Some(editor) = editor_opt.as_mut() {
        let title = format!("修正槽位 {} 方塊", editor.slot_index + 1);
        egui::Window::new(title)
            .collapsible(false)
            .resizable(false)
            .open(&mut keep_open)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label("點擊下方 5×5 格繪製形狀，或點右側常用形狀一鍵套用");
                ui.add_space(6.0);

                ui.horizontal(|ui| {
                    // 左側 5×5 點擊畫布
                    let cell_px = 32.0;
                    let (rect, resp) =
                        ui.allocate_exact_size(Vec2::splat(cell_px * 5.0), Sense::click());
                    let painter = ui.painter_at(rect);
                    painter.rect_filled(rect, Rounding::same(4.0), BG_CARD);

                    for r in 0..5 {
                        for c in 0..5 {
                            let cr = Rect::from_min_size(
                                Pos2::new(
                                    rect.left() + c as f32 * cell_px,
                                    rect.top() + r as f32 * cell_px,
                                ),
                                Vec2::splat(cell_px),
                            )
                            .shrink(2.0);
                            let filled = editor.cells.contains(&(r, c));
                            painter.rect_filled(
                                cr,
                                Rounding::same(3.0),
                                if filled {
                                    Color32::from_rgb(56, 189, 248)
                                } else {
                                    Color32::from_rgb(30, 41, 59)
                                },
                            );
                            painter.rect_stroke(
                                cr,
                                Rounding::same(3.0),
                                Stroke::new(
                                    1.5_f32,
                                    if filled {
                                        Color32::from_rgb(125, 211, 252)
                                    } else {
                                        BORDER_IDLE
                                    },
                                ),
                            );
                        }
                    }

                    if resp.clicked() {
                        if let Some(pos) = resp.interact_pointer_pos() {
                            let c = ((pos.x - rect.left()) / cell_px) as i32;
                            let r = ((pos.y - rect.top()) / cell_px) as i32;
                            if (0..5).contains(&r) && (0..5).contains(&c) {
                                if !editor.cells.remove(&(r, c)) {
                                    editor.cells.insert((r, c));
                                }
                            }
                        }
                    }

                    ui.add_space(8.0);

                    // 右側常用形狀快捷區
                    ui.vertical(|ui| {
                        ui.label(egui::RichText::new("常用形狀").size(11.5).color(TEXT_MUTED));
                        egui::Grid::new("quick_shapes_grid")
                            .spacing(Vec2::new(4.0, 4.0))
                            .show(ui, |ui| {
                                for (i, qshape) in quick_pick_shapes().iter().enumerate() {
                                    if ui
                                        .add_sized(
                                            Vec2::new(52.0, 22.0),
                                            egui::Button::new(&qshape.name),
                                        )
                                        .clicked()
                                    {
                                        editor.cells = qshape.cells.iter().copied().collect();
                                    }
                                    if i % 3 == 2 {
                                        ui.end_row();
                                    }
                                }
                            });
                    });
                });

                ui.add_space(8.0);
                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button("標記空槽位").clicked() {
                        confirmed = Some((editor.slot_index, None));
                    }
                    if ui.button("清空").clicked() {
                        editor.cells.clear();
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .button(
                                egui::RichText::new("套用並重算")
                                    .strong()
                                    .color(Color32::from_rgb(56, 189, 248)),
                            )
                            .clicked()
                        {
                            let new_shape = if editor.cells.is_empty() {
                                None
                            } else {
                                let pts: Vec<(i32, i32)> = editor.cells.iter().copied().collect();
                                Some(
                                    find_shape_by_cells(&pts)
                                        .with_slot(editor.slot_index as i32, Some(1.0)),
                                )
                            };
                            confirmed = Some((editor.slot_index, new_shape));
                        }
                    });
                });
            });
    }

    if !keep_open || confirmed.is_some() {
        *editor_opt = None;
    }
    confirmed
}
