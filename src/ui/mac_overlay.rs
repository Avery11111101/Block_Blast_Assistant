//! macOS 等比縮放截圖預覽與螢幕座標轉換器。
//!
//! 將主螢幕截圖依原始長寬比等比縮小顯示於獨立預覽視窗，
//! 使用者在預覽畫面上框選後，再等比放大還原為真實螢幕邏輯座標，
//! 徹底避免全螢幕視窗被選單列或 Dock 擠壓導致畫面上下壓扁與座標偏移。

use crate::models::Region;
use eframe::egui::{self, Color32, Rounding, Stroke};

/// 預覽視窗頂部工具列預留高度（邏輯像素）。
const TOOLBAR_RESERVED_HEIGHT: f32 = 52.0;

/// 預覽畫面周圍留白邊距（邏輯像素）。
const PREVIEW_PADDING: f32 = 10.0;

/// 最小有效框選尺寸（真實螢幕邏輯像素）。
const MIN_SCREEN_SELECTION_PX: i32 = 20;

/// macOS 截圖預覽框選狀態。
pub struct MacOverlayCalibration {
    pub step: u8,
    pub drag_start: Option<egui::Pos2>,
    pub drag_current: Option<egui::Pos2>,
    pub board_region: Option<Region>,
    pub restore_auto: bool,
    pub screen_bounds: Option<Region>,
    pub bg_texture: Option<egui::TextureHandle>,
    pub capture_error: Option<String>,
    pub viewport_initialized: bool,
}

/// 框選視窗結束時的回傳結果：`(棋盤區域, 三塊區域, 是否恢復自動追蹤)`。
pub type OverlayFinishResult = (Option<Region>, Option<Region>, bool);

/// 計算等比縮小後的預覽視窗初始位置與尺寸 `[pos, size]`。
///
/// 保留約 78% 螢幕空間並留出標題列與工具列高度，避免觸及 macOS 選單列與 Dock 限制。
pub fn compute_preview_window_layout(bounds: Region) -> ([f32; 2], [f32; 2]) {
    let src_w = bounds.width.max(1) as f32;
    let src_h = bounds.height.max(1) as f32;

    let max_img_w = (src_w * 0.78).min(1360.0).max(src_w.min(640.0));
    let max_img_h = (src_h * 0.76).min(860.0).max(src_h.min(400.0));
    let scale = (max_img_w / src_w).min(max_img_h / src_h).min(1.0);

    let win_w = (src_w * scale + PREVIEW_PADDING * 2.0).round();
    let win_h = (src_h * scale + TOOLBAR_RESERVED_HEIGHT + PREVIEW_PADDING * 2.0).round();

    let pos_x = bounds.left as f32 + ((src_w - win_w) * 0.5).max(0.0);
    let pos_y = bounds.top as f32 + ((src_h - win_h) * 0.5).max(28.0);
    ([pos_x, pos_y], [win_w, win_h])
}

/// 在可用區域 `available` 內，依 `source_w × source_h` 的原始長寬比計算最大置中矩形。
pub fn fit_aspect_rect(available: egui::Rect, source_w: f32, source_h: f32) -> egui::Rect {
    let avail_w = available.width().max(1.0);
    let avail_h = available.height().max(1.0);
    let sw = source_w.max(1.0);
    let sh = source_h.max(1.0);

    let scale = (avail_w / sw).min(avail_h / sh);
    let draw_w = sw * scale;
    let draw_h = sh * scale;

    egui::Rect::from_center_size(available.center(), egui::vec2(draw_w, draw_h))
}

/// 將指標座標限制於指定矩形範圍內。
#[inline]
pub fn clamp_pos_to_rect(pos: egui::Pos2, rect: egui::Rect) -> egui::Pos2 {
    egui::pos2(
        pos.x.clamp(rect.min.x, rect.max.x),
        pos.y.clamp(rect.min.y, rect.max.y),
    )
}

/// 將預覽圖上的選取矩形等比放大還原為真實螢幕邏輯座標 `Region`。
///
/// 若換算後寬或高小於 `20` 邏輯像素，回傳 `None` 避免誤觸。
pub fn map_preview_rect_to_screen(
    selection: egui::Rect,
    display_rect: egui::Rect,
    screen_bounds: Region,
) -> Option<Region> {
    let dw = display_rect.width();
    let dh = display_rect.height();
    if dw <= 1.0 || dh <= 1.0 || screen_bounds.width <= 0 || screen_bounds.height <= 0 {
        return None;
    }

    let u0 = ((selection.min.x - display_rect.min.x) / dw).clamp(0.0, 1.0);
    let v0 = ((selection.min.y - display_rect.min.y) / dh).clamp(0.0, 1.0);
    let u1 = ((selection.max.x - display_rect.min.x) / dw).clamp(0.0, 1.0);
    let v1 = ((selection.max.y - display_rect.min.y) / dh).clamp(0.0, 1.0);

    let abs_x0 = screen_bounds.left as f32 + u0 * screen_bounds.width as f32;
    let abs_y0 = screen_bounds.top as f32 + v0 * screen_bounds.height as f32;
    let abs_x1 = screen_bounds.left as f32 + u1 * screen_bounds.width as f32;
    let abs_y1 = screen_bounds.top as f32 + v1 * screen_bounds.height as f32;

    let left = abs_x0.round() as i32;
    let top = abs_y0.round() as i32;
    let right = abs_x1.round() as i32;
    let bottom = abs_y1.round() as i32;
    let width = right - left;
    let height = bottom - top;

    if width >= MIN_SCREEN_SELECTION_PX && height >= MIN_SCREEN_SELECTION_PX {
        Some(Region::new(left, top, width, height))
    } else {
        None
    }
}

/// 將真實螢幕座標 `Region` 映射回預覽圖上的顯示矩形（用於繪製已選棋盤標記）。
pub fn map_screen_region_to_preview(
    region: Region,
    display_rect: egui::Rect,
    screen_bounds: Region,
) -> egui::Rect {
    let sw = screen_bounds.width.max(1) as f32;
    let sh = screen_bounds.height.max(1) as f32;

    let u0 = ((region.left - screen_bounds.left) as f32 / sw).clamp(0.0, 1.0);
    let v0 = ((region.top - screen_bounds.top) as f32 / sh).clamp(0.0, 1.0);
    let u1 = ((region.left + region.width - screen_bounds.left) as f32 / sw).clamp(0.0, 1.0);
    let v1 = ((region.top + region.height - screen_bounds.top) as f32 / sh).clamp(0.0, 1.0);

    egui::Rect::from_min_max(
        egui::pos2(
            display_rect.min.x + u0 * display_rect.width(),
            display_rect.min.y + v0 * display_rect.height(),
        ),
        egui::pos2(
            display_rect.min.x + u1 * display_rect.width(),
            display_rect.min.y + v1 * display_rect.height(),
        ),
    )
}

/// 繪製並處理 macOS 等比縮放截圖預覽框選視窗；若已完成或取消則回傳 `Some(OverlayFinishResult)`。
pub fn show_mac_overlay_viewport(
    ctx: &egui::Context,
    overlay: &mut MacOverlayCalibration,
) -> Option<OverlayFinishResult> {
    let mut finish_with: Option<OverlayFinishResult> = None;
    let viewport_id = egui::ViewportId::from_hash_of("mac_region_selector");

    let mut builder = egui::ViewportBuilder::default()
        .with_title("螢幕框選校準（等比縮放預覽）")
        .with_always_on_top();

    if !overlay.viewport_initialized {
        if let Some(bounds) = overlay.screen_bounds {
            let (pos, size) = compute_preview_window_layout(bounds);
            builder = builder
                .with_position(pos)
                .with_inner_size(size)
                .with_min_inner_size([560.0, 400.0]);
        } else {
            builder = builder.with_inner_size([720.0, 480.0]);
        }
        overlay.viewport_initialized = true;
    }

    ctx.show_viewport_immediate(viewport_id, builder, |ov_ctx, _class| {
        let esc = ov_ctx.input(|i| i.key_pressed(egui::Key::Escape));
        let close_requested = ov_ctx.input(|i| i.viewport().close_requested());
        if esc || close_requested {
            finish_with = Some((None, None, overlay.restore_auto));
            if esc {
                ov_ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            return;
        }

        egui::CentralPanel::default()
            .frame(
                egui::Frame::none()
                    .fill(Color32::from_rgb(11, 17, 32))
                    .inner_margin(egui::Margin::same(PREVIEW_PADDING)),
            )
            .show(ov_ctx, |ui| {
                // 頂部操作與提示列
                let prompt = if let Some(ref err) = overlay.capture_error {
                    format!("⚠️ 無法擷取螢幕截圖：{err}")
                } else if overlay.step == 0 {
                    "步驟 1/2：請在下方等比縮放畫面中拖曳框選「8×8 棋盤」範圍".to_string()
                } else {
                    "步驟 2/2：請拖曳框選「下方三個待放方塊」的完整區域".to_string()
                };

                ui.horizontal(|ui| {
                    ui.colored_label(Color32::from_rgb(56, 189, 248), &prompt);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("✖ 取消 (Esc)").clicked() {
                            finish_with = Some((None, None, overlay.restore_auto));
                            ov_ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                        if overlay.step == 1 && ui.button("↩ 重選棋盤").clicked() {
                            overlay.step = 0;
                            overlay.board_region = None;
                            overlay.drag_start = None;
                            overlay.drag_current = None;
                        }
                    });
                });

                ui.add_space(6.0);

                let available = ui.available_rect_before_wrap();
                let (display_rect, source_bounds) =
                    match (overlay.screen_bounds, overlay.bg_texture.as_ref()) {
                        (Some(bounds), Some(tex)) => {
                            let fit = fit_aspect_rect(
                                available,
                                bounds.width as f32,
                                bounds.height as f32,
                            );
                            (fit, Some((bounds, tex)))
                        }
                        _ => (available, None),
                    };

                let painter = ui.painter();
                painter.rect_filled(
                    available,
                    Rounding::same(6.0),
                    Color32::from_rgb(7, 11, 20),
                );

                if let Some((bounds, tex)) = source_bounds {
                    painter.image(
                        tex.id(),
                        display_rect,
                        egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                        Color32::WHITE,
                    );
                    painter.rect_stroke(
                        display_rect,
                        Rounding::ZERO,
                        Stroke::new(1.0_f32, Color32::from_rgb(51, 65, 85)),
                    );

                    // 步驟 2 時在預覽圖上標示已選好的棋盤位置
                    if overlay.step == 1 {
                        if let Some(board_reg) = overlay.board_region {
                            let board_preview =
                                map_screen_region_to_preview(board_reg, display_rect, bounds);
                            painter.rect_filled(
                                board_preview,
                                Rounding::ZERO,
                                Color32::from_rgba_unmultiplied(16, 185, 129, 35),
                            );
                            painter.rect_stroke(
                                board_preview,
                                Rounding::ZERO,
                                Stroke::new(2.0_f32, Color32::from_rgb(16, 185, 129)),
                            );
                            painter.text(
                                egui::pos2(board_preview.min.x + 4.0, board_preview.min.y + 4.0),
                                egui::Align2::LEFT_TOP,
                                "已選棋盤",
                                egui::FontId::proportional(12.5),
                                Color32::from_rgb(167, 243, 208),
                            );
                        }
                    }

                    let resp = ui.interact(
                        display_rect,
                        ui.id().with("mac_drag_canvas"),
                        egui::Sense::click_and_drag(),
                    );
                    if resp.hovered() || resp.dragged() {
                        ov_ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
                    }

                    // 懸停十字準星輔助線（精準對齊棋盤邊緣，避免框到外圍發光燈泡）
                    if let Some(hover_pos) = ov_ctx.input(|i| i.pointer.hover_pos()) {
                        if display_rect.contains(hover_pos) && overlay.drag_start.is_none() {
                            let guide_stroke = Stroke::new(
                                1.0_f32,
                                Color32::from_rgba_unmultiplied(56, 189, 248, 130),
                            );
                            painter.line_segment(
                                [
                                    egui::pos2(display_rect.min.x, hover_pos.y),
                                    egui::pos2(display_rect.max.x, hover_pos.y),
                                ],
                                guide_stroke,
                            );
                            painter.line_segment(
                                [
                                    egui::pos2(hover_pos.x, display_rect.min.y),
                                    egui::pos2(hover_pos.x, display_rect.max.y),
                                ],
                                guide_stroke,
                            );
                        }
                    }

                    // 直接使用指標按下的第一幀座標（press_origin），徹底消除 drag_threshold 導致的起點位移
                    let (primary_pressed, primary_down, primary_released, press_origin, latest_pos) =
                        ov_ctx.input(|i| {
                            (
                                i.pointer.primary_pressed(),
                                i.pointer.primary_down(),
                                i.pointer.primary_released(),
                                i.pointer.press_origin(),
                                i.pointer.interact_pos(),
                            )
                        });

                    if primary_pressed {
                        if let Some(origin) = press_origin.or(latest_pos) {
                            if display_rect.contains(origin) {
                                let clamped = clamp_pos_to_rect(origin, display_rect);
                                overlay.drag_start = Some(clamped);
                                overlay.drag_current = Some(clamped);
                            }
                        }
                    } else if primary_down && overlay.drag_start.is_some() {
                        if let Some(p) = latest_pos {
                            overlay.drag_current = Some(clamp_pos_to_rect(p, display_rect));
                        }
                    } else if primary_released && overlay.drag_start.is_some() {
                        let end_pos = latest_pos
                            .or(overlay.drag_current)
                            .unwrap_or_else(|| overlay.drag_start.unwrap());
                        if let Some(p0) = overlay.drag_start {
                            let sel = egui::Rect::from_two_pos(
                                clamp_pos_to_rect(p0, display_rect),
                                clamp_pos_to_rect(end_pos, display_rect),
                            );
                            if let Some(abs_reg) =
                                map_preview_rect_to_screen(sel, display_rect, bounds)
                            {
                                if overlay.step == 0 {
                                    overlay.board_region = Some(abs_reg);
                                    overlay.step = 1;
                                    overlay.drag_start = None;
                                    overlay.drag_current = None;
                                } else {
                                    finish_with = Some((
                                        overlay.board_region,
                                        Some(abs_reg),
                                        overlay.restore_auto,
                                    ));
                                    ov_ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                                    return;
                                }
                            } else {
                                overlay.drag_start = None;
                                overlay.drag_current = None;
                            }
                        }
                    }

                    if let (Some(p0), Some(p1)) = (overlay.drag_start, overlay.drag_current) {
                        let sel = egui::Rect::from_two_pos(
                            clamp_pos_to_rect(p0, display_rect),
                            clamp_pos_to_rect(p1, display_rect),
                        );
                        painter.rect_filled(
                            sel,
                            Rounding::ZERO,
                            Color32::from_rgba_unmultiplied(56, 189, 248, 38),
                        );

                        // 步驟 1 顯示 8×8 網格輔助線；步驟 2 顯示 3 槽位等分線
                        let grid_stroke = Stroke::new(
                            1.0_f32,
                            Color32::from_rgba_unmultiplied(125, 211, 252, 130),
                        );
                        if overlay.step == 0 && sel.width() >= 24.0 && sel.height() >= 24.0 {
                            for idx in 1..8 {
                                let t = idx as f32 / 8.0;
                                let x = sel.min.x + sel.width() * t;
                                let y = sel.min.y + sel.height() * t;
                                painter.line_segment(
                                    [egui::pos2(x, sel.min.y), egui::pos2(x, sel.max.y)],
                                    grid_stroke,
                                );
                                painter.line_segment(
                                    [egui::pos2(sel.min.x, y), egui::pos2(sel.max.x, y)],
                                    grid_stroke,
                                );
                            }
                        } else if overlay.step == 1 && sel.width() >= 24.0 && sel.height() >= 16.0 {
                            for idx in 1..3 {
                                let t = idx as f32 / 3.0;
                                let x = sel.min.x + sel.width() * t;
                                painter.line_segment(
                                    [egui::pos2(x, sel.min.y), egui::pos2(x, sel.max.y)],
                                    grid_stroke,
                                );
                            }
                        }

                        painter.rect_stroke(
                            sel,
                            Rounding::ZERO,
                            Stroke::new(2.0_f32, Color32::from_rgb(34, 211, 238)),
                        );

                        let label = if let Some(screen_reg) =
                            map_preview_rect_to_screen(sel, display_rect, bounds)
                        {
                            format!(
                                "{} × {} px (螢幕座標 @ {}, {})",
                                screen_reg.width,
                                screen_reg.height,
                                screen_reg.left,
                                screen_reg.top
                            )
                        } else {
                            "拖曳範圍過小".to_string()
                        };
                        painter.text(
                            egui::pos2(
                                sel.min.x + 6.0,
                                (sel.min.y - 20.0).max(display_rect.min.y + 4.0),
                            ),
                            egui::Align2::LEFT_TOP,
                            label,
                            egui::FontId::proportional(13.0),
                            Color32::from_rgb(248, 250, 252),
                        );
                    }
                } else {
                    painter.text(
                        available.center(),
                        egui::Align2::CENTER_CENTER,
                        "無法取得螢幕畫面，請檢查 macOS「螢幕錄製」權限後按 Esc 取消",
                        egui::FontId::proportional(15.0),
                        Color32::from_rgb(248, 113, 113),
                    );
                }
            });
    });

    finish_with
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_aspect_rect_preserves_ratio_in_wide_and_tall_containers() {
        let wide = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1000.0, 400.0));
        let fitted_wide = fit_aspect_rect(wide, 1600.0, 1000.0);
        assert!((fitted_wide.height() - 400.0).abs() < 0.01);
        assert!((fitted_wide.width() - 640.0).abs() < 0.01);
        assert!((fitted_wide.center().x - 500.0).abs() < 0.01);

        let tall = egui::Rect::from_min_size(egui::pos2(10.0, 20.0), egui::vec2(500.0, 900.0));
        let fitted_tall = fit_aspect_rect(tall, 1600.0, 1000.0);
        assert!((fitted_tall.width() - 500.0).abs() < 0.01);
        assert!((fitted_tall.height() - 312.5).abs() < 0.01);
        assert!((fitted_tall.center().y - tall.center().y).abs() < 0.01);
    }

    #[test]
    fn preview_selection_maps_back_to_screen_coordinates_accurately() {
        let screen_bounds = Region::new(-1920, 0, 1920, 1080);
        let display_rect =
            egui::Rect::from_min_size(egui::pos2(50.0, 60.0), egui::vec2(960.0, 540.0));

        // 在等比 1/2 的預覽圖上框選 [200..400, 100..300]（相對於 display_rect.min）
        let sel = egui::Rect::from_min_max(
            egui::pos2(display_rect.min.x + 200.0, display_rect.min.y + 100.0),
            egui::pos2(display_rect.min.x + 400.0, display_rect.min.y + 300.0),
        );

        let mapped = map_preview_rect_to_screen(sel, display_rect, screen_bounds)
            .expect("valid mapped region");
        assert_eq!(mapped, Region::new(-1920 + 400, 200, 400, 400));

        // 反向映射回預覽圖應該與原本選取框一致
        let roundtrip = map_screen_region_to_preview(mapped, display_rect, screen_bounds);
        assert!((roundtrip.min.x - sel.min.x).abs() < 0.5);
        assert!((roundtrip.min.y - sel.min.y).abs() < 0.5);
        assert!((roundtrip.max.x - sel.max.x).abs() < 0.5);
        assert!((roundtrip.max.y - sel.max.y).abs() < 0.5);
    }

    #[test]
    fn tiny_selection_is_rejected() {
        let screen_bounds = Region::new(0, 0, 1600, 1000);
        let display_rect =
            egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(800.0, 500.0));
        let tiny = egui::Rect::from_min_size(egui::pos2(100.0, 100.0), egui::vec2(5.0, 5.0));
        assert!(map_preview_rect_to_screen(tiny, display_rect, screen_bounds).is_none());
    }
}
