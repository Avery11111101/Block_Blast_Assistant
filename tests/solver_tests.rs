//! 三塊全排列求解器單元測試（順序相依消除、Combo 優先、效能驗證）。

use block_blast_assistant::shapes::find_shape_by_cells;
use block_blast_assistant::solver::search::BlockBlastSolver;

fn grid_to_bits(rows: &[&str]) -> u64 {
    let mut bits = 0u64;
    for (r, line) in rows.iter().enumerate() {
        for (c, ch) in line.chars().enumerate() {
            if ch == '#' {
                bits |= 1u64 << (r * 8 + c);
            }
        }
    }
    bits
}

#[test]
fn test_clear_unlocks_next_piece() {
    let solver = BlockBlastSolver::default();
    let board = grid_to_bits(&[
        "#######.",
        "#######.",
        "#######.",
        "#######.",
        "######.#",
        "#####.##",
        "####.###",
        "###.####",
    ]);

    let mut cells_3x3 = Vec::new();
    for r in 0..3 {
        for c in 0..3 {
            cells_3x3.push((r, c));
        }
    }
    let big_3x3 = find_shape_by_cells(&cells_3x3).with_slot(0, None);
    let bar_3x1 = find_shape_by_cells(&[(0, 0), (1, 0), (2, 0)]).with_slot(1, None);
    let dot_1x1 = find_shape_by_cells(&[(0, 0)]).with_slot(2, None);

    let plan = solver
        .solve(board, &[Some(big_3x3), Some(bar_3x1), Some(dot_1x1)])
        .expect("should find valid chained solution");

    assert_eq!(plan.steps.len(), 3);
    let pos_bar = plan.steps.iter().position(|s| s.slot_index == 1).unwrap();
    let pos_big = plan.steps.iter().position(|s| s.slot_index == 0).unwrap();
    assert!(pos_bar < pos_big);
    assert!(plan.total_lines_cleared >= 3);
}

#[test]
fn test_combo_priority_over_non_clearing() {
    let solver = BlockBlastSolver::default();
    let board = grid_to_bits(&[
        ".......#",
        "........",
        "........",
        "........",
        "........",
        "........",
        "........",
        "#######.",
    ]);
    let dot = find_shape_by_cells(&[(0, 0)]).with_slot(0, None);
    let bar2 = find_shape_by_cells(&[(0, 0), (0, 1)]).with_slot(1, None);
    let sq2 = find_shape_by_cells(&[(0, 0), (0, 1), (1, 0), (1, 1)]).with_slot(2, None);

    let plan = solver
        .solve(board, &[Some(dot), Some(bar2), Some(sq2)])
        .expect("should find combo plan");
    assert!(plan.total_lines_cleared >= 1);
    assert!(plan.elapsed_ms < 500.0);
}

#[test]
fn test_unsolvable_returns_none() {
    let solver = BlockBlastSolver::default();
    let board = grid_to_bits(&[
        "#.######",
        "###.####",
        "#.######",
        "####.###",
        "##.#####",
        "#####.##",
        "#.######",
        "###.####",
    ]);
    let mut cells_3x3 = Vec::new();
    for r in 0..3 {
        for c in 0..3 {
            cells_3x3.push((r, c));
        }
    }
    let big_3x3 = find_shape_by_cells(&cells_3x3).with_slot(0, None);
    let plan = solver.solve(board, &[Some(big_3x3), None, None]);
    assert!(plan.is_none());
}
