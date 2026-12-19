//! 三塊方塊全排列（含消除連鎖模擬）最佳路徑搜尋器。

use std::collections::HashSet;
use std::time::Instant;

use crate::models::{BlockShape, PlacementStep, SolutionPlan};
use crate::solver::bitboard::{apply_move, can_place, shape_placements};
use crate::solver::evaluator::{
    evaluate_board_cleanliness, multi_line_bonus, score_complete_plan,
};

/// 搜尋所有待放方塊（1～3 塊）的完整放置順序與位置。
/// - 支援「放完一塊 → 橫直同步消除 → 再放下一塊」的連鎖機制。
/// - 優先使用帶消除保護的 Beam DFS 達成亞毫秒級響應；
///   若 Beam 搜尋無解，自動切換為無剪枝完整搜尋，確保絕不漏解。
#[derive(Debug, Clone)]
pub struct BlockBlastSolver {
    pub beam_widths: [usize; 3],
}

impl Default for BlockBlastSolver {
    fn default() -> Self {
        Self {
            beam_widths: [18, 14, 10],
        }
    }
}

impl BlockBlastSolver {
    pub fn new(beam_widths: [usize; 3]) -> Self {
        Self { beam_widths }
    }

    pub fn solve(&self, board: u64, tray_shapes: &[Option<BlockShape>]) -> Option<SolutionPlan> {
        let t0 = Instant::now();
        let active_shapes: Vec<BlockShape> = tray_shapes
            .iter()
            .filter_map(|opt| opt.as_ref())
            .filter(|s| s.size() > 0)
            .cloned()
            .collect();

        if active_shapes.is_empty() {
            return None;
        }

        // 先執行高速 Beam 搜尋
        let mut best = self.search_all_orders(board, &active_shapes, true);
        // 若 Beam 搜尋找不到可行解（例如極窄殘局），自動退回精確完整搜尋確認
        if best.is_none() {
            best = self.search_all_orders(board, &active_shapes, false);
        }

        best.map(|mut plan| {
            plan.elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
            plan
        })
    }

    fn search_all_orders(
        &self,
        board: u64,
        shapes: &[BlockShape],
        use_beam: bool,
    ) -> Option<SolutionPlan> {
        let perms = generate_index_permutations(shapes.len());
        let mut best_plan: Option<SolutionPlan> = None;
        let mut seen_signatures: HashSet<Vec<Vec<(i32, i32)>>> = HashSet::new();

        for perm in perms {
            let order: Vec<&BlockShape> = perm.iter().map(|&idx| &shapes[idx]).collect();
            let sig: Vec<Vec<(i32, i32)>> = order.iter().map(|s| s.cells.clone()).collect();
            if !seen_signatures.insert(sig) {
                continue;
            }

            let mut steps_acc = Vec::with_capacity(order.len());
            let plan = self.dfs(
                board,
                &order,
                0,
                &mut steps_acc,
                0,
                0.0,
                0,
                use_beam,
                best_plan.as_ref(),
            );
            if let Some(p) = plan {
                if best_plan.as_ref().map_or(true, |b| p.score > b.score) {
                    best_plan = Some(p);
                }
            }
        }

        best_plan
    }

    #[allow(clippy::too_many_arguments)]
    fn dfs(
        &self,
        board: u64,
        order: &[&BlockShape],
        depth: usize,
        steps_acc: &mut Vec<PlacementStep>,
        total_lines: usize,
        multi_bonus_acc: f64,
        combo_steps: usize,
        use_beam: bool,
        best_so_far: Option<&SolutionPlan>,
    ) -> Option<SolutionPlan> {
        if depth == order.len() {
            let final_score =
                score_complete_plan(board, total_lines, multi_bonus_acc, combo_steps);
            return Some(SolutionPlan {
                steps: steps_acc.clone(),
                score: final_score,
                total_lines_cleared: total_lines,
                combo_steps,
                is_all_clear: board == 0,
                elapsed_ms: 0.0,
            });
        }

        let shape = order[depth];
        let placements = shape_placements(shape);
        let is_last = depth == order.len() - 1;

        struct Candidate {
            score: f64,
            row: usize,
            col: usize,
            next_board: u64,
            cleared_rows: Vec<usize>,
            cleared_cols: Vec<usize>,
        }

        let mut candidates: Vec<Candidate> = Vec::with_capacity(placements.len());
        for (r, c, mask) in placements {
            if !can_place(board, mask) {
                continue;
            }
            let (next_board, c_rows, c_cols) = apply_move(board, mask);
            let lines = c_rows.len() + c_cols.len();

            let cand_score = if is_last {
                let m_bonus = multi_line_bonus(lines);
                score_complete_plan(
                    next_board,
                    total_lines + lines,
                    multi_bonus_acc + m_bonus,
                    combo_steps + usize::from(lines > 0),
                )
            } else {
                evaluate_board_cleanliness(next_board)
                    + (lines as f64) * 70.0
                    + multi_line_bonus(lines)
            };

            candidates.push(Candidate {
                score: cand_score,
                row: r,
                col: c,
                next_board,
                cleared_rows: c_rows,
                cleared_cols: c_cols,
            });
        }

        if candidates.is_empty() {
            return None;
        }

        if is_last {
            let best_cand = candidates
                .into_iter()
                .max_by(|a, b| a.score.total_cmp(&b.score))?;
            let lines = best_cand.cleared_rows.len() + best_cand.cleared_cols.len();
            let step = PlacementStep {
                slot_index: shape.slot_index,
                shape: (*shape).clone(),
                row: best_cand.row,
                col: best_cand.col,
                cleared_rows: best_cand.cleared_rows,
                cleared_cols: best_cand.cleared_cols,
                board_before: board,
                board_after: best_cand.next_board,
            };
            let mut full_steps = steps_acc.clone();
            full_steps.push(step);
            return Some(SolutionPlan {
                steps: full_steps,
                score: best_cand.score,
                total_lines_cleared: total_lines + lines,
                combo_steps: combo_steps + usize::from(lines > 0),
                is_all_clear: best_cand.next_board == 0,
                elapsed_ms: 0.0,
            });
        }

        candidates.sort_by(|a, b| b.score.total_cmp(&a.score));

        if use_beam {
            let width = self.beam_widths[depth.min(self.beam_widths.len() - 1)];
            let mut clearing = Vec::new();
            let mut non_clearing = Vec::new();
            for cand in candidates {
                if !cand.cleared_rows.is_empty() || !cand.cleared_cols.is_empty() {
                    clearing.push(cand);
                } else {
                    non_clearing.push(cand);
                }
            }

            let keep_clear = (width / 2).max(8);
            let mut selected = Vec::with_capacity(width);
            let mut clear_iter = clearing.into_iter();
            for _ in 0..keep_clear {
                if let Some(c) = clear_iter.next() {
                    selected.push(c);
                } else {
                    break;
                }
            }
            let remaining = width.saturating_sub(selected.len());
            selected.extend(non_clearing.into_iter().take(remaining));
            if selected.len() < width {
                let extra = width - selected.len();
                selected.extend(clear_iter.take(extra));
            }
            candidates = selected;
        }

        let mut local_best: Option<SolutionPlan> = best_so_far.cloned();
        for cand in candidates {
            let lines = cand.cleared_rows.len() + cand.cleared_cols.len();
            let step = PlacementStep {
                slot_index: shape.slot_index,
                shape: (*shape).clone(),
                row: cand.row,
                col: cand.col,
                cleared_rows: cand.cleared_rows,
                cleared_cols: cand.cleared_cols,
                board_before: board,
                board_after: cand.next_board,
            };
            steps_acc.push(step);
            let res = self.dfs(
                cand.next_board,
                order,
                depth + 1,
                steps_acc,
                total_lines + lines,
                multi_bonus_acc + multi_line_bonus(lines),
                combo_steps + usize::from(lines > 0),
                use_beam,
                local_best.as_ref(),
            );
            steps_acc.pop();

            if let Some(plan) = res {
                if local_best.as_ref().map_or(true, |b| plan.score > b.score) {
                    local_best = Some(plan);
                }
            }
        }

        local_best
    }
}

/// 產生 `0..n` 的所有排列（n ≤ 3 時最多 6 種）。
fn generate_index_permutations(n: usize) -> Vec<Vec<usize>> {
    let mut results = Vec::new();
    let mut current: Vec<usize> = (0..n).collect();
    fn heap_perm(k: usize, arr: &mut [usize], out: &mut Vec<Vec<usize>>) {
        if k == 1 {
            out.push(arr.to_vec());
            return;
        }
        heap_perm(k - 1, arr, out);
        for i in 0..(k - 1) {
            if k % 2 == 0 {
                arr.swap(i, k - 1);
            } else {
                arr.swap(0, k - 1);
            }
            heap_perm(k - 1, arr, out);
        }
    }
    if n > 0 {
        heap_perm(n, &mut current, &mut results);
    }
    results
}
