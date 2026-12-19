//! 8×8 棋盤抗模糊辨識器（核心內縮中位數取樣 + 信心度評估）。

import { labDistanceScalar, medianLab } from './color_model.js';
import { rgbToLab } from './img.js';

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
    const h = labImg.height;
    const w = labImg.width;
    const m = this.coreMarginRatio;
    const threshold = colors.boardDeltaThreshold;

    const grid = Array.from({ length: 8 }, () => Array(8).fill(false));
    const confidences = Array.from({ length: 8 }, () => Array(8).fill(0));

    for (let r = 0; r < 8; r++) {
      const y0 = Math.min(h - 1, Math.floor(((r + m) * h) / 8.0));
      const y1 = Math.min(h, Math.max(y0 + 1, Math.floor(((r + 1.0 - m) * h) / 8.0)));
      for (let c = 0; c < 8; c++) {
        const x0 = Math.min(w - 1, Math.floor(((c + m) * w) / 8.0));
        const x1 = Math.min(w, Math.max(x0 + 1, Math.floor(((c + 1.0 - m) * w) / 8.0)));

        const patchBuf = [];
        for (let y = y0; y < y1; y++) {
          for (let x = x0; x < x1; x++) {
            patchBuf.push(labImg.get(x, y));
          }
        }

        const medLab = medianLab(patchBuf);
        const delta = labDistanceScalar(medLab, colors.emptyBoardLab);
        const occupied = delta >= threshold;
        const margin = Math.abs(delta - threshold) / Math.max(8.0, threshold * 0.55);
        const conf = Math.min(1.0, Math.max(0.0, 0.5 + 0.5 * Math.tanh(margin)));

        grid[r][c] = occupied;
        confidences[r][c] = conf;
      }
    }

    return { grid, confidences };
  }
}
