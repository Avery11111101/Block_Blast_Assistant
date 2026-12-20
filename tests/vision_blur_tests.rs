//! 低畫質模糊、跨主題切換、長條接縫辨識與 JSON 設定檔相容性整合測試。

use block_blast_assistant::models::{BlockShape, CalibrationProfile};
use block_blast_assistant::shapes::find_shape_by_name;
use block_blast_assistant::vision::block_detector::BlockDetector;
use block_blast_assistant::vision::board_detector::BoardDetector;
use block_blast_assistant::vision::color_model::{adaptive_calibrate_colors, auto_calibrate_colors};
use block_blast_assistant::vision::img::{gaussian_blur_3x3_bgr, BgrImage};

fn draw_rect_filled(img: &mut BgrImage, x0: usize, y0: usize, x1: usize, y1: usize, bgr: [u8; 3]) {
    let x1 = x1.min(img.width);
    let y1 = y1.min(img.height);
    for y in y0..y1 {
        for x in x0..x1 {
            img.set_pixel(x, y, bgr);
        }
    }
}

fn draw_rect_border(img: &mut BgrImage, x0: usize, y0: usize, x1: usize, y1: usize, bgr: [u8; 3]) {
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    let x_end = (x1 - 1).min(img.width - 1);
    let y_end = (y1 - 1).min(img.height - 1);
    for x in x0..=x_end {
        img.set_pixel(x, y0, bgr);
        img.set_pixel(x, y_end, bgr);
    }
    for y in y0..=y_end {
        img.set_pixel(x0, y, bgr);
        img.set_pixel(x_end, y, bgr);
    }
}

/// 模擬低畫質手機鏡像：連續 3 趟 3×3 高斯模糊（約等於 7×7 σ≈1.6）+ 輕微色彩量化壓縮。
fn degrade_image(img: &BgrImage) -> BgrImage {
    let mut cur = gaussian_blur_3x3_bgr(&gaussian_blur_3x3_bgr(&gaussian_blur_3x3_bgr(img)));
    for v in &mut cur.data {
        *v = (*v / 4) * 4;
    }
    cur
}

fn render_synthetic_board(
    grid: &[[bool; 8]; 8],
    cell_px: usize,
    empty_bgr: [u8; 3],
    line_bgr: [u8; 3],
) -> BgrImage {
    let size = cell_px * 8;
    let mut img = BgrImage::new(size, size, empty_bgr);
    let palette = [
        [230u8, 120, 45], // 藍
        [45, 195, 70],    // 綠
        [35, 135, 240],   // 橘
        [235, 210, 55],   // 青
    ];

    for r in 0..8 {
        for c in 0..8 {
            let x0 = c * cell_px;
            let y0 = r * cell_px;
            draw_rect_border(&mut img, x0, y0, x0 + cell_px, y0 + cell_px, line_bgr);
            if grid[r][c] {
                let col = palette[(r + c) % palette.len()];
                draw_rect_filled(&mut img, x0 + 2, y0 + 2, x0 + cell_px - 2, y0 + cell_px - 2, col);
                // 模擬真實方塊的立體高光與陰影
                for x in (x0 + 3)..(x0 + cell_px - 3) {
                    img.set_pixel(x, y0 + 3, [255, 255, 255]);
                    img.set_pixel(x, y0 + cell_px - 4, [30, 30, 30]);
                }
            }
        }
    }
    img
}

fn render_synthetic_tray(
    shapes: &[Option<BlockShape>; 3],
    width: usize,
    height: usize,
    cell_px: usize,
    bg_bgr: [u8; 3],
) -> BgrImage {
    let mut img = BgrImage::new(width, height, bg_bgr);
    let colors = [[235u8, 125, 45], [235, 210, 55], [45, 195, 70]];

    for (slot_idx, shape_opt) in shapes.iter().enumerate() {
        let Some(shape) = shape_opt else {
            continue;
        };
        let slot_w = width / 3;
        let cx = slot_idx * slot_w + slot_w / 2;
        let cy = height / 2;
        let bw = shape.width() * cell_px;
        let bh = shape.height() * cell_px;
        let ox = cx.saturating_sub(bw / 2);
        let oy = cy.saturating_sub(bh / 2);
        let col = colors[slot_idx % colors.len()];

        for &(r, c) in &shape.cells {
            let x0 = ox + c as usize * cell_px;
            let y0 = oy + r as usize * cell_px;
            draw_rect_filled(&mut img, x0 + 1, y0 + 1, x0 + cell_px - 1, y0 + cell_px - 1, col);
        }
    }
    img
}

#[test]
fn test_board_and_tray_detection_under_heavy_blur() {
    let mut expected_grid = [[false; 8]; 8];
    for r in 5..8 {
        for c in 0..3 {
            expected_grid[r][c] = true;
        }
    }
    for r in 6..8 {
        for c in 4..7 {
            expected_grid[r][c] = true;
        }
    }

    let expected_tray = [
        find_shape_by_name("1x5_1"),
        find_shape_by_name("L4_0"),
        find_shape_by_name("2x2"),
    ];

    let board_blur = degrade_image(&render_synthetic_board(
        &expected_grid,
        36,
        [85, 43, 37],
        [72, 37, 31],
    ));
    let tray_blur = degrade_image(&render_synthetic_tray(
        &expected_tray,
        288,
        110,
        18,
        [144, 83, 66],
    ));

    let colors = auto_calibrate_colors(&board_blur, &tray_blur);
    let board_det = BoardDetector::default().detect(&board_blur, &colors);
    let tray_det = BlockDetector::default().detect_tray(&tray_blur, &colors, Some(36.0));

    assert_eq!(board_det.grid, expected_grid);
    for idx in 0..3 {
        let exp = expected_tray[idx].as_ref().unwrap();
        let got = tray_det[idx].as_ref().expect("slot should be detected");
        assert_eq!(got.cells, exp.cells, "Slot {idx}: expected {}, got {}", exp.name, got.name);
    }
}

#[test]
fn test_dynamic_theme_switching_and_light_theme() {
    let mut expected_grid = [[false; 8]; 8];
    for r in 0..8 {
        for c in 0..8 {
            if r < 5 || (r == 5 && c < 4) {
                expected_grid[r][c] = true;
            }
        }
    }
    expected_grid[0][3] = false;
    expected_grid[1][4] = false;
    expected_grid[2][3] = false;
    expected_grid[3][3] = false;

    let expected_tray = [
        find_shape_by_name("Z4_1"),
        find_shape_by_name("1x4_1"),
        find_shape_by_name("2x2"),
    ];

    let blue_board = render_synthetic_board(&expected_grid, 36, [85, 43, 37], [72, 37, 31]);
    let blue_tray = render_synthetic_tray(&expected_tray, 288, 110, 18, [144, 83, 66]);
    let mut prev_colors = auto_calibrate_colors(&blue_board, &blue_tray);

    let themes = [
        ("warm_wood", [49u8, 89, 118], [35, 74, 96], [85, 144, 194]),
        ("light_paper", [232, 236, 240], [205, 210, 216], [242, 245, 248]),
        ("dark_neon", [28, 28, 32], [18, 18, 22], [42, 42, 48]),
    ];

    for (name, empty_bgr, line_bgr, bg_bgr) in themes {
        let board_img = degrade_image(&render_synthetic_board(&expected_grid, 36, empty_bgr, line_bgr));
        let tray_img = degrade_image(&render_synthetic_tray(&expected_tray, 288, 110, 18, bg_bgr));

        let active_colors = adaptive_calibrate_colors(&board_img, &tray_img, Some(&prev_colors));
        let board_det = BoardDetector::default().detect(&board_img, &active_colors);
        let tray_det = BlockDetector::default().detect_tray(&tray_img, &active_colors, Some(36.0));

        assert_eq!(board_det.grid, expected_grid, "Theme {name} board mismatch");
        for idx in 0..3 {
            let exp = expected_tray[idx].as_ref().unwrap();
            let got = tray_det[idx]
                .as_ref()
                .unwrap_or_else(|| panic!("Theme {name} slot {idx} missed"));
            assert_eq!(
                got.cells, exp.cells,
                "Theme {name} slot {idx}: expected {}, got {}",
                exp.name, got.name
            );
        }
        prev_colors = active_colors;
    }
}

#[test]
fn test_loose_board_crop_and_long_bar_disambiguation() {
    let expected_tray = [
        find_shape_by_name("2x3_1"),
        find_shape_by_name("J4_0"),
        find_shape_by_name("1x5_1"),
    ];

    let mut tray_img = BgrImage::new(312, 150, [85, 144, 194]);
    let colors_bgr = [[45u8, 135, 240], [220, 190, 55], [210, 95, 185]];
    let cell_px = 18usize;

    for (slot_idx, shape_opt) in expected_tray.iter().enumerate() {
        let shape = shape_opt.as_ref().unwrap();
        let slot_w = 312 / 3;
        let ox = slot_idx * slot_w + slot_w / 2 - (shape.width() * cell_px) / 2;
        let oy = 75 - (shape.height() * cell_px) / 2;
        let col = colors_bgr[slot_idx];
        for &(r, c) in &shape.cells {
            let x0 = ox + c as usize * cell_px;
            let y0 = oy + r as usize * cell_px;
            draw_rect_filled(&mut tray_img, x0, y0, x0 + cell_px, y0 + cell_px, col);
            draw_rect_border(&mut tray_img, x0, y0, x0 + cell_px, y0 + cell_px, [40, 40, 40]);
            for x in (x0 + 1)..(x0 + cell_px - 1) {
                tray_img.set_pixel(x, y0 + 1, [245, 245, 245]);
            }
        }
    }

    let board_img = render_synthetic_board(&[[false; 8]; 8], 39, [85, 43, 37], [72, 37, 31]);
    let cal = auto_calibrate_colors(&board_img, &tray_img);
    let tray_det = BlockDetector::default().detect_tray(&tray_img, &cal, Some(42.8));

    for idx in 0..3 {
        let exp = expected_tray[idx].as_ref().unwrap();
        let got = tray_det[idx].as_ref().expect("slot should be detected");
        assert_eq!(got.cells, exp.cells, "Slot {idx}: expected {}, got {}", exp.name, got.name);
    }
}

#[test]
fn test_legacy_profile_json_compatibility() {
    let legacy_json = r#"{
      "window_title": null,
      "relative_to_window": false,
      "detect_hz": 10.0,
      "board_region": { "left": 794, "top": 360, "width": 316, "height": 316 },
      "tray_region": { "left": 797, "top": 715, "width": 314, "height": 122 },
      "colors": {
        "empty_board_lab": [100.0, 135.0, 156.0],
        "tray_bg_lab": [162.0, 138.0, 167.0],
        "board_delta_threshold": 18.0,
        "tray_delta_threshold": 20.0,
        "tray_cell_scale": 0.48
      }
    }"#;

    let profile: CalibrationProfile =
        serde_json::from_str(legacy_json).expect("legacy profile JSON should deserialize");
    assert_eq!(profile.detect_hz, 10.0);
    assert_eq!(profile.board_region.width, 316);
    assert_eq!(profile.colors.tray_cell_scale, 0.48);
}

#[test]
fn test_same_color_low_contrast_plaid_tray() {
    let expected_tray = [
        find_shape_by_name("1x3_1"),
        find_shape_by_name("3x3"),
        find_shape_by_name("3x3"),
    ];

    let width = 314usize;
    let height = 122usize;
    let cell_px = 18usize;

    // 模擬粉紅直紋背景（相鄰直條僅有輕微明度差）
    let mut tray_img = BgrImage::new(width, height, [180, 145, 225]);
    for x in 0..width {
        if (x / 24) % 2 == 1 {
            for y in 0..height {
                tray_img.set_pixel(x, y, [186, 151, 232]);
            }
        }
    }

    // 先驗證空槽位在條紋背景下不會誤偵測出任何方塊
    let board_img = render_synthetic_board(&[[false; 8]; 8], 39, [58, 45, 72], [48, 36, 60]);
    let empty_cal = auto_calibrate_colors(&board_img, &tray_img);
    let empty_det = BlockDetector::default().detect_tray(&tray_img, &empty_cal, Some(39.0));
    assert!(
        empty_det.iter().all(|s| s.is_none()),
        "Empty striped tray should not trigger false positives"
    );

    // 繪製同色系粉紅格紋方塊（Slot 0 與 Slot 2）及對比色藍色方塊（Slot 1）
    for (slot_idx, shape_opt) in expected_tray.iter().enumerate() {
        let shape = shape_opt.as_ref().unwrap();
        let slot_w = width / 3;
        let ox = slot_idx * slot_w + slot_w / 2 - (shape.width() * cell_px) / 2;
        let oy = height / 2 - (shape.height() * cell_px) / 2;

        let (base_col, bevel_col, hi_col) = if slot_idx == 1 {
            ([225u8, 165, 100], [170, 110, 55], [245, 215, 175])
        } else {
            // 本體色彩與背景極度接近（粉紅配粉紅）
            ([174u8, 138, 220], [130, 82, 188], [218, 195, 245])
        };

        for &(r, c) in &shape.cells {
            let x0 = ox + c as usize * cell_px;
            let y0 = oy + r as usize * cell_px;
            draw_rect_filled(&mut tray_img, x0, y0, x0 + cell_px, y0 + cell_px, base_col);
            draw_rect_border(&mut tray_img, x0, y0, x0 + cell_px, y0 + cell_px, bevel_col);
            for x in (x0 + 2)..(x0 + cell_px - 2) {
                tray_img.set_pixel(x, y0 + 2, hi_col);
            }
        }
    }

    let degraded_tray = gaussian_blur_3x3_bgr(&tray_img);
    let cal = auto_calibrate_colors(&board_img, &degraded_tray);
    let tray_det = BlockDetector::default().detect_tray(&degraded_tray, &cal, Some(39.0));

    for idx in 0..3 {
        let exp = expected_tray[idx].as_ref().unwrap();
        let got = tray_det[idx]
            .as_ref()
            .unwrap_or_else(|| panic!("Slot {idx} should be detected even with same-color theme"));
        assert_eq!(
            got.cells, exp.cells,
            "Slot {idx}: expected {}, got {}",
            exp.name, got.name
        );
    }
}

/// 輔助函式：繪製立體同色系方塊（含亮面高光與暗面陰影）。
fn draw_beveled_block(
    img: &mut BgrImage,
    x0: usize,
    y0: usize,
    cell_px: usize,
    inset: usize,
    base: [u8; 3],
    hi: [u8; 3],
    sh: [u8; 3],
) {
    let x1 = x0 + cell_px - inset;
    let y1 = y0 + cell_px - inset;
    let lx0 = x0 + inset;
    let ly0 = y0 + inset;
    draw_rect_filled(img, lx0, ly0, x1, y1, base);
    // 左上高光邊（2px）
    for t in 0..2 {
        for x in (lx0 + t)..x1.saturating_sub(t) {
            img.set_pixel(x, ly0 + t, hi);
        }
        for y in (ly0 + t)..y1.saturating_sub(t) {
            img.set_pixel(lx0 + t, y, hi);
        }
    }
    // 右下陰影邊（2px）
    for t in 0..2 {
        for x in (lx0 + t)..x1.saturating_sub(t) {
            img.set_pixel(x, y1 - 1 - t, sh);
        }
        for y in (ly0 + t)..y1.saturating_sub(t) {
            img.set_pixel(x1 - 1 - t, y, sh);
        }
    }
}

fn clamp_bgr(bgr: [u8; 3], delta: i32) -> [u8; 3] {
    [
        (bgr[0] as i32 + delta).clamp(0, 255) as u8,
        (bgr[1] as i32 + delta).clamp(0, 255) as u8,
        (bgr[2] as i32 + delta).clamp(0, 255) as u8,
    ]
}

#[test]
fn test_all_monochrome_and_similar_color_themes() {
    // 涵蓋所有可能出現的單色／同色系相近色主題（BGR），以及極端 ΔE=0 同色立體方塊
    let themes: [(&str, [u8; 3], [u8; 3], [u8; 3], [u8; 3]); 13] = [
        ("pink_on_pink", [122, 108, 144], [128, 114, 152], [173, 152, 221], [171, 134, 224]),
        ("brown_on_wood", [58, 86, 116], [64, 94, 126], [85, 136, 184], [80, 128, 178]),
        ("blue_on_navy", [96, 52, 36], [108, 60, 40], [148, 84, 58], [142, 78, 52]),
        ("green_on_sage", [88, 114, 86], [94, 124, 92], [122, 166, 118], [116, 158, 112]),
        ("purple_on_plum", [112, 72, 98], [122, 80, 108], [166, 114, 148], [160, 108, 142]),
        ("red_on_maroon", [52, 48, 112], [58, 54, 124], [84, 78, 176], [78, 72, 168]),
        ("orange_on_terracotta", [62, 96, 142], [68, 104, 152], [92, 144, 212], [86, 138, 204]),
        ("yellow_on_gold", [78, 148, 168], [84, 158, 178], [108, 204, 232], [102, 196, 224]),
        ("cyan_on_teal", [118, 112, 56], [128, 122, 62], [168, 162, 92], [162, 156, 86]),
        ("gray_on_charcoal", [76, 76, 76], [86, 86, 86], [118, 118, 118], [110, 110, 110]),
        ("black_on_dark", [26, 26, 30], [34, 34, 38], [46, 46, 52], [40, 40, 46]),
        ("white_on_cream", [214, 220, 226], [206, 212, 218], [234, 238, 242], [226, 230, 234]),
        ("exact_same_color_zero_de", [122, 108, 144], [122, 108, 144], [173, 152, 221], [173, 152, 221]),
    ];

    let mut expected_grid = [[false; 8]; 8];
    for &(r, c) in &[(4, 6), (5, 2), (5, 5), (5, 6), (5, 7), (6, 2), (6, 4), (6, 5), (6, 6), (6, 7), (7, 0), (7, 1), (7, 2), (7, 5), (7, 6), (7, 7)] {
        expected_grid[r][c] = true;
    }

    let expected_tray = [
        find_shape_by_name("1x3_1"),
        find_shape_by_name("2x2"),
        find_shape_by_name("L4_0"),
    ];

    let cell_px = 36usize;
    let tray_cell_px = 18usize;

    for (name, empty_bgr, block_bgr, tray_bg, tray_block) in themes {
        let mut board_img = BgrImage::new(cell_px * 8, cell_px * 8, empty_bgr);
        let line_bgr = clamp_bgr(empty_bgr, -12);
        let hi_b = clamp_bgr(block_bgr, 56);
        let sh_b = clamp_bgr(block_bgr, -56);

        for r in 0..8 {
            for c in 0..8 {
                let x0 = c * cell_px;
                let y0 = r * cell_px;
                draw_rect_border(&mut board_img, x0, y0, x0 + cell_px, y0 + cell_px, line_bgr);
                if expected_grid[r][c] {
                    draw_beveled_block(&mut board_img, x0, y0, cell_px, 2, block_bgr, hi_b, sh_b);
                }
            }
        }

        let mut tray_img = BgrImage::new(312, 120, tray_bg);
        let hi_t = clamp_bgr(tray_block, 52);
        let sh_t = clamp_bgr(tray_block, -58);
        for (slot_idx, shape_opt) in expected_tray.iter().enumerate() {
            let shape = shape_opt.as_ref().unwrap();
            let slot_w = 312 / 3;
            let ox = slot_idx * slot_w + slot_w / 2 - (shape.width() * tray_cell_px) / 2;
            let oy = 60 - (shape.height() * tray_cell_px) / 2;
            for &(r, c) in &shape.cells {
                draw_beveled_block(
                    &mut tray_img,
                    ox + c as usize * tray_cell_px,
                    oy + r as usize * tray_cell_px,
                    tray_cell_px,
                    0,
                    tray_block,
                    hi_t,
                    sh_t,
                );
            }
        }

        let board_blur = gaussian_blur_3x3_bgr(&board_img);
        let tray_blur = gaussian_blur_3x3_bgr(&tray_img);
        let colors = auto_calibrate_colors(&board_blur, &tray_blur);
        let board_det = BoardDetector::default().detect(&board_blur, &colors);
        let tray_det = BlockDetector::default().detect_tray(&tray_blur, &colors, Some(cell_px as f32));

        assert_eq!(
            board_det.grid, expected_grid,
            "Theme {name}: board mismatch for similar colors"
        );
        for idx in 0..3 {
            let exp = expected_tray[idx].as_ref().unwrap();
            let got = tray_det[idx]
                .as_ref()
                .unwrap_or_else(|| panic!("Theme {name}: tray slot {idx} missed"));
            assert_eq!(
                got.cells, exp.cells,
                "Theme {name}: tray slot {idx} expected {}, got {}",
                exp.name, got.name
            );
        }
    }
}

/// 在指定座標繪製黑色箭頭滑鼠游標（三角形箭頭 + 細尾，約單格 0.5x~0.9x 尺寸）。
fn draw_black_cursor_arrow(img: &mut BgrImage, ox: usize, oy: usize, scale_px: usize) {
    let head_h = (scale_px * 65 / 100).max(8);
    let tail_h = (scale_px * 25 / 100).max(4);
    let black = [12u8, 12, 12];
    let edge = [235u8, 235, 235];

    // 三角形箭頭本體
    for dy in 0..head_h {
        let w = (dy * (head_h - 1) / head_h).max(1);
        for dx in 0..=w {
            let x = ox + dx;
            let y = oy + dy;
            if x < img.width && y < img.height {
                let col = if dx == 0 || dx == w || dy == 0 { edge } else { black };
                img.set_pixel(x, y, col);
            }
        }
    }
    // 細尾
    let tail_x = ox + (head_h / 3);
    for dy in 0..tail_h {
        let y = oy + head_h + dy;
        let shift = dy / 2;
        for dx in 0..2 {
            let x = tail_x + shift + dx;
            if x < img.width && y < img.height {
                img.set_pixel(x, y, black);
            }
        }
    }
}

#[test]
fn test_empty_slot_with_cursor_not_detected_as_1x1() {
    let width = 314usize;
    let height = 122usize;
    let cell_px = 18usize;
    let board_cell_px = 39usize;
    let pink_bg = [180u8, 145, 225];

    let board_img = render_synthetic_board(&[[false; 8]; 8], board_cell_px, [58, 45, 72], [48, 36, 60]);

    // 情境 A：粉紅背景空槽位中央停放黑色箭頭滑鼠游標
    let mut cursor_only_tray = BgrImage::new(width, height, pink_bg);
    let slot_w = width / 3;
    let cursor_ox = slot_w + slot_w / 2 - 5;
    let cursor_oy = height / 2 - 8;
    draw_black_cursor_arrow(&mut cursor_only_tray, cursor_ox, cursor_oy, cell_px);

    let cursor_blur = gaussian_blur_3x3_bgr(&cursor_only_tray);
    let cal_a = auto_calibrate_colors(&board_img, &cursor_blur);
    let det_a = BlockDetector::default().detect_tray(&cursor_blur, &cal_a, Some(board_cell_px as f32));
    assert!(
        det_a.iter().all(|s| s.is_none()),
        "Empty slot with cursor should not be detected as 1x1, got: {:?}",
        det_a
    );

    // 情境 B：Slot 0 為真實粉紅 1x1 方塊、Slot 2 為黑色箭頭游標
    let mut mixed_tray = BgrImage::new(width, height, pink_bg);
    let ox_0 = slot_w / 2 - cell_px / 2;
    let oy_0 = height / 2 - cell_px / 2;
    draw_beveled_block(
        &mut mixed_tray,
        ox_0,
        oy_0,
        cell_px,
        0,
        [173, 152, 221],
        [225, 205, 250],
        [125, 95, 175],
    );
    draw_black_cursor_arrow(&mut mixed_tray, 2 * slot_w + slot_w / 2 - 5, cursor_oy, cell_px);

    let mixed_blur = gaussian_blur_3x3_bgr(&mixed_tray);
    let cal_b = auto_calibrate_colors(&board_img, &mixed_blur);
    let det_b = BlockDetector::default().detect_tray(&mixed_blur, &cal_b, Some(board_cell_px as f32));

    let slot0 = det_b[0].as_ref().expect("Real pink 1x1 block in slot 0 should be detected");
    assert_eq!(slot0.cells, vec![(0, 0)]);
    assert!(det_b[1].is_none(), "Slot 1 should remain empty");
    assert!(det_b[2].is_none(), "Slot 2 with cursor should remain empty");
}
