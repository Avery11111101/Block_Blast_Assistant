//! 8×8 棋盤抗模糊辨識器（核心內縮中位數取樣 + 紋理／立體倒角雙特徵 + 信心度評估）。

import { labDistanceScalar, medianLab } from './color_model.js';
import { patchStdAndLaplacian, rgbToGrayF32, rgbToLab } from './img.js';

function meanRect(gray, x0, y0, x1, y1) {
  const sx0 = Math.max(0, Math.min(gray.width, x0));
  const sx1 = Math.max(sx0, Math.min(gray.width, x1));
  const sy0 = Math.max(0, Math.min(gray.height, y0));
  const sy1 = Math.max(sy0, Math.min(gray.height, y1));
  if (sx1 <= sx0 || sy1 <= sy0) return 0;
  let sum = 0;
  let count = 0;
  for (let y = sy0; y < sy1; y++) {
    const row = y * gray.width;
    for (let x = sx0; x < sx1; x++) {
      sum += gray.data[row + x];
      count++;
    }
  }
  return sum / Math.max(1, count);
}

function cellBevelContrast(gray, x0, y0, x1, y1) {
  const cw = x1 - x0;
  const ch = y1 - y0;
  if (cw < 6 || ch < 6) return 0;
  const bandX = Math.max(1, Math.floor(cw * 0.16));
  const bandY = Math.max(1, Math.floor(ch * 0.16));
  const topMean = meanRect(gray, x0 + bandX, y0, x1 - bandX, y0 + bandY);
  const botMean = meanRect(gray, x0 + bandX, y1 - bandY, x1 - bandX, y1);
  const leftMean = meanRect(gray, x0, y0 + bandY, x0 + bandX, y1 - bandY);
  const rightMean = meanRect(gray, x1 - bandX, y0 + bandY, x1, y1 - bandY);
  return Math.max(Math.abs(topMean - botMean), Math.abs(leftMean - rightMean));
}

export class BoardDetector {
  constructor(coreMarginRatio = 0.275) {
    this.coreMarginRatio = coreMarginRatio;
  }

  detect(boardRgb, colors) {
    if (boardRgb.isEmpty()) {
      return {
        grid: Array.from({ length: 8 }, () => Array(8).fill(false)),
        confidences: Array.from({ length: 8 }, () => Array(8).fill(0)),
      };
    }

    const labImg = rgbToLab(boardRgb);
    const grayImg = rgbToGrayF32(boardRgb);
    const h = labImg.height;
    const w = labImg.width;
    const m = this.coreMarginRatio;
    const colorThr = colors.boardDeltaThreshold;
    const texThr = Math.max(7.5, colors.boardTextureThreshold ?? 9.5);

    const grid = Array.from({ length: 8 }, () => Array(8).fill(false));
    const confidences = Array.from({ length: 8 }, () => Array(8).fill(0));

    for (let r = 0; r < 8; r++) {
      const y0 = Math.min(h - 1, Math.floor(((r + m) * h) / 8.0));
      const y1 = Math.min(h, Math.max(y0 + 1, Math.floor(((r + 1.0 - m) * h) / 8.0)));
      const ty0 = Math.min(h - 1, Math.floor(((r + 0.06) * h) / 8.0));
      const ty1 = Math.min(h, Math.max(ty0 + 1, Math.floor(((r + 0.94) * h) / 8.0)));
      for (let c = 0; c < 8; c++) {
        const x0 = Math.min(w - 1, Math.floor(((c + m) * w) / 8.0));
        const x1 = Math.min(w, Math.max(x0 + 1, Math.floor(((c + 1.0 - m) * w) / 8.0)));
        const tx0 = Math.min(w - 1, Math.floor(((c + 0.06) * w) / 8.0));
        const tx1 = Math.min(w, Math.max(tx0 + 1, Math.floor(((c + 0.94) * w) / 8.0)));

        const patchBuf = [];
        for (let y = y0; y < y1; y++) {
          for (let x = x0; x < x1; x++) {
            patchBuf.push(labImg.get(x, y));
          }
        }

        const medLab = medianLab(patchBuf);
        const delta = labDistanceScalar(medLab, colors.emptyBoardLab);
        const [std, lap] = patchStdAndLaplacian(grayImg, tx0, ty0, tx1, ty1);
        const texture = std + 0.5 * lap;
        const bevel = cellBevelContrast(grayImg, tx0, ty0, tx1, ty1);

        const colorHit = delta >= colorThr;
        const sameHueHit = texture >= texThr && delta >= colorThr * 0.25;
        const bevelHit = texture >= texThr * 1.15 && bevel >= 10.0;
        const occupied = colorHit || sameHueHit || bevelHit;

        const colorMargin = Math.abs(delta - colorThr) / Math.max(8.0, colorThr * 0.55);
        const texMargin = (texture - texThr) / Math.max(4.0, texThr * 0.5);
        const bestMargin = occupied && !colorHit ? Math.max(0.25, texMargin) : colorMargin;
        const conf = Math.min(1.0, Math.max(0.0, 0.5 + 0.5 * Math.tanh(bestMargin)));

        grid[r][c] = occupied;
        confidences[r][c] = conf;
      }
    }

    return { grid, confidences };
  }
}
