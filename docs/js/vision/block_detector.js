//! 下方三槽位待放方塊的抗模糊辨識器（LAB 分割 + 形態學去噪 + 標準形狀庫 IoU 匹配）。

import { labDistanceMap } from './color_model.js';
import {
  GrayF32Image,
  MaskImage,
  connectedComponents8,
  fillHoles,
  gaussianBlur3x3Rgb,
  morphClose,
  morphOpen,
  percentileF32,
  rgbToGrayF32,
  rgbToLab,
  sobel3x3Abs,
} from './img.js';
import { createBlockShape, matchMaskToShape } from './shapes.js';

function estimateTrayEdgeThreshold(edgeMap) {
  const w = edgeMap.width;
  const h = edgeMap.height;
  if (w < 6 || h < 6) return 32.0;

  const topH = Math.min(h - 1, Math.max(2, Math.floor(h * 0.12)));
  const botY = Math.min(Math.max(0, h - 2), Math.max(1, Math.floor(h * 0.88)));
  const leftW = Math.min(w - 1, Math.max(2, Math.floor(w * 0.05)));
  const rightX = Math.min(Math.max(0, w - 2), Math.max(1, Math.floor(w * 0.95)));

  const borderEdges = [];
  for (let y = 1; y < topH; y++) {
    for (let x = 1; x < w - 1; x++) borderEdges.push(edgeMap.get(x, y));
  }
  for (let y = botY; y < h - 1; y++) {
    for (let x = 1; x < w - 1; x++) borderEdges.push(edgeMap.get(x, y));
  }
  for (let y = 1; y < h - 1; y++) {
    for (let x = 1; x < leftW; x++) borderEdges.push(edgeMap.get(x, y));
    for (let x = rightX; x < w - 1; x++) borderEdges.push(edgeMap.get(x, y));
  }

  const bgEdgeP95 = borderEdges.length === 0 ? 8.0 : percentileF32(borderEdges, 95.0);
  return Math.min(90.0, Math.max(28.0, bgEdgeP95 * 2.2 + 18.0));
}

function cropGrayCols(img, x0, x1) {
  const w = x1 - x0;
  const h = img.height;
  const data = new Float32Array(w * h);
  for (let y = 0; y < h; y++) {
    const start = y * img.width + x0;
    data.set(img.data.subarray(start, start + w), y * w);
  }
  return new GrayF32Image(w, h, data);
}

export class BlockDetector {
  constructor(minAreaRatio = 0.008) {
    this.minAreaRatio = minAreaRatio;
  }

  detectTray(trayRgb, colors, boardCellPx) {
    if (trayRgb.isEmpty()) return [null, null, null];

    const smoothed = gaussianBlur3x3Rgb(trayRgb);
    const labImg = rgbToLab(smoothed);
    const distMap = labDistanceMap(labImg, colors.trayBgLab);

    const grayImg = rgbToGrayF32(smoothed);
    const { gx, gy } = sobel3x3Abs(grayImg);
    const edgeData = new Float32Array(gx.data.length);
    for (let i = 0; i < edgeData.length; i++) {
      edgeData[i] = gx.data[i] + gy.data[i];
    }
    const edgeMap = new GrayF32Image(gx.width, gx.height, edgeData);
    const edgeThreshold = estimateTrayEdgeThreshold(edgeMap);

    const w = distMap.width;
    const h = distMap.height;
    const expectedCellPx =
      boardCellPx && boardCellPx > 4.0 ? boardCellPx * colors.trayCellScale : null;

    const crops = [null, null, null];
    for (let slotIdx = 0; slotIdx < 3; slotIdx++) {
      const x0 = Math.floor((slotIdx * w) / 3);
      const x1 = Math.floor(((slotIdx + 1) * w) / 3);
      if (x1 <= x0) continue;
      const slotDist = cropGrayCols(distMap, x0, x1);
      const slotEdge = cropGrayCols(edgeMap, x0, x1);
      const slotRgb = trayRgb.crop(x0, 0, x1, h);
      crops[slotIdx] = this.#extractSlotCrop(
        slotDist,
        slotEdge,
        slotRgb,
        colors.trayDeltaThreshold,
        edgeThreshold
      );
    }

    const activeIndices = [];
    for (let i = 0; i < 3; i++) {
      if (crops[i]) activeIndices.push(i);
    }
    if (activeIndices.length === 0) return [null, null, null];

    if (expectedCellPx !== null && activeIndices.length >= 2) {
      const scaleFactors = [0.78, 0.84, 0.9, 0.96, 1.0, 1.06, 1.12];
      let bestJointScore = -1.0;
      let bestResults = [null, null, null];

      for (const scaleFactor of scaleFactors) {
        const candCellPx = expectedCellPx * scaleFactor;
        const candResults = [null, null, null];
        let totalConf = 0;

        for (const idx of activeIndices) {
          const { cropMask, cropRgb } = crops[idx];
          const { shape, confidence } = matchMaskToShape(cropMask, candCellPx, cropRgb);
          if (shape.size > 0) {
            candResults[idx] = createBlockShape(shape.name, shape.cells, confidence, idx);
            totalConf += confidence;
          }
        }

        const jointScore =
          totalConf - 0.05 * activeIndices.length * Math.abs(scaleFactor - 1.0);
        if (jointScore > bestJointScore) {
          bestJointScore = jointScore;
          bestResults = candResults;
        }
      }
      return bestResults;
    }

    const results = [null, null, null];
    for (const idx of activeIndices) {
      const { cropMask, cropRgb } = crops[idx];
      const { shape, confidence } = matchMaskToShape(cropMask, expectedCellPx, cropRgb);
      if (shape.size > 0) {
        results[idx] = createBlockShape(shape.name, shape.cells, confidence, idx);
      }
    }
    return results;
  }

  #extractSlotCrop(slotDist, slotEdge, slotRgb, colorThreshold, edgeThreshold) {
    const sh = slotDist.height;
    const sw = slotDist.width;
    const slotArea = Math.max(1, sh * sw);

    const rawMask = new MaskImage(sw, sh);
    const softColorThr = colorThreshold * 0.65;
    const softEdgeThr = edgeThreshold * 0.55;
    for (let i = 0; i < rawMask.data.length; i++) {
      const d = slotDist.data[i];
      const e = slotEdge.data[i];
      if (d >= colorThreshold || e >= edgeThreshold || (d >= softColorThr && e >= softEdgeThr)) {
        rawMask.data[i] = 255;
      }
    }

    const kSize = Math.min(sh, sw) < 120 ? 3 : 5;
    const closed = morphClose(rawMask, kSize);
    const filled = fillHoles(closed);
    const cleaned = morphOpen(filled, kSize);

    const { labels, areas } = connectedComponents8(cleaned);
    const minCompArea = Math.max(20, Math.floor(slotArea * this.minAreaRatio));

    const validMask = new MaskImage(sw, sh);
    let hasValid = false;
    let yMin = sh;
    let yMax = 0;
    let xMin = sw;
    let xMax = 0;

    for (let y = 0; y < sh; y++) {
      const row = y * sw;
      for (let x = 0; x < sw; x++) {
        const lbl = labels[row + x];
        if (lbl > 0 && areas[lbl] >= minCompArea) {
          validMask.data[row + x] = 255;
          hasValid = true;
          if (y < yMin) yMin = y;
          if (y > yMax) yMax = y;
          if (x < xMin) xMin = x;
          if (x > xMax) xMax = x;
        }
      }
    }

    if (!hasValid) return null;

    return {
      cropMask: validMask.crop(xMin, yMin, xMax + 1, yMax + 1),
      cropRgb: slotRgb.crop(xMin, yMin, xMax + 1, yMax + 1),
    };
  }
}
