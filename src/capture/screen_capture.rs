//! 高速 Win32 GDI 螢幕擷取與多幀中位數融合（抗低畫質壓縮雜訊）。

use std::thread;
use std::time::Duration;

use crate::capture::window_tracker::find_window_by_title;
use crate::models::{CalibrationProfile, Region};
use crate::vision::img::BgrImage;

/// 啟用 Windows Per-Monitor DPI Awareness，避免多螢幕縮放導致座標錯位。
#[cfg(windows)]
pub fn enable_dpi_awareness() {
    use windows_sys::Win32::UI::HiDpi::{SetProcessDpiAwareness, PROCESS_PER_MONITOR_DPI_AWARE};
    use windows_sys::Win32::UI::WindowsAndMessaging::SetProcessDPIAware;

    unsafe {
        if SetProcessDpiAwareness(PROCESS_PER_MONITOR_DPI_AWARE) < 0 {
            let _ = SetProcessDPIAware();
        }
    }
}

#[cfg(not(windows))]
pub fn enable_dpi_awareness() {}

/// 執行緒安全的螢幕擷取器。
#[derive(Debug, Default, Clone)]
pub struct ScreenCapturer;

impl ScreenCapturer {
    pub fn new() -> Self {
        Self
    }

    /// 擷取指定螢幕區域，回傳 BGR 格式影像。
    #[cfg(windows)]
    pub fn capture_region(&self, region: Region) -> Result<BgrImage, String> {
        use std::ffi::c_void;
        use std::mem::size_of;
        use std::ptr::null_mut;

        use windows_sys::Win32::Graphics::Gdi::{
            BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC,
            GetDIBits, ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, CAPTUREBLT,
            DIB_RGB_COLORS, RGBQUAD, SRCCOPY,
        };

        let w = region.width.max(1);
        let h = region.height.max(1);

        unsafe {
            let screen_dc = GetDC(null_mut());
            if screen_dc.is_null() {
                return Err("無法取得螢幕 DC".to_string());
            }

            let mem_dc = CreateCompatibleDC(screen_dc);
            if mem_dc.is_null() {
                ReleaseDC(null_mut(), screen_dc);
                return Err("無法建立相容 DC".to_string());
            }

            let bmp = CreateCompatibleBitmap(screen_dc, w, h);
            if bmp.is_null() {
                DeleteDC(mem_dc);
                ReleaseDC(null_mut(), screen_dc);
                return Err("無法建立相容位圖".to_string());
            }

            let old_obj = SelectObject(mem_dc, bmp);
            let blt_ok = BitBlt(
                mem_dc,
                0,
                0,
                w,
                h,
                screen_dc,
                region.left,
                region.top,
                SRCCOPY | CAPTUREBLT,
            );

            let mut bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h, // 負值表示由上到下（top-down）
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB,
                    biSizeImage: 0,
                    biXPelsPerMeter: 0,
                    biYPelsPerMeter: 0,
                    biClrUsed: 0,
                    biClrImportant: 0,
                },
                bmiColors: [RGBQUAD {
                    rgbBlue: 0,
                    rgbGreen: 0,
                    rgbRed: 0,
                    rgbReserved: 0,
                }],
            };

            let mut bgra = vec![0u8; (w as usize) * (h as usize) * 4];
            let dib_rows = if blt_ok != 0 {
                GetDIBits(
                    mem_dc,
                    bmp,
                    0,
                    h as u32,
                    bgra.as_mut_ptr() as *mut c_void,
                    &mut bmi,
                    DIB_RGB_COLORS,
                )
            } else {
                0
            };

            SelectObject(mem_dc, old_obj);
            DeleteObject(bmp);
            DeleteDC(mem_dc);
            ReleaseDC(null_mut(), screen_dc);

            if blt_ok == 0 || dib_rows == 0 {
                return Err("螢幕擷取 BitBlt / GetDIBits 失敗".to_string());
            }

            let mut bgr = Vec::with_capacity((w as usize) * (h as usize) * 3);
            for px in bgra.chunks_exact(4) {
                bgr.push(px[0]);
                bgr.push(px[1]);
                bgr.push(px[2]);
            }

            Ok(BgrImage::from_raw(w as usize, h as usize, bgr))
        }
    }

    #[cfg(not(windows))]
    pub fn capture_region(&self, _region: Region) -> Result<BgrImage, String> {
        Err("螢幕擷取僅支援 Windows 平台".to_string())
    }

    /// 連續擷取多幀並取逐像素中位數融合，有效抑制串流壓縮噪點與閃爍。
    pub fn capture_fused(
        &self,
        region: Region,
        frames: usize,
        interval_ms: u64,
    ) -> Result<BgrImage, String> {
        if frames <= 1 {
            return self.capture_region(region);
        }

        let mut samples = Vec::with_capacity(frames);
        for idx in 0..frames {
            samples.push(self.capture_region(region)?);
            if idx + 1 < frames && interval_ms > 0 {
                thread::sleep(Duration::from_millis(interval_ms));
            }
        }

        let w = samples[0].width;
        let h = samples[0].height;
        let len = samples[0].data.len();
        let mut fused = vec![0u8; len];

        if frames == 3 {
            let a = &samples[0].data;
            let b = &samples[1].data;
            let c = &samples[2].data;
            for i in 0..len {
                fused[i] = median3_u8(a[i], b[i], c[i]);
            }
        } else {
            let mut col = vec![0u8; frames];
            for i in 0..len {
                for (f, sample) in samples.iter().enumerate() {
                    col[f] = sample.data[i];
                }
                col.sort_unstable();
                fused[i] = col[frames / 2];
            }
        }

        Ok(BgrImage::from_raw(w, h, fused))
    }

    /// 依據校準設定計算當下絕對螢幕座標（支援綁定視窗自動跟隨）。
    pub fn resolve_regions(&self, profile: &CalibrationProfile) -> (Region, Region) {
        if profile.relative_to_window {
            if let Some(ref title) = profile.window_title {
                if let Some(win) = find_window_by_title(title) {
                    return (
                        profile.board_region.offset(win.region.left, win.region.top),
                        profile.tray_region.offset(win.region.left, win.region.top),
                    );
                }
            }
        }
        (profile.board_region, profile.tray_region)
    }

    /// 同時擷取棋盤區與下方三塊區的融合影像（聯集一次擷取確保時間一致）。
    pub fn capture_game_pair(
        &self,
        profile: &CalibrationProfile,
        fused_frames: usize,
    ) -> Result<(BgrImage, BgrImage), String> {
        let (board_reg, tray_reg) = self.resolve_regions(profile);
        let left = board_reg.left.min(tray_reg.left);
        let top = board_reg.top.min(tray_reg.top);
        let right = (board_reg.left + board_reg.width).max(tray_reg.left + tray_reg.width);
        let bottom = (board_reg.top + board_reg.height).max(tray_reg.top + tray_reg.height);
        let union_reg = Region::new(left, top, right - left, bottom - top);

        let full = self.capture_fused(union_reg, fused_frames, 25)?;

        let bx = (board_reg.left - left).max(0) as usize;
        let by = (board_reg.top - top).max(0) as usize;
        let tx = (tray_reg.left - left).max(0) as usize;
        let ty = (tray_reg.top - top).max(0) as usize;

        let board_img = full.crop(
            bx,
            by,
            bx + board_reg.width.max(1) as usize,
            by + board_reg.height.max(1) as usize,
        );
        let tray_img = full.crop(
            tx,
            ty,
            tx + tray_reg.width.max(1) as usize,
            ty + tray_reg.height.max(1) as usize,
        );
        Ok((board_img, tray_img))
    }
}

#[inline]
fn median3_u8(a: u8, b: u8, c: u8) -> u8 {
    a.max(b).min(c.max(a.min(b)))
}
