//! CIE LAB 色彩空間距離計算與跨主題自適應校準。

import {
  GrayF32Image,
  medianF32,
  patchStdAndLaplacian,
  percentileF32,
  rgbToGrayF32,
  rgbToLab,
} from './img.js';

/** L 通道在低畫質壓縮下較易波動，適度加權色度 (a, b) 提升抗亮度漂移能力。 */
export const LAB_WEIGHTS = [0.85, 1.15, 1.15];

export function labDistanceScalar(labA, labB) {
  const dl = (labA[0] - labB[0]) * LAB_WEIGHTS[0];
  const da = (labA[1] - labB[1]) * LAB_WEIGHTS[1];
  const db = (labA[2] - labB[2]) * LAB_WEIGHTS[2];
  return Math.hypot(dl, da, db);
}

export function labDistanceMap(labImg, refLab) {
  const n = labImg.width * labImg.height;
  const data = new Float32Array(n);
  const src = labImg.data;
  const r0 = refLab[0];
  const r1 = refLab[1];
  const r2 = refLab[2];
  for (let i = 0; i < n; i++) {
    const si = i * 3;
    const dl = (src[si] - r0) * LAB_WEIGHTS[0];
    const da = (src[si + 1] - r1) * LAB_WEIGHTS[1];
    const db = (src[si + 2] - r2) * LAB_WEIGHTS[2];
    data[i] = Math.hypot(dl, da, db);
  }
  return new GrayF32Image(labImg.width, labImg.height, data);
}

export function medianLab(pixels) {
  if (pixels.length === 0) return [0, 128, 128];
  const ls = pixels.map((p) => p[0]);
  const as = pixels.map((p) => p[1]);
  const bs = pixels.map((p) => p[2]);
  return [medianF32(ls), medianF32(as), medianF32(bs)];
}

function extractBoardCellFeatures(boardRgb) {
  const labImg = rgbToLab(boardRgb);
  const grayImg = rgbToGrayF32(boardRgb);
  const bh = labImg.height;
  const bw = labImg.width;

  const labs = Array.from({ length: 64 }, () => [0, 0, 0]);
  const chromas = new Float32Array(64);
  const textures = new Float32Array(64);
  if (bh === 0 || bw === 0) return { labs, chromas, textures };

  let idx = 0;
  for (let r = 0; r < 8; r++) {
    const cy0 = Math.min(bh - 1, Math.floor(((r + 0.275) * bh) / 8.0));
    const cy1 = Math.min(bh, Math.max(cy0 + 1, Math.floor(((r + 0.725) * bh) / 8.0)));
    const ty0 = Math.min(bh - 1, Math.floor(((r + 0.06) * bh) / 8.0));
    const ty1 = Math.min(bh, Math.max(ty0 + 1, Math.floor(((r + 0.94) * bh) / 8.0)));

    for (let c = 0; c < 8; c++) {
      const cx0 = Math.min(bw - 1, Math.floor(((c + 0.275) * bw) / 8.0));
      const cx1 = Math.min(bw, Math.max(cx0 + 1, Math.floor(((c + 0.725) * bw) / 8.0)));
      const tx0 = Math.min(bw - 1, Math.floor(((c + 0.06) * bw) / 8.0));
      const tx1 = Math.min(bw, Math.max(tx0 + 1, Math.floor(((c + 0.94) * bw) / 8.0)));

      const patchBuf = [];
      for (let y = cy0; y < cy1; y++) {
        for (let x = cx0; x < cx1; x++) {
          patchBuf.push(labImg.get(x, y));
        }
      }
      const med = medianLab(patchBuf);
      labs[idx] = med;
      chromas[idx] = Math.hypot(med[1] - 128.0, med[2] - 128.0);

      const [std, lap] = patchStdAndLaplacian(grayImg, tx0, ty0, tx1, ty1);
      textures[idx] = std + 0.5 * lap;
      idx++;
    }
  }

  return { labs, chromas, textures };
}

function estimateTrayBackground(trayRgb) {
  if (trayRgb.isEmpty()) {
    return { trayBgLab: [38.0, 135.0, 100.0], trayThreshold: 24.0 };
  }
  const trayLab = rgbToLab(trayRgb);
  const th = trayLab.height;
  const tw = trayLab.width;

  const topH = Math.min(th, Math.max(2, Math.floor(th * 0.12)));
  const botY = Math.min(Math.max(0, th - 2), Math.floor(th * 0.88));
  const leftW = Math.min(tw, Math.max(2, Math.floor(tw * 0.05)));
  const rightX = Math.min(Math.max(0, tw - 2), Math.floor(tw * 0.95));

  const borderPixels = [];
  for (let y = 0; y < topH; y++) {
    for (let x = 0; x < tw; x++) borderPixels.push(trayLab.get(x, y));
  }
  for (let y = botY; y < th; y++) {
    for (let x = 0; x < tw; x++) borderPixels.push(trayLab.get(x, y));
  }
  for (let y = 0; y < th; y++) {
    for (let x = 0; x < leftW; x++) borderPixels.push(trayLab.get(x, y));
    for (let x = rightX; x < tw; x++) borderPixels.push(trayLab.get(x, y));
  }

  const trayBgLab = medianLab(borderPixels);
  const bgDists = borderPixels.map((p) => labDistanceScalar(p, trayBgLab));
  const trayNoise = bgDists.length === 0 ? 5.0 : percentileF32(bgDists, 92.0);
  const trayThreshold = Math.min(40.0, Math.max(13.0, trayNoise * 2.2 + 7.5));
  return { trayBgLab, trayThreshold };
}

function discoverEmptyBoardCluster(labs, chromas, textures, radius) {
  const distMat = Array.from({ length: 64 }, () => new Float32Array(64));
  for (let i = 0; i < 64; i++) {
    for (let j = i + 1; j < 64; j++) {
      const d = labDistanceScalar(labs[i], labs[j]);
      distMat[i][j] = d;
      distMat[j][i] = d;
    }
  }

  const candidates = [];
  const usedMasks = [];

  for (let i = 0; i < 64; i++) {
    const members = [];
    let mask = 0n;
    for (let j = 0; j < 64; j++) {
      // 同時要求色差與紋理相近，避免同色系（甚至 ΔE=0）的立體方塊混入平滑空格群
      const texDiff = Math.abs(textures[i] - textures[j]);
      if (distMat[i][j] <= radius && texDiff <= 6.5) {
        members.push(j);
        mask |= 1n << BigInt(j);
      }
    }
    if (members.length < 3) continue;

    const overlapsExisting = usedMasks.some((um) => {
      let inter = 0;
      let union = 0;
      const both = mask & um;
      const either = mask | um;
      for (let b = 0; b < 64; b++) {
        if ((both >> BigInt(b)) & 1n) inter++;
        if ((either >> BigInt(b)) & 1n) union++;
      }
      return inter / Math.max(1, union) > 0.7;
    });
    if (overlapsExisting) continue;
    usedMasks.push(mask);

    const memberLabs = members.map((idx) => labs[idx]);
    const medLab = medianLab(memberLabs);
    const mDists = memberLabs.map((p) => labDistanceScalar(p, medLab));
    const spread = percentileF32(mDists, 90.0);

    const mChromas = members.map((idx) => chromas[idx]);
    const mTextures = members.map((idx) => textures[idx]);
    const texMed = medianF32(mTextures.slice());

    candidates.push({
      count: members.length,
      medLab,
      spread,
      chroma: medianF32(mChromas),
      texture: texMed,
    });
  }

  if (candidates.length === 0) {
    const medTex = medianF32(Array.from(textures));
    return {
      emptyBoardLab: medianLab(labs),
      boardThreshold: 20.0,
      emptyBoardTexture: medTex,
      boardTextureThreshold: Math.min(18.0, Math.max(7.5, medTex * 2.2 + 4.5)),
    };
  }

  let minChroma = Infinity;
  let maxChroma = -Infinity;
  let minTex = Infinity;
  let maxTex = -Infinity;
  for (const c of candidates) {
    if (c.chroma < minChroma) minChroma = c.chroma;
    if (c.chroma > maxChroma) maxChroma = c.chroma;
    if (c.texture < minTex) minTex = c.texture;
    if (c.texture > maxTex) maxTex = c.texture;
  }
  const chromaSpan = Math.max(10.0, maxChroma - minChroma);
  const texSpan = Math.max(5.0, maxTex - minTex);

  let bestCand = candidates[0];
  let bestScore = Infinity;
  const denomLog = Math.log1p(24.0);

  for (const cand of candidates) {
    const normChroma = (cand.chroma - minChroma) / chromaSpan;
    const normTex = (cand.texture - minTex) / texSpan;
    const normSpread = Math.min(1.0, cand.spread / 12.0);
    const sizeBonus = Math.min(1.0, Math.log1p(cand.count) / denomLog);
    const score = 1.4 * normTex + 1.2 * normChroma + 0.5 * normSpread - 0.7 * sizeBonus;
    if (score < bestScore) {
      bestScore = score;
      bestCand = cand;
    }
  }

  const boardThreshold = Math.min(30.0, Math.max(16.0, bestCand.spread * 2.2 + 7.5));
  const boardTextureThreshold = Math.min(18.0, Math.max(7.5, bestCand.texture * 2.2 + 4.5));
  return {
    emptyBoardLab: bestCand.medLab,
    boardThreshold,
    emptyBoardTexture: bestCand.texture,
    boardTextureThreshold,
  };
}

/** 從當前棋盤與下方槽位影像無先驗自動估算空格色與背景色（跨主題適用）。 */
export function autoCalibrateColors(boardRgb, trayRgb, trayCellScale = 0.48) {
  const { trayBgLab, trayThreshold } = estimateTrayBackground(trayRgb);
  const { labs, chromas, textures } = extractBoardCellFeatures(boardRgb);
  const { emptyBoardLab, boardThreshold, emptyBoardTexture, boardTextureThreshold } =
    discoverEmptyBoardCluster(labs, chromas, textures, 14.5);
  return {
    emptyBoardLab,
    trayBgLab,
    boardDeltaThreshold: boardThreshold,
    trayDeltaThreshold: trayThreshold,
    trayCellScale,
    emptyBoardTexture,
    boardTextureThreshold,
  };
}
