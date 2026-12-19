use block_blast_assistant::automation::drag_debug::{
    analyze_board_delta, suggest_calibrated_config, AutoDragConfigSnapshot, DragOutcomeTag,
    DragSessionDebugRecord, DragStepDebugRecord,
};
use block_blast_assistant::automation::manual_trainer::{
    compute_sample_from_release, pick_training_target, summarize_training_samples,
};
use block_blast_assistant::automation::mouse_drag::{compute_drag_points, AutoDragConfig};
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

    let (calibrated, summary) =
        summarize_training_samples(&[sample1, sample2, sample3], AutoDragConfig::default())
            .expect("should summarize samples");
    assert!((calibrated.offset_cells_y - (-1.9)).abs() < 1e-4);
    assert_eq!(calibrated.hold_ms, 190);
    assert_eq!(calibrated.duration_ms, 290);
    assert!(summary.contains("3 次人工拖曳訓練"));
}
