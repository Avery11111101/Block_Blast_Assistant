//! 極限高分 / Combo 優先啟發式評分引擎。

import { ALL_ONES, COL_MASKS, SQUARE_3X3_MASKS, popcount64 } from './bitboard.js';

/** 每列 8-bit 整數的相鄰狀態轉換次數預計算表。 */
const LINE_TRANSITIONS = new Uint8Array(256);
const BYTE_POPCOUNT = new Uint8Array(256);
for (let b = 0; b < 256; b++) {
  let t = 0;
  let ones = 0;
  for (let i = 0; i < 8; i++) {
    if ((b >> i) & 1) ones++;
    if (i < 7 && ((b >> i) & 1) !== ((b >> (i + 1)) & 1)) {
      t++;
    }
  }
  LINE_TRANSITIONS[b] = t;
  BYTE_POPCOUNT[b] = ones;
}

const NOT_LEFT_COL = 0xFEFEFEFEFEFEFEFEn;
const NOT_RIGHT_COL = 0x7F7F7F7F7F7F7F7Fn;

/** 計算四鄰皆滿（或為棋盤邊界）的 1×1 孤立死洞數量。 */
function countIsolatedHoles(board) {
  const empty = (~board) & ALL_ONES;
  if (empty === 0n) return 0;

  const hasEmptyNeighbor =
    (empty >> 8n) |
    ((empty << 8n) & ALL_ONES) |
    ((empty & NOT_LEFT_COL) >> 1n) |
    (((empty & NOT_RIGHT_COL) << 1n) & ALL_ONES);

  return popcount64(empty & (~hasEmptyNeighbor & ALL_ONES));
}

/** 評估單一盤面的整潔度、生存空間與下輪連消潛力。 */
export function evaluateBoardCleanliness(board) {
  const emptyCells = 64 - popcount64(board);
  let score = emptyCells * 2.8;

  // 計算 3×3 可放空間數（保護下一輪大塊不暴斃）
  let open3x3 = 0;
  for (let i = 0; i < SQUARE_3X3_MASKS.length; i++) {
    if ((board & SQUARE_3X3_MASKS[i]) === 0n) {
      open3x3++;
    }
  }
  score += open3x3 * 4.5;
  if (open3x3 === 0) {
    score -= 45.0;
  }

  // 橫排轉換次數與接近滿排潛力
  let transitions = 0;
  let potential = 0.0;
  for (let r = 0; r < 8; r++) {
    const byteVal = Number((board >> BigInt(r * 8)) & 0xFFn);
    transitions += LINE_TRANSITIONS[byteVal];
    const ones = BYTE_POPCOUNT[byteVal];
    if (ones === 7) {
      potential += 3.5;
    } else if (ones === 6) {
      potential += 1.5;
    }
  }

  // 直排轉換次數與接近滿排潛力
  for (let c = 0; c < 8; c++) {
    const cMask = COL_MASKS[c];
    const colBits = board & cMask;
    const filled = popcount64(colBits);
    if (filled === 7) {
      potential += 3.5;
    } else if (filled === 6) {
      potential += 1.5;
    }
    const shifted = (colBits >> 8n) & cMask;
    transitions += popcount64((colBits ^ shifted) & (cMask >> 8n));
  }

  score -= transitions * 1.8;
  score += potential;

  // 孤立 1×1 死洞重罰
  score -= countIsolatedHoles(board) * 18.0;
  return score;
}

/** 單步同時消除多行/多列的額外高分獎勵。 */
export function multiLineBonus(linesInStep) {
  if (linesInStep <= 1) return 0.0;
  if (linesInStep === 2) return 45.0;
  if (linesInStep === 3) return 115.0;
  return 115.0 + (linesInStep - 3) * 95.0;
}

/**
 * 極限高分 / Combo 優先的完整回合評分：
 * 1. 維持連消（本輪至少消 1 排）為最高優先。
 * 2. 單步多排同消、多步連消與全清給予巨額獎勵。
 * 3. 盤面整潔度與 3×3 活命空間作為次高權重，避免為了貪消而下輪卡死。
 */
export function scoreCompletePlan(finalBoard, totalLinesCleared, stepMultiBonus, comboSteps) {
  let score = evaluateBoardCleanliness(finalBoard);

  if (totalLinesCleared > 0) {
    score += 220.0;
    score += totalLinesCleared * 55.0;
    score += stepMultiBonus;
  }

  if (comboSteps >= 2) {
    score += (comboSteps - 1) * 35.0;
  }

  if (finalBoard === 0n) {
    score += 500.0;
  }

  return score;
}
