use block_blast_assistant::automation::mouse_drag::compute_drag_points;
use block_blast_assistant::models::{BlockShape, PlacementStep, Region};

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
