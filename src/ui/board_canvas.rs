//! 互動式 8×8 棋盤指引畫布（支援總覽 1→2→3、分步消除預覽、低信心提示與點擊翻轉）。

use std::collections::HashMap;

use egui::{Align2, Color32, FontId, Pos2, Rect, Rounding, Sense, Stroke, Vec2};

use crate::automation::visual_servo::VisualTrackOverlay;
use crate::models::{BlockShape, BoardDetection, SolutionPlan};

/// 三個步驟的高對比配色 `(填色, 邊框色, 文字色)`。
pub const STEP_PALETTE: [(Color32, Color32, Color32); 3] = [
    (
        Color32::from_rgb(2, 132, 199),
        Color32::from_rgb(56, 189, 248),
        Color32::from_rgb(240, 249, 255),
    ), // 步驟 1：青藍
    (
        Color32::from_rgb(217, 119, 6),
        Color32::from_rgb(251, 191, 36),
        Color32::from_rgb(255, 251, 235),
    ), // 步驟 2：琥珀橘
    (
        Color32::from_rgb(22, 163, 74),
        Color32::from_rgb(74, 222, 128),
        Color32::from_rgb(240, 253, 244),
    ), // 步驟 3：螢光綠
];

const BG_DARK: Color32 = Color32::from_rgb(15, 23, 42);
const CELL_EMPTY: Color32 = Color32::from_rgb(30, 41, 59);
const CELL_FILLED: Color32 = Color32::from_rgb(71, 85, 105);
const CELL_FILLED_BORDER: Color32 = Color32::from_rgb(100, 116, 139);
const GRID_LINE: Color32 = Color32::from_rgb(51, 65, 85);
const CLEAR_HIGHLIGHT: Color32 = Color32::from_rgb(253, 224, 71);
const CLEAR_FILL: Color32 = Color32::from_rgba_premultiplied(250, 204, 21, 48);
const LOW_CONF_BORDER: Color32 = Color32::from_rgb(250, 204, 21);

/// 繪製 8×8 棋盤畫布，若使用者點擊任一格則回傳 `Some((row, col))`。
pub fn draw_board_canvas(
    ui: &mut egui::Ui,
    detection: Option<&BoardDetection>,
    plan: Option<&SolutionPlan>,
    view_mode: usize,
    cell_size: f32,
    training_target: Option<(usize, usize, &BlockShape)>,
    live_track: Option<&VisualTrackOverlay>,
) -> Option<(usize, usize)> {
    let pad = 10.0;
    let total = pad * 2.0 + cell_size * 8.0;
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(total), Sense::click());
    let painter = ui.painter_at(rect);

    // 棋盤背景底板
    painter.rect_filled(rect, Rounding::same(6.0), BG_DARK);

    let cell_rect = |r: usize, c: usize| -> Rect {
        let x0 = rect.left() + pad + c as f32 * cell_size;
        let y0 = rect.top() + pad + r as f32 * cell_size;
        Rect::from_min_size(Pos2::new(x0, y0), Vec2::splat(cell_size))
    };

    // 決定基準盤面位元
    let (base_bits, show_conf) = if let Some(p) = plan {
        if view_mode >= 1 && view_mode <= p.steps.len() {
            (p.steps[view_mode - 1].board_before, view_mode == 1)
        } else if let Some(det) = detection {
            (det.to_bitboard(), true)
        } else {
            (0u64, false)
        }
    } else if let Some(det) = detection {
        (det.to_bitboard(), true)
    } else {
        (0u64, false)
    };

    // 1. 基礎 8×8 格子
    for r in 0..8 {
        for c in 0..8 {
            let cr = cell_rect(r, c).shrink(2.0);
            let occupied = ((base_bits >> (r * 8 + c)) & 1) != 0;
            let fill = if occupied { CELL_FILLED } else { CELL_EMPTY };
            let outline = if occupied {
                CELL_FILLED_BORDER
            } else {
                GRID_LINE
            };
            painter.rect_filled(cr, Rounding::same(3.0), fill);
            painter.rect_stroke(cr, Rounding::same(3.0), Stroke::new(1.5_f32, outline));

            if show_conf {
                if let Some(det) = detection {
                    if det.confidences[r][c] < 0.72 {
                        painter.rect_stroke(
                            cr.shrink(2.0),
                            Rounding::same(2.0),
                            Stroke::new(2.0_f32, LOW_CONF_BORDER),
                        );
                    }
                }
            }
        }
    }

    // 2. 繪製求解指引或人工拖曳訓練目標
    if let Some((t_row, t_col, t_shape)) = training_target {
        draw_training_target(&painter, &cell_rect, t_row, t_col, t_shape);
    } else if let Some(p) = plan {
        if view_mode == 0 {
            draw_overview(&painter, &cell_rect, p, base_bits);
        } else if view_mode >= 1 && view_mode <= p.steps.len() {
            draw_single_step(&painter, &cell_rect, p, view_mode - 1);
        }
    }

    // 2.5 即時繪製「視覺相對放置」移動中的浮空方塊外框、縮放率與相對位移箭頭
    if let Some(track) = live_track {
        draw_live_track_overlay(&painter, rect, pad, cell_size, track);
    }

    // 3. 點擊翻轉座標換算
    if response.clicked() {
        if let Some(pos) = response.interact_pointer_pos() {
            let lx = pos.x - rect.left() - pad;
            let ly = pos.y - rect.top() - pad;
            if lx >= 0.0 && ly >= 0.0 {
                let c = (lx / cell_size) as usize;
                let r = (ly / cell_size) as usize;
                if r < 8 && c < 8 {
                    return Some((r, c));
                }
            }
        }
    }

    None
}

fn draw_live_track_overlay(
    painter: &egui::Painter,
    board_rect: Rect,
    pad: f32,
    cell_size: f32,
    track: &VisualTrackOverlay,
) {
    let origin = Pos2::new(board_rect.left() + pad, board_rect.top() + pad);
    let yellow = Color32::from_rgb(250, 204, 21);
    let cyan = Color32::from_rgb(34, 211, 238);
    let green = Color32::from_rgb(74, 222, 128);
    let active_color = if track.aligned_streak >= 1 { green } else { yellow };

    // 目標格半透明青色虛框
    for &(dr, dc) in &track.shape.cells {
        let r = track.target_row as f32 + dr as f32;
        let c = track.target_col as f32 + dc as f32;
        let cr = Rect::from_min_size(
            Pos2::new(origin.x + c * cell_size, origin.y + r * cell_size),
            Vec2::splat(cell_size),
        )
        .shrink(2.0);
        painter.rect_stroke(cr, Rounding::same(3.0), Stroke::new(2.0_f32, cyan));
    }

    // 追蹤到的浮空方塊實測包圍盒
    let (r_min, c_min, r_max, c_max) = track.bbox_cells;
    let track_bbox = Rect::from_min_max(
        Pos2::new(
            origin.x + (c_min as f32).clamp(-0.5, 8.5) * cell_size,
            origin.y + (r_min as f32).clamp(-0.5, 8.5) * cell_size,
        ),
        Pos2::new(
            origin.x + (c_max as f32).clamp(-0.5, 8.5) * cell_size,
            origin.y + (r_max as f32).clamp(-0.5, 8.5) * cell_size,
        ),
    );
    painter.rect_filled(
        track_bbox,
        Rounding::same(4.0),
        Color32::from_rgba_unmultiplied(active_color.r(), active_color.g(), active_color.b(), 42),
    );
    painter.rect_stroke(
        track_bbox,
        Rounding::same(4.0),
        Stroke::new(2.5_f32, active_color),
    );

    // 追蹤方塊對齊網格的每格預覽
    for &(dr, dc) in &track.shape.cells {
        let rf = track.row_f as f32 + dr as f32;
        let cf = track.col_f as f32 + dc as f32;
        let cell = Rect::from_min_size(
            Pos2::new(origin.x + cf * cell_size, origin.y + rf * cell_size),
            Vec2::splat(cell_size),
        )
        .shrink(4.0);
        painter.rect_stroke(cell, Rounding::same(2.0), Stroke::new(1.5_f32, active_color));
    }

    // 從「追蹤中心」指向「目標中心」的相對位移箭頭
    let sh = track.shape.height().max(1) as f32;
    let sw = track.shape.width().max(1) as f32;
    let from = track_bbox.center();
    let to = Pos2::new(
        origin.x + (track.target_col as f32 + sw * 0.5) * cell_size,
        origin.y + (track.target_row as f32 + sh * 0.5) * cell_size,
    );
    let diff = to - from;
    if diff.length() >= 4.0 {
        painter.line_segment([from, to], Stroke::new(2.5_f32, cyan));
        let dir = diff.normalized();
        let perp = Vec2::new(-dir.y, dir.x);
        let tip_len = 9.0_f32;
        let tip_w = 5.0_f32;
        painter.line_segment(
            [to, to - dir * tip_len + perp * tip_w],
            Stroke::new(2.5_f32, cyan),
        );
        painter.line_segment(
            [to, to - dir * tip_len - perp * tip_w],
            Stroke::new(2.5_f32, cyan),
        );
    }

    // 畫布頂部狀態膠囊
    let badge_rect = Rect::from_min_max(
        Pos2::new(board_rect.left() + 8.0, board_rect.top() + 6.0),
        Pos2::new(board_rect.right() - 8.0, board_rect.top() + 28.0),
    );
    painter.rect_filled(
        badge_rect,
        Rounding::same(5.0),
        Color32::from_rgba_unmultiplied(15, 23, 42, 225),
    );
    painter.rect_stroke(
        badge_rect,
        Rounding::same(5.0),
        Stroke::new(1.0_f32, active_color),
    );
    painter.text(
        badge_rect.center(),
        Align2::CENTER_CENTER,
        &track.status_text,
        FontId::proportional(11.5),
        active_color,
    );
}

fn draw_training_target(
    painter: &egui::Painter,
    cell_rect: &dyn Fn(usize, usize) -> Rect,
    target_row: usize,
    target_col: usize,
    shape: &BlockShape,
) {
    let fill = Color32::from_rgba_premultiplied(236, 72, 153, 120);
    let border = Color32::from_rgb(244, 114, 182);
    let text_color = Color32::from_rgb(253, 242, 248);

    for &(dr, dc) in &shape.cells {
        let r = target_row as i32 + dr;
        let c = target_col as i32 + dc;
        if (0..8).contains(&r) && (0..8).contains(&c) {
            let cr = cell_rect(r as usize, c as usize).shrink(2.5);
            painter.rect_filled(cr, Rounding::same(4.0), fill);
            painter.rect_stroke(cr, Rounding::same(4.0), Stroke::new(2.5_f32, border));
            painter.text(
                cr.center(),
                Align2::CENTER_CENTER,
                "目標",
                FontId::proportional(11.0),
                text_color,
            );
        }
    }
}

fn draw_overview(
    painter: &egui::Painter,
    cell_rect: &dyn Fn(usize, usize) -> Rect,
    plan: &SolutionPlan,
    initial_bits: u64,
) {
    let mut claimed: HashMap<(usize, usize), Vec<usize>> = HashMap::new();
    for (idx, step) in plan.steps.iter().enumerate() {
        for cell in step.placed_cells() {
            claimed.entry(cell).or_default().push(idx);
        }
    }

    for (idx, step) in plan.steps.iter().enumerate() {
        let (fill, border, txt_color) = STEP_PALETTE[idx % STEP_PALETTE.len()];
        for (r, c) in step.placed_cells() {
            let cr = cell_rect(r, c);
            let was_occupied = ((initial_bits >> (r * 8 + c)) & 1) != 0;
            let owners = &claimed[&(r, c)];
            let is_overlap = owners.len() > 1;

            if was_occupied || is_overlap {
                // 需等待前一步消除後才放入的格子：半透明填色 + 標記所有步驟號
                let inner = cr.shrink(4.0);
                let semi_fill =
                    Color32::from_rgba_unmultiplied(fill.r(), fill.g(), fill.b(), 165);
                painter.rect_filled(inner, Rounding::same(3.0), semi_fill);
                painter.rect_stroke(inner, Rounding::same(3.0), Stroke::new(2.5_f32, border));
                
                let label: String = owners
                    .iter()
                    .map(|i| (i + 1).to_string())
                    .collect::<Vec<_>>()
                    .join("/");
                painter.text(
                    cr.center(),
                    Align2::CENTER_CENTER,
                    label,
                    FontId::proportional(14.0),
                    Color32::WHITE,
                );
            } else {
                let inner = cr.shrink(3.0);
                painter.rect_filled(inner, Rounding::same(3.0), fill);
                painter.rect_stroke(inner, Rounding::same(3.0), Stroke::new(2.5_f32, border));
                painter.text(
                    cr.center(),
                    Align2::CENTER_CENTER,
                    (idx + 1).to_string(),
                    FontId::proportional(18.0),
                    txt_color,
                );
            }
        }
    }
}

fn draw_single_step(
    painter: &egui::Painter,
    cell_rect: &dyn Fn(usize, usize) -> Rect,
    plan: &SolutionPlan,
    step_idx: usize,
) {
    let step = &plan.steps[step_idx];
    let (fill, border, txt_color) = STEP_PALETTE[step_idx % STEP_PALETTE.len()];

    // 即將消除的行與列發光框
    for &r in &step.cleared_rows {
        let left_rc = cell_rect(r, 0);
        let right_rc = cell_rect(r, 7);
        let band = Rect::from_min_max(left_rc.min, right_rc.max).shrink(1.0);
        painter.rect_filled(band, Rounding::same(3.0), CLEAR_FILL);
        painter.rect_stroke(band, Rounding::same(3.0), Stroke::new(2.5_f32, CLEAR_HIGHLIGHT));
    }
    for &c in &step.cleared_cols {
        let top_rc = cell_rect(0, c);
        let bot_rc = cell_rect(7, c);
        let band = Rect::from_min_max(top_rc.min, bot_rc.max).shrink(1.0);
        painter.rect_filled(band, Rounding::same(3.0), CLEAR_FILL);
        painter.rect_stroke(band, Rounding::same(3.0), Stroke::new(2.5_f32, CLEAR_HIGHLIGHT));
    }

    // 本步目標方塊
    for (r, c) in step.placed_cells() {
        let cr = cell_rect(r, c);
        let inner = cr.shrink(3.0);
        painter.rect_filled(inner, Rounding::same(3.0), fill);
        painter.rect_stroke(inner, Rounding::same(3.0), Stroke::new(3.0_f32, border));
        painter.text(
            cr.center(),
            Align2::CENTER_CENTER,
            (step_idx + 1).to_string(),
            FontId::proportional(18.0),
            txt_color,
        );
    }
}
