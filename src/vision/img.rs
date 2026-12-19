//! 純 Rust 基礎影像容器與濾波 / 形態學 / 連通分量運算（對應 OpenCV 行為）。

/// BGR 3 通道 8-bit 影像緩衝區。
#[derive(Debug, Clone)]
pub struct BgrImage {
    pub width: usize,
    pub height: usize,
    /// 長度為 `width * height * 3`，每像素依序為 `[B, G, R]`。
    pub data: Vec<u8>,
}

impl BgrImage {
    pub fn new(width: usize, height: usize, fill: [u8; 3]) -> Self {
        let mut data = Vec::with_capacity(width * height * 3);
        for _ in 0..(width * height) {
            data.extend_from_slice(&fill);
        }
        Self {
            width,
            height,
            data,
        }
    }

    pub fn from_raw(width: usize, height: usize, data: Vec<u8>) -> Self {
        debug_assert_eq!(data.len(), width * height * 3);
        Self {
            width,
            height,
            data,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.width == 0 || self.height == 0 || self.data.is_empty()
    }

    #[inline]
    pub fn pixel(&self, x: usize, y: usize) -> [u8; 3] {
        let idx = (y * self.width + x) * 3;
        [self.data[idx], self.data[idx + 1], self.data[idx + 2]]
    }

    #[inline]
    pub fn set_pixel(&mut self, x: usize, y: usize, bgr: [u8; 3]) {
        let idx = (y * self.width + x) * 3;
        self.data[idx] = bgr[0];
        self.data[idx + 1] = bgr[1];
        self.data[idx + 2] = bgr[2];
    }

    /// 裁切子影像 `[x0..x1, y0..y1]`。
    pub fn crop(&self, x0: usize, y0: usize, x1: usize, y1: usize) -> Self {
        let x0 = x0.min(self.width);
        let x1 = x1.min(self.width).max(x0);
        let y0 = y0.min(self.height);
        let y1 = y1.min(self.height).max(y0);
        let w = x1 - x0;
        let h = y1 - y0;
        let mut data = Vec::with_capacity(w * h * 3);
        for y in y0..y1 {
            let row_start = (y * self.width + x0) * 3;
            let row_end = (y * self.width + x1) * 3;
            data.extend_from_slice(&self.data[row_start..row_end]);
        }
        Self {
            width: w,
            height: h,
            data,
        }
    }
}

/// 單通道浮點灰階 / 距離影像。
#[derive(Debug, Clone)]
pub struct GrayF32Image {
    pub width: usize,
    pub height: usize,
    pub data: Vec<f32>,
}

impl GrayF32Image {
    pub fn zeros(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            data: vec![0.0; width * height],
        }
    }

    #[inline]
    pub fn get(&self, x: usize, y: usize) -> f32 {
        self.data[y * self.width + x]
    }

    #[inline]
    pub fn set(&mut self, x: usize, y: usize, v: f32) {
        self.data[y * self.width + x] = v;
    }

    /// 計算子區域 `[x0..x1, y0..y1]` 平均值。
    pub fn mean_rect(&self, x0: usize, y0: usize, x1: usize, y1: usize) -> f32 {
        let x0 = x0.min(self.width);
        let x1 = x1.min(self.width);
        let y0 = y0.min(self.height);
        let y1 = y1.min(self.height);
        if x1 <= x0 || y1 <= y0 {
            return 0.0;
        }
        let mut sum = 0.0f64;
        let mut count = 0usize;
        for y in y0..y1 {
            let row = y * self.width;
            for x in x0..x1 {
                sum += self.data[row + x] as f64;
                count += 1;
            }
        }
        (sum / count.max(1) as f64) as f32
    }
}

/// CIE LAB 3 通道浮點影像（數值對齊 OpenCV 8-bit 縮放慣例：`L∈[0,255], a,b∈[0,255]`）。
#[derive(Debug, Clone)]
pub struct LabImage {
    pub width: usize,
    pub height: usize,
    pub data: Vec<[f32; 3]>,
}

impl LabImage {
    #[inline]
    pub fn get(&self, x: usize, y: usize) -> [f32; 3] {
        self.data[y * self.width + x]
    }
}

/// 二值遮罩影像（`0` 表示背景，非 `0` 表示前景）。
#[derive(Debug, Clone)]
pub struct MaskImage {
    pub width: usize,
    pub height: usize,
    pub data: Vec<u8>,
}

impl MaskImage {
    pub fn zeros(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            data: vec![0; width * height],
        }
    }

    pub fn is_empty(&self) -> bool {
        self.width == 0 || self.height == 0 || self.data.is_empty()
    }

    pub fn count_nonzero(&self) -> usize {
        self.data.iter().filter(|&&v| v > 0).count()
    }

    #[inline]
    pub fn get(&self, x: usize, y: usize) -> u8 {
        self.data[y * self.width + x]
    }

    #[inline]
    pub fn set(&mut self, x: usize, y: usize, v: u8) {
        self.data[y * self.width + x] = v;
    }

    pub fn crop(&self, x0: usize, y0: usize, x1: usize, y1: usize) -> Self {
        let x0 = x0.min(self.width);
        let x1 = x1.min(self.width).max(x0);
        let y0 = y0.min(self.height);
        let y1 = y1.min(self.height).max(y0);
        let w = x1 - x0;
        let h = y1 - y0;
        let mut data = Vec::with_capacity(w * h);
        for y in y0..y1 {
            let row_start = y * self.width + x0;
            let row_end = y * self.width + x1;
            data.extend_from_slice(&self.data[row_start..row_end]);
        }
        Self {
            width: w,
            height: h,
            data,
        }
    }
}

/// 單一 BGR 像素轉換為 OpenCV 縮放慣例的 CIE LAB。
#[inline]
pub fn bgr_pixel_to_lab(bgr: [u8; 3]) -> [f32; 3] {
    #[inline]
    fn srgb_to_linear(v: u8) -> f32 {
        let c = v as f32 / 255.0;
        if c > 0.04045 {
            ((c + 0.055) / 1.055).powf(2.4)
        } else {
            c / 12.92
        }
    }

    #[inline]
    fn lab_f(t: f32) -> f32 {
        if t > 0.008856 {
            t.cbrt()
        } else {
            7.787 * t + 16.0 / 116.0
        }
    }

    let b = srgb_to_linear(bgr[0]);
    let g = srgb_to_linear(bgr[1]);
    let r = srgb_to_linear(bgr[2]);

    // sRGB -> XYZ (D65，與 OpenCV 一致)
    let x = 0.412453 * r + 0.357580 * g + 0.180423 * b;
    let y = 0.212671 * r + 0.715160 * g + 0.072169 * b;
    let z = 0.019334 * r + 0.119193 * g + 0.950227 * b;

    let xn = x / 0.950456;
    let yn = y;
    let zn = z / 1.088754;

    let fx = lab_f(xn);
    let fy = lab_f(yn);
    let fz = lab_f(zn);

    let l = if yn > 0.008856 {
        116.0 * fy - 16.0
    } else {
        903.3 * yn
    };
    let a = 500.0 * (fx - fy);
    let bb = 200.0 * (fy - fz);

    [
        (l * 2.55).clamp(0.0, 255.0),
        (a + 128.0).clamp(0.0, 255.0),
        (bb + 128.0).clamp(0.0, 255.0),
    ]
}

/// 將整張 BGR 影像轉換為 CIE LAB 影像。
pub fn bgr_to_lab(img: &BgrImage) -> LabImage {
    let mut data = Vec::with_capacity(img.width * img.height);
    for chunk in img.data.chunks_exact(3) {
        data.push(bgr_pixel_to_lab([chunk[0], chunk[1], chunk[2]]));
    }
    LabImage {
        width: img.width,
        height: img.height,
        data,
    }
}

/// 將 BGR 影像轉換為灰階浮點影像（與 OpenCV `COLOR_BGR2GRAY` 相同權重）。
pub fn bgr_to_gray_f32(img: &BgrImage) -> GrayF32Image {
    let mut data = Vec::with_capacity(img.width * img.height);
    for chunk in img.data.chunks_exact(3) {
        let gray = 0.114 * chunk[0] as f32 + 0.587 * chunk[1] as f32 + 0.299 * chunk[2] as f32;
        data.push(gray);
    }
    GrayF32Image {
        width: img.width,
        height: img.height,
        data,
    }
}

/// 3×3 分離式高斯平滑（核 `[1, 2, 1] / 4`）。
pub fn gaussian_blur_3x3_bgr(img: &BgrImage) -> BgrImage {
    if img.width == 0 || img.height == 0 {
        return img.clone();
    }
    let w = img.width;
    let h = img.height;
    let mut tmp = vec![0.0f32; w * h * 3];

    for y in 0..h {
        for x in 0..w {
            let xl = x.saturating_sub(1);
            let xr = (x + 1).min(w - 1);
            let pl = img.pixel(xl, y);
            let pc = img.pixel(x, y);
            let pr = img.pixel(xr, y);
            let dst = (y * w + x) * 3;
            for ch in 0..3 {
                tmp[dst + ch] = (pl[ch] as f32 + 2.0 * pc[ch] as f32 + pr[ch] as f32) * 0.25;
            }
        }
    }

    let mut out = vec![0u8; w * h * 3];
    for y in 0..h {
        let yu = y.saturating_sub(1);
        let yd = (y + 1).min(h - 1);
        for x in 0..w {
            let iu = (yu * w + x) * 3;
            let ic = (y * w + x) * 3;
            let id = (yd * w + x) * 3;
            for ch in 0..3 {
                let v = (tmp[iu + ch] + 2.0 * tmp[ic + ch] + tmp[id + ch]) * 0.25;
                out[ic + ch] = v.round().clamp(0.0, 255.0) as u8;
            }
        }
    }

    BgrImage {
        width: w,
        height: h,
        data: out,
    }
}

/// 3×3 分離式高斯平滑（灰階）。
pub fn gaussian_blur_3x3_gray(img: &GrayF32Image) -> GrayF32Image {
    if img.width == 0 || img.height == 0 {
        return img.clone();
    }
    let w = img.width;
    let h = img.height;
    let mut tmp = vec![0.0f32; w * h];

    for y in 0..h {
        let row = y * w;
        for x in 0..w {
            let xl = x.saturating_sub(1);
            let xr = (x + 1).min(w - 1);
            tmp[row + x] = (img.data[row + xl] + 2.0 * img.data[row + x] + img.data[row + xr]) * 0.25;
        }
    }

    let mut out = vec![0.0f32; w * h];
    for y in 0..h {
        let yu = y.saturating_sub(1) * w;
        let yc = y * w;
        let yd = (y + 1).min(h - 1) * w;
        for x in 0..w {
            out[yc + x] = (tmp[yu + x] + 2.0 * tmp[yc + x] + tmp[yd + x]) * 0.25;
        }
    }

    GrayF32Image {
        width: w,
        height: h,
        data: out,
    }
}

/// 計算 3×3 Sobel 水平與垂直絕對梯度 `(gx, gy)`。
pub fn sobel_3x3_abs(gray: &GrayF32Image) -> (GrayF32Image, GrayF32Image) {
    let w = gray.width;
    let h = gray.height;
    let mut gx = GrayF32Image::zeros(w, h);
    let mut gy = GrayF32Image::zeros(w, h);
    if w == 0 || h == 0 {
        return (gx, gy);
    }

    for y in 0..h {
        let y0 = y.saturating_sub(1);
        let y2 = (y + 1).min(h - 1);
        for x in 0..w {
            let x0 = x.saturating_sub(1);
            let x2 = (x + 1).min(w - 1);

            let tl = gray.get(x0, y0);
            let tc = gray.get(x, y0);
            let tr = gray.get(x2, y0);
            let ml = gray.get(x0, y);
            let mr = gray.get(x2, y);
            let bl = gray.get(x0, y2);
            let bc = gray.get(x, y2);
            let br = gray.get(x2, y2);

            let dx = -tl + tr - 2.0 * ml + 2.0 * mr - bl + br;
            let dy = -tl - 2.0 * tc - tr + bl + 2.0 * bc + br;
            gx.set(x, y, dx.abs());
            gy.set(x, y, dy.abs());
        }
    }
    (gx, gy)
}

/// 計算子區域 `[x0..x1, y0..y1]` 的 4-鄰域 Laplacian 絕對值平均與灰階標準差 `(std, lap_mean)`。
pub fn patch_std_and_laplacian(
    gray: &GrayF32Image,
    x0: usize,
    y0: usize,
    x1: usize,
    y1: usize,
) -> (f32, f32) {
    let x0 = x0.min(gray.width);
    let x1 = x1.min(gray.width);
    let y0 = y0.min(gray.height);
    let y1 = y1.min(gray.height);
    let pw = x1.saturating_sub(x0);
    let ph = y1.saturating_sub(y0);
    if pw == 0 || ph == 0 {
        return (0.0, 0.0);
    }

    let n = (pw * ph) as f64;
    let mut sum = 0.0f64;
    let mut sum_sq = 0.0f64;
    let mut lap_sum = 0.0f64;

    for py in 0..ph {
        let gy = y0 + py;
        let gy_u = y0 + py.saturating_sub(1);
        let gy_d = y0 + (py + 1).min(ph - 1);
        for px in 0..pw {
            let gx = x0 + px;
            let gx_l = x0 + px.saturating_sub(1);
            let gx_r = x0 + (px + 1).min(pw - 1);

            let c = gray.get(gx, gy);
            sum += c as f64;
            sum_sq += (c as f64) * (c as f64);

            let lap = gray.get(gx, gy_u)
                + gray.get(gx, gy_d)
                + gray.get(gx_l, gy)
                + gray.get(gx_r, gy)
                - 4.0 * c;
            lap_sum += lap.abs() as f64;
        }
    }

    let mean = sum / n;
    let var = (sum_sq / n - mean * mean).max(0.0);
    (var.sqrt() as f32, (lap_sum / n) as f32)
}

/// 區域平均縮放（對應 OpenCV `INTER_AREA`，放大時自動採雙線性內插）。
pub fn resize_area_f32(src: &GrayF32Image, dst_w: usize, dst_h: usize) -> GrayF32Image {
    let mut out = GrayF32Image::zeros(dst_w, dst_h);
    if src.width == 0 || src.height == 0 || dst_w == 0 || dst_h == 0 {
        return out;
    }

    let scale_x = src.width as f32 / dst_w as f32;
    let scale_y = src.height as f32 / dst_h as f32;

    if scale_x >= 1.0 && scale_y >= 1.0 {
        for dy in 0..dst_h {
            let sy0 = dy as f32 * scale_y;
            let sy1 = ((dy + 1) as f32 * scale_y).min(src.height as f32);
            let iy0 = sy0.floor() as usize;
            let iy1 = (sy1.ceil() as usize).min(src.height);

            for dx in 0..dst_w {
                let sx0 = dx as f32 * scale_x;
                let sx1 = ((dx + 1) as f32 * scale_x).min(src.width as f32);
                let ix0 = sx0.floor() as usize;
                let ix1 = (sx1.ceil() as usize).min(src.width);

                let mut acc = 0.0f32;
                let mut w_sum = 0.0f32;
                for sy in iy0..iy1 {
                    let wy = (sy1.min((sy + 1) as f32) - sy0.max(sy as f32)).max(0.0);
                    if wy <= 0.0 {
                        continue;
                    }
                    for sx in ix0..ix1 {
                        let wx = (sx1.min((sx + 1) as f32) - sx0.max(sx as f32)).max(0.0);
                        let w = wx * wy;
                        acc += src.get(sx, sy) * w;
                        w_sum += w;
                    }
                }
                out.set(dx, dy, if w_sum > 0.0 { acc / w_sum } else { 0.0 });
            }
        }
    } else {
        // 放大或混合縮放：雙線性內插
        for dy in 0..dst_h {
            let sy = ((dy as f32 + 0.5) * scale_y - 0.5).clamp(0.0, (src.height - 1) as f32);
            let y0 = sy.floor() as usize;
            let y1 = (y0 + 1).min(src.height - 1);
            let fy = sy - y0 as f32;

            for dx in 0..dst_w {
                let sx = ((dx as f32 + 0.5) * scale_x - 0.5).clamp(0.0, (src.width - 1) as f32);
                let x0 = sx.floor() as usize;
                let x1 = (x0 + 1).min(src.width - 1);
                let fx = sx - x0 as f32;

                let v00 = src.get(x0, y0);
                let v10 = src.get(x1, y0);
                let v01 = src.get(x0, y1);
                let v11 = src.get(x1, y1);
                let top = v00 * (1.0 - fx) + v10 * fx;
                let bot = v01 * (1.0 - fx) + v11 * fx;
                out.set(dx, dy, top * (1.0 - fy) + bot * fy);
            }
        }
    }

    out
}

/// BGR 3 通道影像縮放（縮小時採區域平均 `INTER_AREA`，放大時採雙線性內插）。
pub fn resize_bgr(src: &BgrImage, dst_w: usize, dst_h: usize) -> BgrImage {
    if src.width == dst_w && src.height == dst_h {
        return src.clone();
    }
    let mut out = BgrImage::new(dst_w, dst_h, [0, 0, 0]);
    if src.width == 0 || src.height == 0 || dst_w == 0 || dst_h == 0 {
        return out;
    }

    let scale_x = src.width as f32 / dst_w as f32;
    let scale_y = src.height as f32 / dst_h as f32;

    if scale_x >= 1.0 && scale_y >= 1.0 {
        for dy in 0..dst_h {
            let sy0 = dy as f32 * scale_y;
            let sy1 = ((dy + 1) as f32 * scale_y).min(src.height as f32);
            let iy0 = sy0.floor() as usize;
            let iy1 = (sy1.ceil() as usize).min(src.height);

            for dx in 0..dst_w {
                let sx0 = dx as f32 * scale_x;
                let sx1 = ((dx + 1) as f32 * scale_x).min(src.width as f32);
                let ix0 = sx0.floor() as usize;
                let ix1 = (sx1.ceil() as usize).min(src.width);

                let mut acc = [0.0f32; 3];
                let mut w_sum = 0.0f32;
                for sy in iy0..iy1 {
                    let wy = (sy1.min((sy + 1) as f32) - sy0.max(sy as f32)).max(0.0);
                    if wy <= 0.0 {
                        continue;
                    }
                    for sx in ix0..ix1 {
                        let wx = (sx1.min((sx + 1) as f32) - sx0.max(sx as f32)).max(0.0);
                        let w = wx * wy;
                        let p = src.pixel(sx, sy);
                        acc[0] += p[0] as f32 * w;
                        acc[1] += p[1] as f32 * w;
                        acc[2] += p[2] as f32 * w;
                        w_sum += w;
                    }
                }
                if w_sum > 0.0 {
                    out.set_pixel(
                        dx,
                        dy,
                        [
                            (acc[0] / w_sum).clamp(0.0, 255.0).round() as u8,
                            (acc[1] / w_sum).clamp(0.0, 255.0).round() as u8,
                            (acc[2] / w_sum).clamp(0.0, 255.0).round() as u8,
                        ],
                    );
                }
            }
        }
    } else {
        for dy in 0..dst_h {
            let sy = ((dy as f32 + 0.5) * scale_y - 0.5).clamp(0.0, (src.height - 1) as f32);
            let y0 = sy.floor() as usize;
            let y1 = (y0 + 1).min(src.height - 1);
            let fy = sy - y0 as f32;

            for dx in 0..dst_w {
                let sx = ((dx as f32 + 0.5) * scale_x - 0.5).clamp(0.0, (src.width - 1) as f32);
                let x0 = sx.floor() as usize;
                let x1 = (x0 + 1).min(src.width - 1);
                let fx = sx - x0 as f32;

                let p00 = src.pixel(x0, y0);
                let p10 = src.pixel(x1, y0);
                let p01 = src.pixel(x0, y1);
                let p11 = src.pixel(x1, y1);
                let mut rgb = [0u8; 3];
                for c in 0..3 {
                    let top = p00[c] as f32 * (1.0 - fx) + p10[c] as f32 * fx;
                    let bot = p01[c] as f32 * (1.0 - fx) + p11[c] as f32 * fx;
                    rgb[c] = (top * (1.0 - fy) + bot * fy)
                        .clamp(0.0, 255.0)
                        .round() as u8;
                }
                out.set_pixel(dx, dy, rgb);
            }
        }
    }

    out
}
pub fn morph_dilate_rect(mask: &MaskImage, k_size: usize) -> MaskImage {
    let w = mask.width;
    let h = mask.height;
    let r = k_size / 2;
    let mut tmp = MaskImage::zeros(w, h);
    let mut out = MaskImage::zeros(w, h);

    for y in 0..h {
        for x in 0..w {
            let x0 = x.saturating_sub(r);
            let x1 = (x + r + 1).min(w);
            let mut hit = 0u8;
            for sx in x0..x1 {
                if mask.get(sx, y) > 0 {
                    hit = 255;
                    break;
                }
            }
            tmp.set(x, y, hit);
        }
    }

    for y in 0..h {
        let y0 = y.saturating_sub(r);
        let y1 = (y + r + 1).min(h);
        for x in 0..w {
            let mut hit = 0u8;
            for sy in y0..y1 {
                if tmp.get(x, sy) > 0 {
                    hit = 255;
                    break;
                }
            }
            out.set(x, y, hit);
        }
    }
    out
}

/// 矩形結構元素侵蝕（分離式水平 + 垂直）。
pub fn morph_erode_rect(mask: &MaskImage, k_size: usize) -> MaskImage {
    let w = mask.width;
    let h = mask.height;
    let r = k_size / 2;
    let mut tmp = MaskImage::zeros(w, h);
    let mut out = MaskImage::zeros(w, h);

    for y in 0..h {
        for x in 0..w {
            let x0 = x.saturating_sub(r);
            let x1 = (x + r + 1).min(w);
            let mut all = 255u8;
            for sx in x0..x1 {
                if mask.get(sx, y) == 0 {
                    all = 0;
                    break;
                }
            }
            tmp.set(x, y, all);
        }
    }

    for y in 0..h {
        let y0 = y.saturating_sub(r);
        let y1 = (y + r + 1).min(h);
        for x in 0..w {
            let mut all = 255u8;
            for sy in y0..y1 {
                if tmp.get(x, sy) == 0 {
                    all = 0;
                    break;
                }
            }
            out.set(x, y, all);
        }
    }
    out
}

/// 形態學閉運算（先膨脹後侵蝕）。
pub fn morph_close(mask: &MaskImage, k_size: usize) -> MaskImage {
    morph_erode_rect(&morph_dilate_rect(mask, k_size), k_size)
}

/// 形態學開運算（先侵蝕後膨脹）。
pub fn morph_open(mask: &MaskImage, k_size: usize) -> MaskImage {
    morph_dilate_rect(&morph_erode_rect(mask, k_size), k_size)
}

/// 填充二值遮罩內部的封閉孔洞（從四週邊界進行 4-連通背景漫水，未觸及的 0 像素皆視為孔洞填滿）。
pub fn fill_holes(mask: &MaskImage) -> MaskImage {
    let w = mask.width;
    let h = mask.height;
    if w == 0 || h == 0 {
        return mask.clone();
    }

    let mut exterior = vec![false; w * h];
    let mut stack: Vec<(usize, usize)> = Vec::new();

    for x in 0..w {
        if mask.data[x] == 0 {
            exterior[x] = true;
            stack.push((x, 0));
        }
        let bot_idx = (h - 1) * w + x;
        if h > 1 && mask.data[bot_idx] == 0 && !exterior[bot_idx] {
            exterior[bot_idx] = true;
            stack.push((x, h - 1));
        }
    }
    for y in 1..h.saturating_sub(1) {
        let left_idx = y * w;
        if mask.data[left_idx] == 0 && !exterior[left_idx] {
            exterior[left_idx] = true;
            stack.push((0, y));
        }
        let right_idx = y * w + (w - 1);
        if w > 1 && mask.data[right_idx] == 0 && !exterior[right_idx] {
            exterior[right_idx] = true;
            stack.push((w - 1, y));
        }
    }

    while let Some((cx, cy)) = stack.pop() {
        if cx > 0 {
            let nidx = cy * w + (cx - 1);
            if mask.data[nidx] == 0 && !exterior[nidx] {
                exterior[nidx] = true;
                stack.push((cx - 1, cy));
            }
        }
        if cx + 1 < w {
            let nidx = cy * w + (cx + 1);
            if mask.data[nidx] == 0 && !exterior[nidx] {
                exterior[nidx] = true;
                stack.push((cx + 1, cy));
            }
        }
        if cy > 0 {
            let nidx = (cy - 1) * w + cx;
            if mask.data[nidx] == 0 && !exterior[nidx] {
                exterior[nidx] = true;
                stack.push((cx, cy - 1));
            }
        }
        if cy + 1 < h {
            let nidx = (cy + 1) * w + cx;
            if mask.data[nidx] == 0 && !exterior[nidx] {
                exterior[nidx] = true;
                stack.push((cx, cy + 1));
            }
        }
    }

    let mut out = mask.clone();
    for (dst, &is_ext) in out.data.iter_mut().zip(exterior.iter()) {
        if !is_ext {
            *dst = 255;
        }
    }
    out
}

/// 8-連通分量標記，回傳 `(labels, areas)`；其中 label `0` 代表背景。
pub fn connected_components_8(mask: &MaskImage) -> (Vec<u32>, Vec<usize>) {
    let w = mask.width;
    let h = mask.height;
    let mut labels = vec![0u32; w * h];
    let mut areas = vec![0usize]; // index 0 為背景
    let mut stack: Vec<(usize, usize)> = Vec::new();
    let mut cur_label = 0u32;

    for y in 0..h {
        for x in 0..w {
            let idx = y * w + x;
            if mask.data[idx] == 0 || labels[idx] != 0 {
                continue;
            }
            cur_label += 1;
            let mut area = 0usize;
            labels[idx] = cur_label;
            stack.push((x, y));

            while let Some((cx, cy)) = stack.pop() {
                area += 1;
                let nx0 = cx.saturating_sub(1);
                let nx1 = (cx + 1).min(w - 1);
                let ny0 = cy.saturating_sub(1);
                let ny1 = (cy + 1).min(h - 1);

                for ny in ny0..=ny1 {
                    let row = ny * w;
                    for nx in nx0..=nx1 {
                        let nidx = row + nx;
                        if mask.data[nidx] > 0 && labels[nidx] == 0 {
                            labels[nidx] = cur_label;
                            stack.push((nx, ny));
                        }
                    }
                }
            }
            areas.push(area);
        }
    }

    (labels, areas)
}

/// 計算浮點陣列的中位數（空陣列回傳 0.0）。
pub fn median_f32(values: &mut [f32]) -> f32 {
    if values.is_empty() {
        return 0.0;
    }
    values.sort_by(|a, b| a.total_cmp(b));
    let mid = values.len() / 2;
    if values.len() % 2 == 1 {
        values[mid]
    } else {
        0.5 * (values[mid - 1] + values[mid])
    }
}

/// 計算百分位數（`q` 介於 `0.0..=100.0`，採線性內插，與 NumPy `np.percentile` 一致）。
pub fn percentile_f32(values: &mut [f32], q: f32) -> f32 {
    if values.is_empty() {
        return 0.0;
    }
    values.sort_by(|a, b| a.total_cmp(b));
    if values.len() == 1 {
        return values[0];
    }
    let pos = (q.clamp(0.0, 100.0) / 100.0) * (values.len() - 1) as f32;
    let lo = pos.floor() as usize;
    let hi = pos.ceil() as usize;
    let frac = pos - lo as f32;
    values[lo] * (1.0 - frac) + values[hi] * frac
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resize_bgr_downscale_and_upscale() {
        let mut img = BgrImage::new(4, 4, [10, 20, 30]);
        img.set_pixel(0, 0, [100, 150, 200]);
        img.set_pixel(1, 0, [100, 150, 200]);
        img.set_pixel(0, 1, [100, 150, 200]);
        img.set_pixel(1, 1, [100, 150, 200]);

        let down = resize_bgr(&img, 2, 2);
        assert_eq!(down.width, 2);
        assert_eq!(down.height, 2);
        assert_eq!(down.pixel(0, 0), [100, 150, 200]);
        assert_eq!(down.pixel(1, 1), [10, 20, 30]);

        let up = resize_bgr(&down, 4, 4);
        assert_eq!(up.width, 4);
        assert_eq!(up.height, 4);
        assert_eq!(up.pixel(0, 0), [100, 150, 200]);
    }
}
