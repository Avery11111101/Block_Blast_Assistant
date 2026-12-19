//! 畫面穩定性偵測器：過濾拖曳與消除動畫，僅在畫面靜止後觸發辨識。

use std::time::Instant;

use crate::vision::img::{
    bgr_to_gray_f32, gaussian_blur_3x3_gray, resize_area_f32, BgrImage, GrayF32Image,
};

/// 透過 64×64 降採樣幀差判斷畫面是否由變動轉為穩定。
#[derive(Debug, Clone)]
pub struct FrameStabilityDetector {
    pub motion_threshold: f32,
    pub change_from_last_threshold: f32,
    pub stable_seconds: f64,

    prev_thumb: Option<GrayF32Image>,
    last_analyzed_thumb: Option<GrayF32Image>,
    stable_since: Option<f64>,
    has_triggered_current_still: bool,
    epoch: Instant,
}

impl Default for FrameStabilityDetector {
    fn default() -> Self {
        Self {
            motion_threshold: 3.2,
            change_from_last_threshold: 4.5,
            stable_seconds: 0.35,
            prev_thumb: None,
            last_analyzed_thumb: None,
            stable_since: None,
            has_triggered_current_still: false,
            epoch: Instant::now(),
        }
    }
}

impl FrameStabilityDetector {
    pub fn reset(&mut self) {
        self.prev_thumb = None;
        self.last_analyzed_thumb = None;
        self.stable_since = None;
        self.has_triggered_current_still = false;
    }

    fn to_thumb(frame_bgr: &BgrImage) -> GrayF32Image {
        let gray = bgr_to_gray_f32(frame_bgr);
        let small = resize_area_f32(&gray, 64, 64);
        gaussian_blur_3x3_gray(&small)
    }

    fn mean_abs_diff(a: &GrayF32Image, b: &GrayF32Image) -> f32 {
        if a.data.len() != b.data.len() || a.data.is_empty() {
            return 0.0;
        }
        let sum: f64 = a
            .data
            .iter()
            .zip(b.data.iter())
            .map(|(&x, &y)| (x - y).abs() as f64)
            .sum();
        (sum / a.data.len() as f64) as f32
    }

    /// 輸入最新畫面，回傳 `(是否應立即觸發辨識, 狀態描述)`。
    pub fn update(&mut self, frame_bgr: &BgrImage, now_override: Option<f64>) -> (bool, &'static str) {
        let ts = now_override.unwrap_or_else(|| self.epoch.elapsed().as_secs_f64());
        let thumb = Self::to_thumb(frame_bgr);

        let Some(prev) = self.prev_thumb.as_ref() else {
            self.prev_thumb = Some(thumb);
            self.stable_since = Some(ts);
            return (false, "初始化監控中");
        };

        let frame_diff = Self::mean_abs_diff(&thumb, prev);
        self.prev_thumb = Some(thumb.clone());

        if frame_diff > self.motion_threshold {
            self.stable_since = None;
            self.has_triggered_current_still = false;
            return (false, "偵測到畫面動畫中...");
        }

        let Some(since) = self.stable_since else {
            self.stable_since = Some(ts);
            return (false, "等待畫面穩定...");
        };

        if ts - since < self.stable_seconds {
            return (false, "等待畫面穩定...");
        }

        if self.has_triggered_current_still {
            return (false, "畫面穩定（已同步）");
        }

        if let Some(last) = self.last_analyzed_thumb.as_ref() {
            let ref_diff = Self::mean_abs_diff(&thumb, last);
            if ref_diff < self.change_from_last_threshold {
                self.has_triggered_current_still = true;
                return (false, "畫面無明顯變化");
            }
        }

        self.last_analyzed_thumb = Some(thumb);
        self.has_triggered_current_still = true;
        (true, "畫面已穩定，觸發辨識")
    }
}
