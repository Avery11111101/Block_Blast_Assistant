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
