//! Block Blast 標準方塊形狀庫與抗模糊模板比對工具。

import {
  GrayF32Image,
  MaskImage,
  resizeAreaF32,
  rgbToGrayF32,
  sobel3x3Abs,
} from './img.js';

export function createBlockShape(name, cells, confidence = 1.0, slotIndex = -1) {
  let height = 0;
  let width = 0;
  for (const [r, c] of cells) {
    if (r + 1 > height) height = r + 1;
    if (c + 1 > width) width = c + 1;
  }
  return {
    name,
    cells,
    confidence,
    slotIndex,
    height,
    width,
    size: cells.length,
  };
}

/** 將方塊座標正規化至左上角 `(0, 0)` 並排序去重。 */
export function normalizeCells(cells) {
  if (!cells || cells.length === 0) return [];
  let minR = Infinity;
  let minC = Infinity;
  for (const [r, c] of cells) {
    if (r < minR) minR = r;
    if (c < minC) minC = c;
  }
  const shifted = cells.map(([r, c]) => [r - minR, c - minC]);
  shifted.sort((a, b) => (a[0] !== b[0] ? a[0] - b[0] : a[1] - b[1]));
  const dedup = [];
  for (const cell of shifted) {
    const prev = dedup[dedup.length - 1];
    if (!prev || prev[0] !== cell[0] || prev[1] !== cell[1]) {
      dedup.push(cell);
    }
  }
  return dedup;
}

function cellsKey(cells) {
  return cells.map(([r, c]) => `${r},${c}`).join(';');
}

function rotate90(cells) {
  return normalizeCells(cells.map(([r, c]) => [c, -r]));
}

function allRotations(cells) {
  const seen = [];
  const seenKeys = new Set();
  let cur = normalizeCells(cells);
  for (let i = 0; i < 4; i++) {
    const k = cellsKey(cur);
    if (!seenKeys.has(k)) {
      seenKeys.add(k);
      seen.push(cur);
    }
    cur = rotate90(cur);
  }
  return seen;
}

function parsePattern(pattern) {
  const cells = [];
  const lines = pattern
    .trim()
    .split('\n')
    .map((l) => l.trim())
    .filter(Boolean);
  for (let r = 0; r < lines.length; r++) {
    const line = lines[r];
    for (let c = 0; c < line.length; c++) {
      if (line[c] === '#') {
        cells.push([r, c]);
      }
    }
  }
  return normalizeCells(cells);
}

const BASE_PROTOTYPES = [
  ['1x1', '#'],
  ['1x2', '##'],
  ['1x3', '###'],
  ['1x4', '####'],
  ['1x5', '#####'],
  ['2x2', '##\n##'],
  ['3x3', '###\n###\n###'],
  ['2x3', '###\n###'],
  ['L3', '#.\n##'],
  ['L5', '#..\n#..\n###'],
  ['L4', '#.\n#.\n##'],
  ['J4', '.#\n.#\n##'],
  ['T4', '###\n.#.'],
  ['S4', '.##\n##.'],
  ['Z4', '##.\n.##'],
  ['D2', '#.\n.#'],
  ['D3', '#..\n.#.\n..#'],
];

const QUICK_PICK_NAMES = new Set([
  '1x1',
  '1x2_0',
  '1x2_1',
  '1x3_0',
  '1x3_1',
  '1x4_0',
  '1x4_1',
  '1x5_0',
  '1x5_1',
  '2x2',
  '3x3',
  '2x3_0',
  '2x3_1',
  'L3_0',
  'L5_0',
  'T4_0',
  'S4_0',
  'Z4_0',
]);

let cachedShapes = null;
let cachedQuickPick = null;
let cachedTemplates = null;

export function standardShapes() {
  if (cachedShapes) return cachedShapes;
  const shapes = [];
  const seenKeys = new Set();
  for (const [baseName, pat] of BASE_PROTOTYPES) {
    const rots = allRotations(parsePattern(pat));
    const rotLen = rots.length;
    for (let idx = 0; idx < rots.length; idx++) {
      const cells = rots[idx];
      const key = cellsKey(cells);
      if (seenKeys.has(key)) continue;
      seenKeys.add(key);
      const name = rotLen === 1 ? baseName : `${baseName}_${idx}`;
      shapes.push(createBlockShape(name, cells));
    }
  }
  cachedShapes = shapes;
  return cachedShapes;
}

export function quickPickShapes() {
  if (cachedQuickPick) return cachedQuickPick;
  cachedQuickPick = standardShapes().filter((s) => QUICK_PICK_NAMES.has(s.name));
  return cachedQuickPick;
}

export function shapeToTemplate(shape, cellPx) {
  const h = shape.height * cellPx;
  const w = shape.width * cellPx;
  const tmpl = new MaskImage(w, h);
  for (const [r, c] of shape.cells) {
    const y0 = r * cellPx;
    const x0 = c * cellPx;
    for (let y = y0; y < y0 + cellPx; y++) {
      for (let x = x0; x < x0 + cellPx; x++) {
        tmpl.set(x, y, 1);
      }
    }
  }
  return tmpl;
}

function getCachedTemplates() {
  if (cachedTemplates) return cachedTemplates;
  cachedTemplates = standardShapes().map((s) => shapeToTemplate(s, 16));
  return cachedTemplates;
}

export function findShapeByCells(cells) {
  const norm = normalizeCells(cells);
  const key = cellsKey(norm);
  for (const s of standardShapes()) {
    if (cellsKey(s.cells) === key) {
      return createBlockShape(s.name, s.cells.map((p) => p.slice()));
    }
  }
  return createBlockShape('custom', norm);
}

function hasCell(cells, targetR, targetC) {
  return cells.some(([r, c]) => r === targetR && c === targetC);
}

function computeShapeSeamRatio(shape, gy, gx) {
  const mh = gy.height;
  const mw = gy.width;
  if (mh < 6 || mw < 6 || shape.height === 0 || shape.width === 0) return null;

  const cellH = mh / shape.height;
  const cellW = mw / shape.width;

  const hSeams = [];
  const vSeams = [];
  const midGyVals = [];
  const midGxVals = [];

  for (const [r, c] of shape.cells) {
    const yMid0 = Math.max(0, Math.round((r + 0.35) * cellH));
    const yMid1 = Math.min(mh, Math.max(yMid0 + 1, Math.round((r + 0.65) * cellH)));
    const xMid0 = Math.max(0, Math.round((c + 0.35) * cellW));
    const xMid1 = Math.min(mw, Math.max(xMid0 + 1, Math.round((c + 0.65) * cellW)));

    midGyVals.push(gy.meanRect(xMid0, yMid0, xMid1, yMid1));
    midGxVals.push(gx.meanRect(xMid0, yMid0, xMid1, yMid1));

    if (hasCell(shape.cells, r + 1, c)) {
      const sy = Math.round((r + 1.0) * cellH);
      const sx0 = Math.max(0, Math.round((c + 0.2) * cellW));
      const sx1 = Math.min(mw, Math.max(sx0 + 1, Math.round((c + 0.8) * cellW)));
      const sy0 = Math.max(0, sy - 1);
      const sy1 = Math.min(mh, sy + 2);
      hSeams.push(gy.meanRect(sx0, sy0, sx1, sy1));
    }

    if (hasCell(shape.cells, r, c + 1)) {
      const sx = Math.round((c + 1.0) * cellW);
      const sy0 = Math.max(0, Math.round((r + 0.2) * cellH));
      const sy1 = Math.min(mh, Math.max(sy0 + 1, Math.round((r + 0.8) * cellH)));
      const sx0 = Math.max(0, sx - 1);
      const sx1 = Math.min(mw, sx + 2);
      vSeams.push(gx.meanRect(sx0, sy0, sx1, sy1));
    }
  }

  if (hSeams.length === 0 && vSeams.length === 0) return null;

  const avg = (arr) => arr.reduce((a, b) => a + b, 0) / Math.max(1, arr.length);
  const ratios = [];
  if (hSeams.length > 0) {
    const midY = Math.max(4.0, avg(midGyVals));
    ratios.push(avg(hSeams) / midY);
  }
  if (vSeams.length > 0) {
    const midX = Math.max(4.0, avg(midGxVals));
    ratios.push(avg(vSeams) / midX);
  }
  return avg(ratios);
}

/** 將裁切後的前景二值遮罩與標準形狀庫進行抗模糊比對。 */
export function matchMaskToShape(binaryMask, expectedCellPx, cropRgb) {
  if (binaryMask.isEmpty() || binaryMask.countNonzero() === 0) {
    return { shape: createBlockShape('empty', [], 0, -1), confidence: 0 };
  }

  const mh = binaryMask.height;
  const mw = binaryMask.width;
  const maskAspect = mw / Math.max(1.0, mh);

  const f32Data = new Float32Array(mw * mh);
  for (let i = 0; i < binaryMask.data.length; i++) {
    f32Data[i] = binaryMask.data[i] > 0 ? 1.0 : 0.0;
  }
  const maskF32 = new GrayF32Image(mw, mh, f32Data);

  let gradients = null;
  if (cropRgb && cropRgb.width === mw && cropRgb.height === mh && mh >= 6 && mw >= 6) {
    gradients = sobel3x3Abs(rgbToGrayF32(cropRgb));
  }

  const shapes = standardShapes();
  const templates = getCachedTemplates();
  const candidates = [];
  let maxSeamRatio = 0;

  for (let i = 0; i < shapes.length; i++) {
    const shape = shapes[i];
    const tmpl = templates[i];
    const shapeAspect = shape.width / Math.max(1.0, shape.height);
    const aspectRatio = Math.min(maskAspect, shapeAspect) / Math.max(maskAspect, shapeAspect);
    if (aspectRatio < 0.55) continue;

    const resized = resizeAreaF32(maskF32, tmpl.width, tmpl.height);
    let inter = 0;
    let union = 0;
    for (let j = 0; j < resized.data.length; j++) {
      const rOn = resized.data[j] >= 0.45;
      const tOn = tmpl.data[j] > 0;
      if (rOn && tOn) inter++;
      if (rOn || tOn) union++;
    }
    const iou = inter / Math.max(1, union);

    let sizeScore = null;
    if (expectedCellPx !== null && expectedCellPx > 2.0) {
      const estW = mw / expectedCellPx;
      const estH = mh / expectedCellPx;
      const sw = Math.max(1.0, shape.width);
      const sh = Math.max(1.0, shape.height);
      const errW = Math.abs(estW - sw) / sw;
      const errH = Math.abs(estH - sh) / sh;
      sizeScore = Math.max(0.0, 1.0 - 0.65 * (errW + errH));
    }

    let seamRatio = null;
    if (gradients) {
      seamRatio = computeShapeSeamRatio(shape, gradients.gy, gradients.gx);
      if (seamRatio !== null && seamRatio > maxSeamRatio) {
        maxSeamRatio = seamRatio;
      }
    }

    candidates.push({ shape, iou, aspectRatio, sizeScore, seamRatio });
  }

  const useSeams = maxSeamRatio >= 1.85;
  let bestShape = shapes[0];
  let bestScore = -1.0;
  let bestIou = 0.0;

  for (const cand of candidates) {
    let score;
    if (useSeams) {
      const seamScore =
        cand.seamRatio === null
          ? 0.3
          : Math.min(1.0, Math.max(0.0, (cand.seamRatio - 1.0) / 3.5));
      if (cand.sizeScore !== null) {
        score =
          0.42 * cand.iou + 0.13 * cand.aspectRatio + 0.25 * cand.sizeScore + 0.2 * seamScore;
      } else {
        score = 0.58 * cand.iou + 0.17 * cand.aspectRatio + 0.25 * seamScore;
      }
    } else if (cand.sizeScore !== null) {
      score = 0.52 * cand.iou + 0.16 * cand.aspectRatio + 0.32 * cand.sizeScore;
    } else {
      score = 0.78 * cand.iou + 0.22 * cand.aspectRatio;
    }

    if (score > bestScore) {
      bestScore = score;
      bestShape = cand.shape;
      bestIou = cand.iou;
    }
  }

  const confidence = Math.min(1.0, Math.max(0.0, Math.min(bestScore, bestIou * 1.08)));
  return {
    shape: createBlockShape(
      bestShape.name,
      bestShape.cells.map((p) => p.slice()),
      confidence,
      -1
    ),
    confidence,
  };
}
