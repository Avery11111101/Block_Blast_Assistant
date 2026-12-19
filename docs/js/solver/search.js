//! 三塊方塊全排列（含消除連鎖模擬）最佳路徑搜尋器。

import { applyMove, canPlace, generatePlacements } from './bitboard.js';
import {
  evaluateBoardCleanliness,
  multiLineBonus,
  scoreCompletePlan,
} from './evaluator.js';

/** 產生 `0..n` 的所有排列（n ≤ 3 時最多 6 種）。 */
function generateIndexPermutations(n) {
  const results = [];
  if (n === 0) return results;
  const current = Array.from({ length: n }, (_, i) => i);

  function heapPerm(k, arr) {
    if (k === 1) {
      results.push(arr.slice());
      return;
    }
    heapPerm(k - 1, arr);
    for (let i = 0; i < k - 1; i++) {
      const swapIdx = k % 2 === 0 ? i : 0;
      const tmp = arr[swapIdx];
      arr[swapIdx] = arr[k - 1];
      arr[k - 1] = tmp;
      heapPerm(k - 1, arr);
    }
  }

  heapPerm(n, current);
  return results;
}

/**
 * 搜尋所有待放方塊（1～3 塊）的完整放置順序與位置。
 * 優先使用帶消除保護的 Beam DFS；若無解則自動切換為完整搜尋。
 */
export class BlockBlastSolver {
  constructor(beamWidths = [18, 14, 10]) {
    this.beamWidths = beamWidths;
  }

  solve(board, trayShapes) {
    const t0 = performance.now();
    const activeShapes = trayShapes.filter((s) => s && s.cells && s.cells.length > 0);
    if (activeShapes.length === 0) {
      return null;
    }

    let best = this.#searchAllOrders(board, activeShapes, true);
    if (!best) {
      best = this.#searchAllOrders(board, activeShapes, false);
    }

    if (best) {
      best.elapsedMs = performance.now() - t0;
    }
    return best;
  }

  #searchAllOrders(board, shapes, useBeam) {
    const perms = generateIndexPermutations(shapes.length);
    let bestPlan = null;
    const seenSignatures = new Set();

    for (const perm of perms) {
      const order = perm.map((idx) => shapes[idx]);
      const sig = order
        .map((s) => s.cells.map(([r, c]) => `${r},${c}`).join(';'))
        .join('|');
      if (seenSignatures.has(sig)) continue;
      seenSignatures.add(sig);

      const stepsAcc = [];
      const plan = this.#dfs(
        board,
        order,
        0,
        stepsAcc,
        0,
        0.0,
        0,
        useBeam,
        bestPlan
      );
      if (plan && (!bestPlan || plan.score > bestPlan.score)) {
        bestPlan = plan;
      }
    }

    return bestPlan;
  }

  #dfs(board, order, depth, stepsAcc, totalLines, multiBonusAcc, comboSteps, useBeam, bestSoFar) {
    if (depth === order.length) {
      const finalScore = scoreCompletePlan(board, totalLines, multiBonusAcc, comboSteps);
      return {
        steps: stepsAcc.slice(),
        score: finalScore,
        totalLinesCleared: totalLines,
        comboSteps,
        isAllClear: board === 0n,
        elapsedMs: 0,
      };
    }

    const shape = order[depth];
    const placements = generatePlacements(shape.cells);
    const isLast = depth === order.length - 1;
    let candidates = [];

    for (const { row, col, mask } of placements) {
      if (!canPlace(board, mask)) continue;
      const { board: nextBoard, clearedRows, clearedCols } = applyMove(board, mask);
      const lines = clearedRows.length + clearedCols.length;

      const candScore = isLast
        ? scoreCompletePlan(
            nextBoard,
            totalLines + lines,
            multiBonusAcc + multiLineBonus(lines),
            comboSteps + (lines > 0 ? 1 : 0)
          )
        : evaluateBoardCleanliness(nextBoard) + lines * 70.0 + multiLineBonus(lines);

      candidates.push({
        score: candScore,
        row,
        col,
        nextBoard,
        clearedRows,
        clearedCols,
      });
    }

    if (candidates.length === 0) return null;

    if (isLast) {
      let bestCand = candidates[0];
      for (let i = 1; i < candidates.length; i++) {
        if (candidates[i].score > bestCand.score) {
          bestCand = candidates[i];
        }
      }
      const lines = bestCand.clearedRows.length + bestCand.clearedCols.length;
      const step = {
        slotIndex: shape.slotIndex,
        shape,
        row: bestCand.row,
        col: bestCand.col,
        clearedRows: bestCand.clearedRows,
        clearedCols: bestCand.clearedCols,
        boardBefore: board,
        boardAfter: bestCand.nextBoard,
      };
      return {
        steps: [...stepsAcc, step],
        score: bestCand.score,
        totalLinesCleared: totalLines + lines,
        comboSteps: comboSteps + (lines > 0 ? 1 : 0),
        isAllClear: bestCand.nextBoard === 0n,
        elapsedMs: 0,
      };
    }

    candidates.sort((a, b) => b.score - a.score);

    if (useBeam) {
      const width = this.beamWidths[Math.min(depth, this.beamWidths.length - 1)];
      const clearing = [];
      const nonClearing = [];
      for (const cand of candidates) {
        if (cand.clearedRows.length > 0 || cand.clearedCols.length > 0) {
          clearing.push(cand);
        } else {
          nonClearing.push(cand);
        }
      }

      const keepClear = Math.max(Math.floor(width / 2), 8);
      const selected = clearing.slice(0, keepClear);
      const remaining = Math.max(0, width - selected.length);
      selected.push(...nonClearing.slice(0, remaining));
      if (selected.length < width) {
        selected.push(...clearing.slice(keepClear, keepClear + (width - selected.length)));
      }
      candidates = selected;
    }

    let localBest = bestSoFar;
    for (const cand of candidates) {
      const lines = cand.clearedRows.length + cand.clearedCols.length;
      const step = {
        slotIndex: shape.slotIndex,
        shape,
        row: cand.row,
        col: cand.col,
        clearedRows: cand.clearedRows,
        clearedCols: cand.clearedCols,
        boardBefore: board,
        boardAfter: cand.nextBoard,
      };
      stepsAcc.push(step);
      const res = this.#dfs(
        cand.nextBoard,
        order,
        depth + 1,
        stepsAcc,
        totalLines + lines,
        multiBonusAcc + multiLineBonus(lines),
        comboSteps + (lines > 0 ? 1 : 0),
        useBeam,
        localBest
      );
      stepsAcc.pop();

      if (res && (!localBest || res.score > localBest.score)) {
        localBest = res;
      }
    }

    return localBest;
  }
}
