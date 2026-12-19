//! 64-bit Bitboard 8×8 棋盤運算引擎（支援橫直同步消除）。

export const ALL_ONES = 0xFFFFFFFFFFFFFFFFn;

/** 16-bit popcount 查找表，快速計算 u64 位元數。 */
const POPCOUNT16 = new Uint8Array(65536);
for (let i = 1; i < 65536; i++) {
  POPCOUNT16[i] = POPCOUNT16[i >> 1] + (i & 1);
}

/** 計算 64-bit BigInt 中為 1 的位元數。 */
export function popcount64(x) {
  const lo = Number(x & 0xFFFFFFFFn);
  const hi = Number((x >> 32n) & 0xFFFFFFFFn);
  return (
    POPCOUNT16[lo & 0xFFFF] +
    POPCOUNT16[(lo >>> 16) & 0xFFFF] +
    POPCOUNT16[hi & 0xFFFF] +
    POPCOUNT16[(hi >>> 16) & 0xFFFF]
  );
}

/** 每列（橫排）8 格的位元遮罩。 */
export const ROW_MASKS = Array.from({ length: 8 }, (_, r) => 0xFFn << BigInt(r * 8));

/** 每行（直排）8 格的位元遮罩。 */
export const COL_MASKS = Array.from({ length: 8 }, (_, c) => 0x0101010101010101n << BigInt(c));

/** 預計算 36 個 3×3 區域遮罩，用於快速評估盤面是否保留大方塊活命空間。 */
export const SQUARE_3X3_MASKS = (() => {
  const masks = [];
  for (let r = 0; r < 6; r++) {
    for (let c = 0; c < 6; c++) {
      let m = 0n;
      for (let dr = 0; dr < 3; dr++) {
        for (let dc = 0; dc < 3; dc++) {
          m |= 1n << BigInt((r + dr) * 8 + (c + dc));
        }
      }
      masks.push(m);
    }
  }
  return masks;
})();

/** 將 8×8 boolean 二維陣列轉為 64-bit Bitboard。 */
export function gridToBitboard(grid) {
  let bits = 0n;
  for (let r = 0; r < 8; r++) {
    for (let c = 0; c < 8; c++) {
      if (grid[r][c]) {
        bits |= 1n << BigInt(r * 8 + c);
      }
    }
  }
  return bits;
}

/** 將 64-bit Bitboard 轉為 8×8 boolean 二維陣列。 */
export function bitboardToGrid(bits) {
  const grid = Array.from({ length: 8 }, () => Array(8).fill(false));
  for (let r = 0; r < 8; r++) {
    for (let c = 0; c < 8; c++) {
      grid[r][c] = ((bits >> BigInt(r * 8 + c)) & 1n) !== 0n;
    }
  }
  return grid;
}

/** 回傳指定正規化形狀在 8×8 棋盤上所有合法的 `{ row, col, mask }`。 */
export function generatePlacements(cells) {
  if (!cells || cells.length === 0) return [];
  let maxR = 0;
  let maxC = 0;
  for (const [r, c] of cells) {
    if (r > maxR) maxR = r;
    if (c > maxC) maxC = c;
  }
  if (maxR >= 8 || maxC >= 8) return [];

  const placements = [];
  for (let r = 0; r < 8 - maxR; r++) {
    for (let c = 0; c < 8 - maxC; c++) {
      let mask = 0n;
      for (const [dr, dc] of cells) {
        mask |= 1n << BigInt((r + dr) * 8 + (c + dc));
      }
      placements.push({ row: r, col: c, mask });
    }
  }
  return placements;
}

/** 檢查該位置是否可合法放入方塊（無重疊）。 */
export function canPlace(board, pieceMask) {
  return (board & pieceMask) === 0n;
}

/**
 * 放入方塊並執行「橫直同步消除」。
 * 回傳 `{ board, clearedRows, clearedCols }`。
 */
export function applyMove(board, pieceMask) {
  const merged = board | pieceMask;
  const clearedRows = [];
  const clearedCols = [];
  let clearMask = 0n;

  for (let r = 0; r < 8; r++) {
    const rMask = ROW_MASKS[r];
    if ((merged & rMask) === rMask) {
      clearedRows.push(r);
      clearMask |= rMask;
    }
  }

  for (let c = 0; c < 8; c++) {
    const cMask = COL_MASKS[c];
    if ((merged & cMask) === cMask) {
      clearedCols.push(c);
      clearMask |= cMask;
    }
  }

  const clearedBoard = merged & (~clearMask & ALL_ONES);
  return { board: clearedBoard, clearedRows, clearedCols };
}
