//! Bitboard 放塊與橫直同步消除單元測試。

use block_blast_assistant::solver::bitboard::{apply_move, can_place};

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
fn test_simultaneous_row_and_col_clear() {
    let board = grid_to_bits(&[
        "...#....",
        "...#....",
        "###.####",
        "...#....",
        "...#....",
        "...#....",
        "...#....",
        "...#....",
    ]);
    let piece_mask = 1u64 << (2 * 8 + 3);
    assert!(can_place(board, piece_mask));

    let (after, c_rows, c_cols) = apply_move(board, piece_mask);
    assert_eq!(c_rows, vec![2]);
    assert_eq!(c_cols, vec![3]);
    assert_eq!(after, 0);
}

#[test]
fn test_overlap_rejected() {
    let board = 1u64 << 0;
    assert!(!can_place(board, 1u64 << 0));
    assert!(can_place(board, 1u64 << 1));
}
