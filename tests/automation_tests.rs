use block_blast_assistant::automation::drag_debug::{
    analyze_board_delta, suggest_calibrated_config, AutoDragConfigSnapshot, DragOutcomeTag,
    DragSessionDebugRecord, DragStepDebugRecord,
};
use block_blast_assistant::automation::manual_trainer::{
    compute_sample_from_release, pick_training_target, summarize_training_samples, ManualDragSample,
};
use block_blast_assistant::automation::mouse_drag::{
    compute_drag_points, compute_drag_points_with_gain, AutoDragConfig,
};
use block_blast_assistant::models::{BlockShape, BoardDetection, PlacementStep, Region};

#[test]
fn test_compute_drag_points_with_scale_and_offset() {
    // 8x8 棋盤：每格 40x40 像素
    let board = Region::new(100, 200, 320, 320);
    // 下方三槽位：總寬 300，每槽寬 100
    let tray = Region::new(110, 560, 300, 100);

    // 2x2 方塊放在槽位 1（中間槽位），目標擺在棋盤 (row=2, col=3)
    let shape = BlockShape::new("2x2", vec![(0, 0), (0, 1), (1, 0), (1, 1)]).with_slot(1, None);
    let step = PlacementStep {
        slot_index: 1,
        shape,
        row: 2,
        col: 3,
        cleared_rows: vec![],
        cleared_cols: vec![],
        board_before: 0,
        board_after: 0,
    };

    // 偏移 -1.5 格（方塊浮在游標上方 1.5 格）
    let ((sx, sy), (tx, ty)) = compute_drag_points(board, tray, &step, -1.5);

    // 起點應在槽位 1 中心：(110 + 1.5 * 100, 560 + 50) = (260, 610)
    assert!((sx - 260.0).abs() < 1e-6);
    assert!((sy - 610.0).abs() < 1e-6);

    // 棋盤目標中心：
    // col=3, width=2 -> 100 + (3 + 1.0) * 40 = 260
    // row=2, height=2 -> 200 + (2 + 1.0) * 40 = 320
    // 加上方塊浮在游標上方 1.5 格（60px）-> 游標應停在 320 + 60 = 380
    assert!((tx - 260.0).abs() < 1e-6);
    assert!((ty - 380.0).abs() < 1e-6);
}

#[test]
fn test_analyze_board_delta_and_suggest_config() {
    let pre = BoardDetection::empty();
    let mut post = BoardDetection::empty();
    // 預期放在 row=2, col=3，實際落在 row=3, col=3（偏下 1 格）
    post.grid[3][3] = true;
    post.grid[3][4] = true;
    post.grid[4][3] = true;
    post.grid[4][4] = true;

    let shape = BlockShape::new("2x2", vec![(0, 0), (0, 1), (1, 0), (1, 1)]);
    let (added, dr, dc) = analyze_board_delta(&pre, &post, 2, 3, &shape);
    assert_eq!(added.len(), 4);
    assert!((dr.unwrap() - 1.0).abs() < 1e-5);
    assert!(dc.unwrap().abs() < 1e-5);

    let cfg = AutoDragConfig::default();
    let session = DragSessionDebugRecord {
        session_id: 1,
        os: "macos".to_string(),
        arch: "aarch64".to_string(),
        window_title: None,
        relative_to_window: false,
        board_region: Region::new(0, 0, 320, 320),
        tray_region: Region::new(0, 360, 320, 100),
        config: AutoDragConfigSnapshot::from_config(cfg, true),
        completed_steps: 1,
        total_planned_steps: 1,
        error: None,
        user_tag: DragOutcomeTag::OffsetTooLow,
        user_note: String::new(),
        steps: vec![DragStepDebugRecord {
            step_index: 0,
            slot_index: 0,
            shape_name: "2x2".to_string(),
            target_row: 2,
            target_col: 3,
            start_x: 50.0,
            start_y: 410.0,
            target_x: 160.0,
            target_y: 160.0,
            pre_focus_clicked: true,
            move_ms: 35,
            down_hold_ms: 160,
            drag_ms: 260,
            settle_ms: 90,
            drag_steps: 24,
            aborted: false,
            pre_tray_slot_energy: Some(0.3),
            post_tray_slot_energy: Some(0.02),
            tray_emptied: Some(true),
            pre_board_occupied: Some(0),
            post_board_occupied: Some(4),
            added_board_cells: added,
            estimated_delta_row: dr,
            estimated_delta_col: dc,
            failure_reason: None,
        }],
    };

    let suggested = suggest_calibrated_config(&[session], cfg);
    assert!(suggested.is_some());
    let (next_cfg, _) = suggested.unwrap();
    assert!(next_cfg.offset_cells_y > cfg.offset_cells_y);
}

#[test]
fn test_manual_training_pick_measure_and_summarize() {
    let board = Region::new(100, 100, 320, 320); // cell_h = 40.0
    let tray = Region::new(100, 460, 320, 100);
    let pre = BoardDetection::empty();
    let shape = BlockShape::new("2x2", vec![(0, 0), (0, 1), (1, 0), (1, 1)]);
    let tray_shapes = [Some(shape), None, None];

    let target = pick_training_target(&pre, &tray_shapes, board, tray, None)
        .expect("should pick a training target");
    assert_eq!(target.slot_index, 0);

    // 模擬使用者拖曳並把方塊實際放在 row=2, col=3（中心 y = 100 + (2 + 1.0)*40 = 220），
    // 而使用者放開滑鼠的 y 座標在 292（在方塊中心下方 72px = 1.8 格）
    let mut post = BoardDetection::empty();
    post.grid[2][3] = true;
    post.grid[2][4] = true;
    post.grid[3][3] = true;
    post.grid[3][4] = true;

    let sample1 = compute_sample_from_release(
        &target,
        &pre,
        &post,
        Some(true),
        (150.0, 510.0),
        (260.0, 292.0),
        180,
        280,
    )
    .expect("sample1 should succeed");
    assert!(sample1.used_actual_cells);
    assert!((sample1.offset_cells_y - (-1.8)).abs() < 1e-4);

    let mut sample2 = sample1.clone();
    sample2.offset_cells_y = -2.0;
    sample2.hold_ms = 200;
    sample2.duration_ms = 300;

    let mut sample3 = sample1.clone();
    sample3.offset_cells_y = -1.9;
    sample3.hold_ms = 190;
    sample3.duration_ms = 290;

    let linear_cfg = AutoDragConfig {
        gain_x: 1.0,
        gain_y: 1.0,
        ..AutoDragConfig::default()
    };
    let (calibrated, summary) =
        summarize_training_samples(&[sample1, sample2, sample3], linear_cfg)
            .expect("should summarize samples");
    assert!((calibrated.offset_cells_y - (-1.8)).abs() < 1e-4);
    assert_eq!(calibrated.hold_ms, 190);
    assert_eq!(calibrated.duration_ms, 290);
    assert!(summary.contains("3 次人工拖曳訓練"));
}

#[test]
fn test_compute_drag_points_with_gain() {
    // 模擬實際 Debug 報告的 iPhone 鏡像座標系
    let board = Region::new(949, 231, 310, 313);
    let tray = Region::new(953, 574, 297, 110);
    let shape_1x4 = BlockShape::new("1x4_1", vec![(0, 0), (1, 0), (2, 0), (3, 0)]).with_slot(0, None);
    let step = PlacementStep {
        slot_index: 0,
        shape: shape_1x4,
        row: 4,
        col: 7,
        cleared_rows: vec![],
        cleared_cols: vec![],
        board_before: 0,
        board_after: 0,
    };

    let ((sx, sy), (tx, ty)) =
        compute_drag_points_with_gain(board, tray, &step, -2.0, 1.45, 1.45);
    assert!((sx - 1002.5).abs() < 1e-6);
    assert!((sy - 629.0).abs() < 1e-6);
    // 應該有明顯往棋盤上方與右方移動，不會停留在槽位起點附近
    assert!(tx > sx + 100.0);
    assert!(ty < sy - 40.0);
}

#[test]
fn test_manual_training_linear_regression_gain_and_offset() {
    let cell_h = 40.0;
    let true_gx = 1.45;
    let true_gy = 1.50;
    let true_off_cells = -2.1;
    let lift_px = true_off_cells * cell_h;

    let make_sample = |down: (f64, f64), up: (f64, f64)| -> ManualDragSample {
        let bx = down.0 + true_gx * (up.0 - down.0);
        let by = down.1 + lift_px + true_gy * (up.1 - down.1);
        ManualDragSample {
            slot_index: 0,
            shape_name: "2x2".to_string(),
            target_row: 2,
            target_col: 3,
            hold_ms: 180,
            duration_ms: 260,
            offset_cells_y: true_off_cells as f32,
            used_actual_cells: true,
            actual_block_center_x: bx,
            actual_block_center_y: by,
            cell_h,
            down_pos: down,
            up_pos: up,
        }
    };

    let samples = vec![
        make_sample((100.0, 620.0), (160.0, 480.0)),
        make_sample((200.0, 620.0), (180.0, 390.0)),
        make_sample((300.0, 620.0), (240.0, 520.0)),
    ];

    let (calibrated, _) = summarize_training_samples(&samples, AutoDragConfig::default())
        .expect("should fit regression");
    assert!((calibrated.gain_x - true_gx as f32).abs() < 0.05);
    assert!((calibrated.gain_y - true_gy as f32).abs() < 0.05);
    assert!((calibrated.offset_cells_y - true_off_cells as f32).abs() < 0.05);
}

#[test]
fn test_suggest_config_unblocks_offset_too_low_without_delta() {
    let cfg = AutoDragConfig {
        offset_cells_y: -3.8,
        ..AutoDragConfig::default()
    };
    let session = DragSessionDebugRecord {
        session_id: 2,
        os: "macos".to_string(),
        arch: "aarch64".to_string(),
        window_title: None,
        relative_to_window: false,
        board_region: Region::new(949, 231, 310, 313),
        tray_region: Region::new(953, 574, 297, 110),
        config: AutoDragConfigSnapshot::from_config(cfg, true),
        completed_steps: 1,
        total_planned_steps: 1,
        error: None,
        user_tag: DragOutcomeTag::OffsetTooLow,
        user_note: String::new(),
        steps: vec![DragStepDebugRecord {
            step_index: 0,
            slot_index: 0,
            shape_name: "1x4_1".to_string(),
            target_row: 4,
            target_col: 7,
            start_x: 1002.5,
            start_y: 629.0,
            target_x: 1239.6,
            target_y: 614.4,
            pre_focus_clicked: true,
            move_ms: 43,
            down_hold_ms: 443,
            drag_ms: 950,
            settle_ms: 111,
            drag_steps: 24,
            aborted: false,
            pre_tray_slot_energy: Some(1.0),
            post_tray_slot_energy: Some(1.0),
            tray_emptied: Some(false),
            pre_board_occupied: Some(40),
            post_board_occupied: Some(40),
            added_board_cells: vec![],
            estimated_delta_row: None,
            estimated_delta_col: None,
            failure_reason: None,
        }],
    };

    let (next_cfg, reason) =
        suggest_calibrated_config(&[session], cfg).expect("should suggest adjustment");
    assert!(next_cfg.offset_cells_y > cfg.offset_cells_y);
    assert!(reason.contains("放太低"));
}

#[test]
fn test_visual_tracker_dual_feature_detects_floating_block_and_preview() {
    use block_blast_assistant::automation::visual_tracker::track_dragged_block;
    use block_blast_assistant::models::ColorCalibration;
    use block_blast_assistant::vision::img::BgrImage;

    let size = 160usize; // 20px per cell
    let mut base_data = vec![0u8; size * size * 3];
    for px in base_data.chunks_exact_mut(3) {
        px[0] = 55;
        px[1] = 35;
        px[2] = 25;
    }
    let baseline = BgrImage::from_raw(size, size, base_data.clone());

    let mut curr_data = base_data;
    // 在 (row=2..4, col=3..5) 繪製亮橘色 2×2 浮空方塊
    for y in 40..80 {
        for x in 60..100 {
            let idx = (y * size + x) * 3;
            curr_data[idx] = 40;
            curr_data[idx + 1] = 165;
            curr_data[idx + 2] = 245;
        }
    }
    let current = BgrImage::from_raw(size, size, curr_data);
    let shape = BlockShape::new("2x2", vec![(0, 0), (0, 1), (1, 0), (1, 1)]);
    let colors = ColorCalibration::default();

    let tracked = track_dragged_block(&baseline, &current, &shape, &colors)
        .expect("should track floating 2x2 block");
    assert!(tracked.dual_confirmed);
    assert!((tracked.row_f - 2.0).abs() < 0.15);
    assert!((tracked.col_f - 3.0).abs() < 0.15);
    assert!(tracked.confidence > 0.75);
}

#[test]
fn test_visual_tracker_returns_none_when_unchanged() {
    use block_blast_assistant::automation::visual_tracker::track_dragged_block;
    use block_blast_assistant::models::ColorCalibration;
    use block_blast_assistant::vision::img::BgrImage;

    let size = 160usize;
    let data = vec![40u8; size * size * 3];
    let img = BgrImage::from_raw(size, size, data);
    let shape = BlockShape::new("1x2", vec![(0, 0), (0, 1)]);

    assert!(track_dragged_block(&img, &img, &shape, &ColorCalibration::default()).is_none());
}

#[test]
fn test_fit_servo_samples_recovers_gain_and_offset() {
    use block_blast_assistant::automation::visual_tracker::{fit_servo_samples, ServoSample};

    let true_gx = 1.52_f64;
    let true_gy = 1.44_f64;
    let true_off_cells = -2.1_f64;
    let cell_h = 40.0_f64;
    let start_x = 1000.0;
    let start_y = 630.0;

    let samples: Vec<ServoSample> = [
        (0.0, -120.0, 1.0),
        (50.0, -160.0, 1.0),
        (-40.0, -210.0, 1.0),
        (80.0, -240.0, 3.0),
    ]
    .into_iter()
    .map(|(dx, dy, weight)| ServoSample {
        start_x,
        start_y,
        cursor_x: start_x + dx,
        cursor_y: start_y + dy,
        block_center_x: start_x + true_gx * dx,
        block_center_y: start_y + true_off_cells * cell_h + true_gy * dy,
        cell_h,
        weight,
    })
    .collect();

    let fitted = fit_servo_samples(&samples, AutoDragConfig::default()).expect("should fit");
    assert!((fitted.gain_x - true_gx as f32).abs() < 0.02);
    assert!((fitted.gain_y - true_gy as f32).abs() < 0.02);
    assert!((fitted.offset_cells_y - true_off_cells as f32).abs() < 0.02);
}

#[test]
fn test_pick_calibration_target_selects_distinct_quadrants() {
    use block_blast_assistant::automation::visual_servo::pick_calibration_target;
    use block_blast_assistant::models::BoardDetection;

    let board = BoardDetection::empty();
    let board_reg = Region::new(100, 100, 320, 320);
    let tray_reg = Region::new(100, 450, 320, 100);
    let shapes = [
        Some(BlockShape::new("2x2", vec![(0, 0), (0, 1), (1, 0), (1, 1)])),
        Some(BlockShape::new("1x2", vec![(0, 0), (0, 1)])),
        None,
    ];

    let first = pick_calibration_target(&board, &shapes, board_reg, tray_reg, &[], None)
        .expect("should pick first target");
    let second = pick_calibration_target(
        &board,
        &shapes,
        board_reg,
        tray_reg,
        &[first.slot_index],
        Some(first.quadrant),
    )
    .expect("should pick second target");

    assert_ne!(first.slot_index, second.slot_index);
    assert_ne!(first.quadrant, second.quadrant);
}

#[test]
fn test_diagonal_d3_not_confused_with_3x3() {
    use block_blast_assistant::shapes::match_mask_to_shape;
    use block_blast_assistant::vision::img::MaskImage;

    let size = 90usize;
    let cell = 30usize;
    // 建立斜 3 格遮罩（左下到右上：row=0 col=2, row=1 col=1, row=2 col=0）
    let mut diag_mask = MaskImage::zeros(size, size);
    for &(r, c) in &[(0usize, 2usize), (1, 1), (2, 0)] {
        for y in (r * cell)..((r + 1) * cell) {
            for x in (c * cell)..((c + 1) * cell) {
                diag_mask.set(x, y, 255);
            }
        }
    }
    let (matched_diag, conf_diag) = match_mask_to_shape(&diag_mask, Some(30.0), None);
    assert_eq!(matched_diag.name, "D3_1");
    assert!(conf_diag > 0.70, "diag conf too low: {conf_diag}");

    // 建立實心 3×3 遮罩
    let solid_mask = MaskImage {
        width: size,
        height: size,
        data: vec![255; size * size],
    };
    let (matched_solid, conf_solid) = match_mask_to_shape(&solid_mask, Some(30.0), None);
    assert_eq!(matched_solid.name, "3x3");
    assert!(conf_solid > 0.85, "solid conf too low: {conf_solid}");
}

#[test]
fn test_visual_tracker_reports_scale_and_bbox() {
    use block_blast_assistant::automation::visual_tracker::track_dragged_block;
    use block_blast_assistant::models::ColorCalibration;
    use block_blast_assistant::vision::img::BgrImage;

    let size = 160usize; // cell_w = cell_h = 20px
    let mut base_data = vec![0u8; size * size * 3];
    for px in base_data.chunks_exact_mut(3) {
        px[0] = 55;
        px[1] = 35;
        px[2] = 25;
    }
    let baseline = BgrImage::from_raw(size, size, base_data.clone());

    let mut curr_data = base_data;
    // 在約 (row=2, col=3) 繪製略放大 1.1x 的 2×2 浮空方塊 (44×44 px)
    for y in 40..84 {
        for x in 60..104 {
            let idx = (y * size + x) * 3;
            curr_data[idx] = 40;
            curr_data[idx + 1] = 165;
            curr_data[idx + 2] = 245;
        }
    }
    let current = BgrImage::from_raw(size, size, curr_data);
    let shape = BlockShape::new("2x2", vec![(0, 0), (0, 1), (1, 0), (1, 1)]);

    let tracked = track_dragged_block(&baseline, &current, &shape, &ColorCalibration::default())
        .expect("should track scaled block");
    assert!((tracked.detected_scale - 1.10).abs() < 0.08);
    assert!((tracked.bbox_cells.0 - 2.0).abs() < 0.1);
    assert!((tracked.bbox_cells.1 - 3.0).abs() < 0.1);
}

#[test]
fn test_blend_online_calibration_smoothly_updates() {
    use block_blast_assistant::automation::visual_tracker::{
        blend_online_calibration, ServoSample,
    };

    let base = AutoDragConfig {
        gain_x: 1.30,
        gain_y: 1.30,
        offset_cells_y: -1.80,
        ..AutoDragConfig::default()
    };
    let true_gx = 1.60_f64;
    let true_gy = 1.50_f64;
    let true_off = -2.20_f64;
    let cell_h = 40.0_f64;
    let samples: Vec<ServoSample> = [
        (0.0, -100.0, 1.0),
        (60.0, -180.0, 1.0),
        (-50.0, -240.0, 3.0),
    ]
    .into_iter()
    .map(|(dx, dy, weight)| ServoSample {
        start_x: 500.0,
        start_y: 600.0,
        cursor_x: 500.0 + dx,
        cursor_y: 600.0 + dy,
        block_center_x: 500.0 + true_gx * dx,
        block_center_y: 600.0 + true_off * cell_h + true_gy * dy,
        cell_h,
        weight,
    })
    .collect();

    let updated = blend_online_calibration(base, &samples, 0.25).expect("should blend");
    assert!(updated.gain_x > base.gain_x && updated.gain_x < true_gx as f32);
    assert!(updated.gain_y > base.gain_y && updated.gain_y < true_gy as f32);
    assert!(updated.offset_cells_y < base.offset_cells_y && updated.offset_cells_y > true_off as f32);
}

#[test]
fn test_clamp_cursor_strictly_stays_within_board_x_and_top() {
    use block_blast_assistant::automation::visual_servo::clamp_cursor_to_board_for_servo;

    let board = Region::new(949, 231, 310, 313);
    let tray = Region::new(953, 574, 297, 110);

    // 嘗試往棋盤右外側與頂緣上方拖曳，必須被嚴格限制在棋盤內
    let (rx, ry) = clamp_cursor_to_board_for_servo(1500.0, 100.0, board, tray);
    assert!(rx <= (board.left + board.width) as f64 - 2.0);
    assert!(ry >= board.top as f64 + 2.0);

    // 嘗試往棋盤左外側與槽位底緣下方拖曳
    let (lx, ly) = clamp_cursor_to_board_for_servo(700.0, 900.0, board, tray);
    assert!(lx >= board.left as f64 + 2.0);
    assert!(ly <= (tray.top + tray.height) as f64 - 2.0);
}

#[test]
fn test_compute_clamped_wiggle_targets_never_leave_board() {
    use block_blast_assistant::automation::visual_servo::compute_clamped_wiggle_targets;

    let board = Region::new(100, 200, 320, 320);
    let tray = Region::new(100, 550, 320, 100);

    // 貼近棋盤右上角時，晃動點仍不可越界
    let pts = compute_clamped_wiggle_targets(416.0, 204.0, 14.0, board, tray);
    for (x, y, _) in pts {
        assert!(x >= 102.0 && x <= 418.0, "x out of board: {x}");
        assert!(y >= 202.0 && y <= 648.0, "y out of bounds: {y}");
    }
    // 至少會有一個 X 方向點是往左安全移動的
    assert!(pts.iter().any(|(x, _, is_x)| *is_x && *x < 410.0));
    // Y 方向點應往安全下方移動
    assert!(pts.iter().any(|(_, y, is_x)| !*is_x && *y > 210.0));
}

#[test]
fn test_visual_tracker_rejects_tiny_outlier_and_line_preview_jump() {
    use block_blast_assistant::automation::visual_tracker::track_dragged_block_with_prior;
    use block_blast_assistant::models::ColorCalibration;
    use block_blast_assistant::vision::img::BgrImage;

    let size = 160usize; // cell_w = cell_h = 20px
    let mut base_data = vec![0u8; size * size * 3];
    for px in base_data.chunks_exact_mut(3) {
        px[0] = 55;
        px[1] = 35;
        px[2] = 25;
    }
    let baseline = BgrImage::from_raw(size, size, base_data.clone());

    let mut curr_data = base_data;
    // 左側放置一個異常小的碎片（約 0.5x，模擬錄影中誤抓的左側殘影）
    for y in 100..118 {
        for x in 10..28 {
            let idx = (y * size + x) * 3;
            curr_data[idx] = 40;
            curr_data[idx + 1] = 200;
            curr_data[idx + 2] = 60;
        }
    }
    // 右下方目標附近放置真實的 2x2 綠色浮空方塊（row=5..7, col=5..7）
    for y in 100..140 {
        for x in 100..140 {
            let idx = (y * size + x) * 3;
            curr_data[idx] = 40;
            curr_data[idx + 1] = 200;
            curr_data[idx + 2] = 60;
        }
    }
    let current = BgrImage::from_raw(size, size, curr_data);
    let shape = BlockShape::new("2x2", vec![(0, 0), (0, 1), (1, 0), (1, 1)]);

    // 傳入靠近右側目標的預測中心 (120, 120)
    let tracked = track_dragged_block_with_prior(
        &baseline,
        &current,
        &shape,
        &ColorCalibration::default(),
        Some((120.0, 120.0)),
    )
    .expect("should track true 2x2 near prior");
    assert!(tracked.col_f >= 4.5 && tracked.col_f <= 5.5, "got col_f={}", tracked.col_f);
    assert!(tracked.detected_scale >= 0.85 && tracked.detected_scale <= 1.2);
}

#[test]
fn test_servo_step_delta_moves_toward_target_and_clamps_length() {
    use block_blast_assistant::automation::visual_servo::{
        compute_servo_step_delta, is_tracking_jump_outlier,
    };

    // 目標在右上方（err_x > 0, err_y < 0）
    let (dx, dy) = compute_servo_step_delta(120.0, -80.0, 1.5, 1.2, 30.0);
    assert!(dx > 0.0 && dy < 0.0);
    assert!((dx * dx + dy * dy).sqrt() <= 30.01);

    // 突發瞬移超過 2.2 格必須判為 outlier
    assert!(is_tracking_jump_outlier(20.0, 100.0, 140.0, 100.0, 20.0, 20.0, 2.2));
    assert!(!is_tracking_jump_outlier(148.0, 104.0, 140.0, 100.0, 20.0, 20.0, 2.2));
}

#[test]
fn test_bottom_right_anchor_selection_and_center_conversion() {
    use block_blast_assistant::automation::hold_calibrator::block_center_from_anchor;
    use block_blast_assistant::automation::visual_tracker::find_bottom_right_anchor;

    let sq3 = BlockShape::new(
        "3x3",
        vec![
            (0, 0), (0, 1), (0, 2),
            (1, 0), (1, 1), (1, 2),
            (2, 0), (2, 1), (2, 2),
        ],
    );
    assert_eq!(find_bottom_right_anchor(&sq3), (2, 2));

    let l_shape = BlockShape::new("L4", vec![(0, 0), (1, 0), (2, 0), (2, 1)]);
    assert_eq!(find_bottom_right_anchor(&l_shape), (2, 1));

    // cell_w=40, cell_h=40: 3x3 中心在 (200, 200) -> 最右下格 (2,2) 中心應在 (240, 240)
    let (cx, cy) = block_center_from_anchor(240.0, 240.0, &sq3, 40.0, 40.0);
    assert!((cx - 200.0).abs() < 1e-6);
    assert!((cy - 200.0).abs() < 1e-6);
}

#[test]
fn test_servo_timings_scale_with_move_speed() {
    use block_blast_assistant::automation::visual_servo::compute_servo_timings;

    let fast = compute_servo_timings(120);
    let mid = compute_servo_timings(260);
    let slow = compute_servo_timings(900);

    assert!(fast.track_wait_ms < mid.track_wait_ms);
    assert!(mid.track_wait_ms < slow.track_wait_ms);
    assert!(mid.sub_step_ms < slow.sub_step_ms);
    assert!(mid.timeout_ms < slow.timeout_ms);
}

#[test]
fn test_fit_hold_anchor_samples_switches_to_absolute_mode() {
    use block_blast_assistant::automation::hold_calibrator::{
        fit_hold_anchor_samples, HoldAnchorSample, HoldAnchorStop,
    };
    use block_blast_assistant::models::DragMode;

    let start_x = 300.0;
    let start_y = 600.0;
    let cell = 40.0;
    let true_gx = 1.50;
    let true_gy = 1.40;
    let true_lift_px = -1.8 * cell;

    let make = |stop: HoldAnchorStop, cur_x: f64, cur_y: f64, w: f64| HoldAnchorSample {
        stop,
        start_x,
        start_y,
        cursor_x: cur_x,
        cursor_y: cur_y,
        block_center_x: start_x + true_gx * (cur_x - start_x),
        block_center_y: start_y + true_lift_px + true_gy * (cur_y - start_y),
        anchor_x: start_x + true_gx * (cur_x - start_x) + cell,
        anchor_y: start_y + true_lift_px + true_gy * (cur_y - start_y) + cell,
        cell_w: cell,
        cell_h: cell,
        weight: w,
    };

    let samples = vec![
        make(HoldAnchorStop::BottomRight, 340.0, 560.0, 2.0),
        make(HoldAnchorStop::MoveUp, 340.0, 480.0, 0.9),
        make(HoldAnchorStop::MoveUp, 340.0, 400.0, 2.0),
        make(HoldAnchorStop::TopLeft, 200.0, 380.0, 2.0),
    ];

    let (cfg, summary) =
        fit_hold_anchor_samples(&samples, AutoDragConfig::default()).expect("should fit");
    assert_eq!(cfg.mode, DragMode::FastOpenLoop);
    assert!((cfg.gain_x as f64 - true_gx).abs() < 0.05, "got {}", cfg.gain_x);
    assert!((cfg.gain_y as f64 - true_gy).abs() < 0.05, "got {}", cfg.gain_y);
    assert!((cfg.offset_cells_y - (-1.8)).abs() < 0.08, "got {}", cfg.offset_cells_y);
    assert!(summary.contains("絕對位置直達"));
}

#[test]
fn test_tracker_rejects_oversized_merged_preview_blob() {
    use block_blast_assistant::automation::visual_tracker::track_dragged_block_with_prior;
    use block_blast_assistant::models::ColorCalibration;
    use block_blast_assistant::vision::img::BgrImage;

    // 8x8 棋盤 160x160（每格 20px）
    let size = 160usize;
    let baseline = BgrImage::from_raw(size, size, vec![45u8; size * size * 3]);
    let mut curr_data = vec![45u8; size * size * 3];

    // 模擬錄影 f_08 的污染狀況：3x3 方塊與左側預覽黏合成 4 欄寬（1.33x，cols 4..8）
    for y in 0..60 {
        for x in 80..160 {
            let idx = (y * size + x) * 3;
            curr_data[idx] = 40;
            curr_data[idx + 1] = 200;
            curr_data[idx + 2] = 60;
        }
    }
    let current = BgrImage::from_raw(size, size, curr_data);
    let sq3 = BlockShape::new(
        "3x3",
        vec![
            (0, 0), (0, 1), (0, 2),
            (1, 0), (1, 1), (1, 2),
            (2, 0), (2, 1), (2, 2),
        ],
    );

    let tracked = track_dragged_block_with_prior(
        &baseline,
        &current,
        &sq3,
        &ColorCalibration::default(),
        Some((120.0, 30.0)),
    );
    // 被 4 欄黏合的 blob 不應該以 blob_area_px > 0（1.33x 縮放）通過連通塊過濾
    if let Some(st) = tracked {
        assert_eq!(st.blob_area_px, 0, "oversized 1.33x blob should be rejected, got scale={}", st.detected_scale);
    }
}

#[test]
fn test_post_matches_expected_placement_with_line_clear() {
    use block_blast_assistant::automation::visual_servo::post_matches_expected_placement;

    let mut pre = BoardDetection::empty();
    // 第 7 列預先填滿 col 2..8，放入 2x2 到 (row=6, col=0) 將觸發第 7 列整列消除
    for c in 2..8 {
        pre.grid[7][c] = true;
    }

    let shape = BlockShape::new("2x2", vec![(0, 0), (0, 1), (1, 0), (1, 1)]);
    let mut post = BoardDetection::empty();
    // 消除後僅保留第 6 列剛放入的 (6,0) 與 (6,1)，新增格數 2 < 方塊格數 4
    post.grid[6][0] = true;
    post.grid[6][1] = true;

    let (added, _, _) = analyze_board_delta(&pre, &post, 6, 0, &shape);
    assert!(added.len() < shape.cells.len());

    let (matched, cleared_lines, expected_bits) =
        post_matches_expected_placement(&pre, &post, 6, 0, &shape, true);
    assert!(matched, "line-clear placement should still match expected board");
    assert_eq!(cleared_lines, 1);
    assert_eq!(post.to_bitboard(), expected_bits);

    // 若槽位未清空，消行後不應誤判為成功
    let (not_emptied_match, _, _) =
        post_matches_expected_placement(&pre, &post, 6, 0, &shape, false);
    assert!(!not_emptied_match);
}
