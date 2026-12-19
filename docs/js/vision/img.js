//! 純 JS 基礎影像容器與濾波 / 形態學 / 連通分量運算（對應 Rust / OpenCV 行為）。

/** RGB 3 通道 8-bit 影像緩衝區（`Uint8Array`，每像素依序為 `[R, G, B]`）。 */
export class RgbImage {
  constructor(width, height, data) {
    this.width = width;
    this.height = height;
    this.data = data || new Uint8Array(width * height * 3);
  }

  static fromRgbaCrop(rgba, imgW, imgH, x0, y0, x1, y1) {
    const cx0 = Math.max(0, Math.min(imgW, Math.round(x0)));
    const cy0 = Math.max(0, Math.min(imgH, Math.round(y0)));
    const cx1 = Math.max(cx0, Math.min(imgW, Math.round(x1)));
    const cy1 = Math.max(cy0, Math.min(imgH, Math.round(y1)));
    const w = cx1 - cx0;
    const h = cy1 - cy0;
    const data = new Uint8Array(w * h * 3);
    for (let y = 0; y < h; y++) {
      const srcRow = ((cy0 + y) * imgW + cx0) * 4;
      const dstRow = y * w * 3;
      for (let x = 0; x < w; x++) {
        const si = srcRow + x * 4;
        const di = dstRow + x * 3;
        data[di] = rgba[si];
        data[di + 1] = rgba[si + 1];
        data[di + 2] = rgba[si + 2];
      }
    }
    return new RgbImage(w, h, data);
  }

  isEmpty() {
    return this.width === 0 || this.height === 0 || this.data.length === 0;
  }

  crop(x0, y0, x1, y1) {
    const cx0 = Math.min(this.width, Math.max(0, x0));
    const cx1 = Math.min(this.width, Math.max(cx0, x1));
    const cy0 = Math.min(this.height, Math.max(0, y0));
    const cy1 = Math.min(this.height, Math.max(cy0, y1));
    const w = cx1 - cx0;
    const h = cy1 - cy0;
    const data = new Uint8Array(w * h * 3);
    for (let y = 0; y < h; y++) {
      const srcStart = ((cy0 + y) * this.width + cx0) * 3;
      const srcEnd = ((cy0 + y) * this.width + cx1) * 3;
      data.set(this.data.subarray(srcStart, srcEnd), y * w * 3);
    }
    return new RgbImage(w, h, data);
  }
}

/** 單通道浮點灰階 / 距離影像。 */
export class GrayF32Image {
  constructor(width, height, data) {
    this.width = width;
    this.height = height;
    this.data = data || new Float32Array(width * height);
  }

  get(x, y) {
    return this.data[y * this.width + x];
  }

  set(x, y, v) {
    this.data[y * this.width + x] = v;
  }

  meanRect(x0, y0, x1, y1) {
    const cx0 = Math.min(this.width, Math.max(0, x0));
    const cx1 = Math.min(this.width, Math.max(0, x1));
    const cy0 = Math.min(this.height, Math.max(0, y0));
    const cy1 = Math.min(this.height, Math.max(0, y1));
    if (cx1 <= cx0 || cy1 <= cy0) return 0;
    let sum = 0;
    let count = 0;
    for (let y = cy0; y < cy1; y++) {
      const row = y * this.width;
      for (let x = cx0; x < cx1; x++) {
        sum += this.data[row + x];
        count++;
      }
    }
    return sum / Math.max(1, count);
  }
}

/** CIE LAB 3 通道浮點影像（數值對齊 OpenCV 8-bit 縮放慣例：`L,a,b ∈ [0,255]`）。 */
export class LabImage {
  constructor(width, height, data) {
    this.width = width;
    this.height = height;
    this.data = data || new Float32Array(width * height * 3);
  }

  get(x, y) {
    const idx = (y * this.width + x) * 3;
    return [this.data[idx], this.data[idx + 1], this.data[idx + 2]];
  }
}

/** 二值遮罩影像（`0` 表示背景，非 `0` 表示前景）。 */
export class MaskImage {
  constructor(width, height, data) {
    this.width = width;
    this.height = height;
    this.data = data || new Uint8Array(width * height);
  }

  isEmpty() {
    return this.width === 0 || this.height === 0 || this.data.length === 0;
  }

  countNonzero() {
    let count = 0;
    for (let i = 0; i < this.data.length; i++) {
      if (this.data[i] > 0) count++;
    }
    return count;
  }

  get(x, y) {
    return this.data[y * this.width + x];
  }

  set(x, y, v) {
    this.data[y * this.width + x] = v;
  }

  crop(x0, y0, x1, y1) {
    const cx0 = Math.min(this.width, Math.max(0, x0));
    const cx1 = Math.min(this.width, Math.max(cx0, x1));
    const cy0 = Math.min(this.height, Math.max(0, y0));
    const cy1 = Math.min(this.height, Math.max(cy0, y1));
    const w = cx1 - cx0;
    const h = cy1 - cy0;
    const data = new Uint8Array(w * h);
    for (let y = 0; y < h; y++) {
      const srcStart = (cy0 + y) * this.width + cx0;
      data.set(this.data.subarray(srcStart, srcStart + w), y * w);
    }
    return new MaskImage(w, h, data);
  }
}

// 預計算 sRGB -> linear 查找表以加速像素轉換
const SRGB_TO_LINEAR = new Float32Array(256);
for (let i = 0; i < 256; i++) {
  const c = i / 255.0;
  SRGB_TO_LINEAR[i] = c > 0.04045 ? Math.pow((c + 0.055) / 1.055, 2.4) : c / 12.92;
}

function labF(t) {
  return t > 0.008856 ? Math.cbrt(t) : 7.787 * t + 16.0 / 116.0;
}

function clamp255(v) {
  return v < 0 ? 0 : v > 255 ? 255 : v;
}

/** 單一 RGB 像素轉換為 OpenCV 縮放慣例的 CIE LAB。 */
export function rgbPixelToLab(r8, g8, b8) {
  const r = SRGB_TO_LINEAR[r8];
  const g = SRGB_TO_LINEAR[g8];
  const b = SRGB_TO_LINEAR[b8];

  const x = 0.412453 * r + 0.357580 * g + 0.180423 * b;
  const y = 0.212671 * r + 0.715160 * g + 0.072169 * b;
  const z = 0.019334 * r + 0.119193 * g + 0.950227 * b;

  const xn = x / 0.950456;
  const yn = y;
  const zn = z / 1.088754;

  const fx = labF(xn);
  const fy = labF(yn);
  const fz = labF(zn);

  const l = yn > 0.008856 ? 116.0 * fy - 16.0 : 903.3 * yn;
  const a = 500.0 * (fx - fy);
  const bb = 200.0 * (fy - fz);

  return [clamp255(l * 2.55), clamp255(a + 128.0), clamp255(bb + 128.0)];
}

/** 將整張 RGB 影像轉換為 CIE LAB 影像。 */
export function rgbToLab(img) {
  const n = img.width * img.height;
  const data = new Float32Array(n * 3);
  const src = img.data;
  for (let i = 0; i < n; i++) {
    const si = i * 3;
    const [l, a, b] = rgbPixelToLab(src[si], src[si + 1], src[si + 2]);
    data[si] = l;
    data[si + 1] = a;
    data[si + 2] = b;
  }
  return new LabImage(img.width, img.height, data);
}

/** 將 RGB 影像轉換為灰階浮點影像。 */
export function rgbToGrayF32(img) {
  const n = img.width * img.height;
  const data = new Float32Array(n);
  const src = img.data;
  for (let i = 0; i < n; i++) {
    const si = i * 3;
    data[i] = 0.299 * src[si] + 0.587 * src[si + 1] + 0.114 * src[si + 2];
  }
  return new GrayF32Image(img.width, img.height, data);
}

/** 3×3 分離式高斯平滑（核 `[1, 2, 1] / 4`）。 */
export function gaussianBlur3x3Rgb(img) {
  if (img.width === 0 || img.height === 0) {
    return new RgbImage(img.width, img.height, img.data.slice());
  }
  const w = img.width;
  const h = img.height;
  const src = img.data;
  const tmp = new Float32Array(w * h * 3);

  for (let y = 0; y < h; y++) {
    for (let x = 0; x < w; x++) {
      const xl = Math.max(0, x - 1);
      const xr = Math.min(w - 1, x + 1);
      const il = (y * w + xl) * 3;
      const ic = (y * w + x) * 3;
      const ir = (y * w + xr) * 3;
      for (let ch = 0; ch < 3; ch++) {
        tmp[ic + ch] = (src[il + ch] + 2.0 * src[ic + ch] + src[ir + ch]) * 0.25;
      }
    }
  }

  const out = new Uint8Array(w * h * 3);
  for (let y = 0; y < h; y++) {
    const yu = Math.max(0, y - 1);
    const yd = Math.min(h - 1, y + 1);
    for (let x = 0; x < w; x++) {
      const iu = (yu * w + x) * 3;
      const ic = (y * w + x) * 3;
      const id = (yd * w + x) * 3;
      for (let ch = 0; ch < 3; ch++) {
        const v = (tmp[iu + ch] + 2.0 * tmp[ic + ch] + tmp[id + ch]) * 0.25;
        out[ic + ch] = Math.min(255, Math.max(0, Math.round(v)));
      }
    }
  }

  return new RgbImage(w, h, out);
}

/** 計算 3×3 Sobel 水平與垂直絕對梯度 `{ gx, gy }`。 */
export function sobel3x3Abs(gray) {
  const w = gray.width;
  const h = gray.height;
  const gx = new GrayF32Image(w, h);
  const gy = new GrayF32Image(w, h);
  if (w === 0 || h === 0) return { gx, gy };

  for (let y = 0; y < h; y++) {
    const y0 = Math.max(0, y - 1);
    const y2 = Math.min(h - 1, y + 1);
    for (let x = 0; x < w; x++) {
      const x0 = Math.max(0, x - 1);
      const x2 = Math.min(w - 1, x + 1);

      const tl = gray.get(x0, y0);
      const tc = gray.get(x, y0);
      const tr = gray.get(x2, y0);
      const ml = gray.get(x0, y);
      const mr = gray.get(x2, y);
      const bl = gray.get(x0, y2);
      const bc = gray.get(x, y2);
      const br = gray.get(x2, y2);

      const dx = -tl + tr - 2.0 * ml + 2.0 * mr - bl + br;
      const dy = -tl - 2.0 * tc - tr + bl + 2.0 * bc + br;
      gx.set(x, y, Math.abs(dx));
      gy.set(x, y, Math.abs(dy));
    }
  }
  return { gx, gy };
}

/** 計算子區域 `[x0..x1, y0..y1]` 的 4-鄰域 Laplacian 絕對值平均與灰階標準差。 */
export function patchStdAndLaplacian(gray, x0, y0, x1, y1) {
  const cx0 = Math.min(gray.width, Math.max(0, x0));
  const cx1 = Math.min(gray.width, Math.max(0, x1));
  const cy0 = Math.min(gray.height, Math.max(0, y0));
  const cy1 = Math.min(gray.height, Math.max(0, y1));
  const pw = Math.max(0, cx1 - cx0);
  const ph = Math.max(0, cy1 - cy0);
  if (pw === 0 || ph === 0) return [0, 0];

  const n = pw * ph;
  let sum = 0;
  let sumSq = 0;
  let lapSum = 0;

  for (let py = 0; py < ph; py++) {
    const gy = cy0 + py;
    const gyU = cy0 + Math.max(0, py - 1);
    const gyD = cy0 + Math.min(ph - 1, py + 1);
    for (let px = 0; px < pw; px++) {
      const gx = cx0 + px;
      const gxL = cx0 + Math.max(0, px - 1);
      const gxR = cx0 + Math.min(pw - 1, px + 1);

      const c = gray.get(gx, gy);
      sum += c;
      sumSq += c * c;

      const lap =
        gray.get(gx, gyU) +
        gray.get(gx, gyD) +
        gray.get(gxL, gy) +
        gray.get(gxR, gy) -
        4.0 * c;
      lapSum += Math.abs(lap);
    }
  }

  const mean = sum / n;
  const variance = Math.max(0, sumSq / n - mean * mean);
  return [Math.sqrt(variance), lapSum / n];
}

/** 區域平均縮放（對應 OpenCV `INTER_AREA`，放大時採雙線性內插）。 */
export function resizeAreaF32(src, dstW, dstH) {
  const out = new GrayF32Image(dstW, dstH);
  if (src.width === 0 || src.height === 0 || dstW === 0 || dstH === 0) return out;

  const scaleX = src.width / dstW;
  const scaleY = src.height / dstH;

  if (scaleX >= 1.0 && scaleY >= 1.0) {
    for (let dy = 0; dy < dstH; dy++) {
      const sy0 = dy * scaleY;
      const sy1 = Math.min(src.height, (dy + 1) * scaleY);
      const iy0 = Math.floor(sy0);
      const iy1 = Math.min(src.height, Math.ceil(sy1));

      for (let dx = 0; dx < dstW; dx++) {
        const sx0 = dx * scaleX;
        const sx1 = Math.min(src.width, (dx + 1) * scaleX);
        const ix0 = Math.floor(sx0);
        const ix1 = Math.min(src.width, Math.ceil(sx1));

        let acc = 0;
        let wSum = 0;
        for (let sy = iy0; sy < iy1; sy++) {
          const wy = Math.max(0, Math.min(sy1, sy + 1) - Math.max(sy0, sy));
          if (wy <= 0) continue;
          for (let sx = ix0; sx < ix1; sx++) {
            const wx = Math.max(0, Math.min(sx1, sx + 1) - Math.max(sx0, sx));
            const w = wx * wy;
            acc += src.get(sx, sy) * w;
            wSum += w;
          }
        }
        out.set(dx, dy, wSum > 0 ? acc / wSum : 0);
      }
    }
  } else {
    for (let dy = 0; dy < dstH; dy++) {
      const sy = Math.min(src.height - 1, Math.max(0, (dy + 0.5) * scaleY - 0.5));
      const y0 = Math.floor(sy);
      const y1 = Math.min(src.height - 1, y0 + 1);
      const fy = sy - y0;

      for (let dx = 0; dx < dstW; dx++) {
        const sx = Math.min(src.width - 1, Math.max(0, (dx + 0.5) * scaleX - 0.5));
        const x0 = Math.floor(sx);
        const x1 = Math.min(src.width - 1, x0 + 1);
        const fx = sx - x0;

        const v00 = src.get(x0, y0);
        const v10 = src.get(x1, y0);
        const v01 = src.get(x0, y1);
        const v11 = src.get(x1, y1);
        const top = v00 * (1.0 - fx) + v10 * fx;
        const bot = v01 * (1.0 - fx) + v11 * fx;
        out.set(dx, dy, top * (1.0 - fy) + bot * fy);
      }
    }
  }

  return out;
}

export function morphDilateRect(mask, kSize) {
  const w = mask.width;
  const h = mask.height;
  const r = Math.floor(kSize / 2);
  const tmp = new MaskImage(w, h);
  const out = new MaskImage(w, h);

  for (let y = 0; y < h; y++) {
    for (let x = 0; x < w; x++) {
      const x0 = Math.max(0, x - r);
      const x1 = Math.min(w, x + r + 1);
      let hit = 0;
      for (let sx = x0; sx < x1; sx++) {
        if (mask.get(sx, y) > 0) {
          hit = 255;
          break;
        }
      }
      tmp.set(x, y, hit);
    }
  }

  for (let y = 0; y < h; y++) {
    const y0 = Math.max(0, y - r);
    const y1 = Math.min(h, y + r + 1);
    for (let x = 0; x < w; x++) {
      let hit = 0;
      for (let sy = y0; sy < y1; sy++) {
        if (tmp.get(x, sy) > 0) {
          hit = 255;
          break;
        }
      }
      out.set(x, y, hit);
    }
  }
  return out;
}

export function morphErodeRect(mask, kSize) {
  const w = mask.width;
  const h = mask.height;
  const r = Math.floor(kSize / 2);
  const tmp = new MaskImage(w, h);
  const out = new MaskImage(w, h);

  for (let y = 0; y < h; y++) {
    for (let x = 0; x < w; x++) {
      const x0 = Math.max(0, x - r);
      const x1 = Math.min(w, x + r + 1);
      let all = 255;
      for (let sx = x0; sx < x1; sx++) {
        if (mask.get(sx, y) === 0) {
          all = 0;
          break;
        }
      }
      tmp.set(x, y, all);
    }
  }

  for (let y = 0; y < h; y++) {
    const y0 = Math.max(0, y - r);
    const y1 = Math.min(h, y + r + 1);
    for (let x = 0; x < w; x++) {
      let all = 255;
      for (let sy = y0; sy < y1; sy++) {
        if (tmp.get(x, sy) === 0) {
          all = 0;
          break;
        }
      }
      out.set(x, y, all);
    }
  }
  return out;
}

export function morphClose(mask, kSize) {
  return morphErodeRect(morphDilateRect(mask, kSize), kSize);
}

export function morphOpen(mask, kSize) {
  return morphDilateRect(morphErodeRect(mask, kSize), kSize);
}

/** 填充二值遮罩內部的封閉孔洞。 */
export function fillHoles(mask) {
  const w = mask.width;
  const h = mask.height;
  if (w === 0 || h === 0) return new MaskImage(w, h, mask.data.slice());

  const exterior = new Uint8Array(w * h);
  const stack = [];

  for (let x = 0; x < w; x++) {
    if (mask.data[x] === 0) {
      exterior[x] = 1;
      stack.push(x, 0);
    }
    const botIdx = (h - 1) * w + x;
    if (h > 1 && mask.data[botIdx] === 0 && exterior[botIdx] === 0) {
      exterior[botIdx] = 1;
      stack.push(x, h - 1);
    }
  }
  for (let y = 1; y < h - 1; y++) {
    const leftIdx = y * w;
    if (mask.data[leftIdx] === 0 && exterior[leftIdx] === 0) {
      exterior[leftIdx] = 1;
      stack.push(0, y);
    }
    const rightIdx = y * w + (w - 1);
    if (w > 1 && mask.data[rightIdx] === 0 && exterior[rightIdx] === 0) {
      exterior[rightIdx] = 1;
      stack.push(w - 1, y);
    }
  }

  while (stack.length > 0) {
    const cy = stack.pop();
    const cx = stack.pop();
    if (cx > 0) {
      const nidx = cy * w + (cx - 1);
      if (mask.data[nidx] === 0 && exterior[nidx] === 0) {
        exterior[nidx] = 1;
        stack.push(cx - 1, cy);
      }
    }
    if (cx + 1 < w) {
      const nidx = cy * w + (cx + 1);
      if (mask.data[nidx] === 0 && exterior[nidx] === 0) {
        exterior[nidx] = 1;
        stack.push(cx + 1, cy);
      }
    }
    if (cy > 0) {
      const nidx = (cy - 1) * w + cx;
      if (mask.data[nidx] === 0 && exterior[nidx] === 0) {
        exterior[nidx] = 1;
        stack.push(cx, cy - 1);
      }
    }
    if (cy + 1 < h) {
      const nidx = (cy + 1) * w + cx;
      if (mask.data[nidx] === 0 && exterior[nidx] === 0) {
        exterior[nidx] = 1;
        stack.push(cx, cy + 1);
      }
    }
  }

  const out = new MaskImage(w, h, mask.data.slice());
  for (let i = 0; i < out.data.length; i++) {
    if (exterior[i] === 0) {
      out.data[i] = 255;
    }
  }
  return out;
}

/** 8-連通分量標記，回傳 `{ labels, areas }`；label `0` 代表背景。 */
export function connectedComponents8(mask) {
  const w = mask.width;
  const h = mask.height;
  const labels = new Int32Array(w * h);
  const areas = [0];
  const stack = [];
  let curLabel = 0;

  for (let y = 0; y < h; y++) {
    for (let x = 0; x < w; x++) {
      const idx = y * w + x;
      if (mask.data[idx] === 0 || labels[idx] !== 0) continue;

      curLabel++;
      let area = 0;
      labels[idx] = curLabel;
      stack.push(x, y);

      while (stack.length > 0) {
        const cy = stack.pop();
        const cx = stack.pop();
        area++;
        const nx0 = Math.max(0, cx - 1);
        const nx1 = Math.min(w - 1, cx + 1);
        const ny0 = Math.max(0, cy - 1);
        const ny1 = Math.min(h - 1, cy + 1);

        for (let ny = ny0; ny <= ny1; ny++) {
          const row = ny * w;
          for (let nx = nx0; nx <= nx1; nx++) {
            const nidx = row + nx;
            if (mask.data[nidx] > 0 && labels[nidx] === 0) {
              labels[nidx] = curLabel;
              stack.push(nx, ny);
            }
          }
        }
      }
      areas.push(area);
    }
  }

  return { labels, areas };
}

export function medianF32(values) {
  if (values.length === 0) return 0;
  values.sort((a, b) => a - b);
  const mid = Math.floor(values.length / 2);
  return values.length % 2 === 1 ? values[mid] : 0.5 * (values[mid - 1] + values[mid]);
}

export function percentileF32(values, q) {
  if (values.length === 0) return 0;
  values.sort((a, b) => a - b);
  if (values.length === 1) return values[0];
  const clampedQ = Math.min(100, Math.max(0, q));
  const pos = (clampedQ / 100.0) * (values.length - 1);
  const lo = Math.floor(pos);
  const hi = Math.ceil(pos);
  const frac = pos - lo;
  return values[lo] * (1.0 - frac) + values[hi] * frac;
}
