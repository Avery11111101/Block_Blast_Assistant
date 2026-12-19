//! 程式內建視窗與工作列 / Dock 圖示（純 Rust 繪製 128×128 RGBA，對應 assets/app-icon.svg）。

/// 產生 128×128 RGBA 應用程式圖示資料。
pub fn create_app_icon() -> egui::IconData {
    const SIZE: usize = 128;
    let mut rgba = vec![0u8; SIZE * SIZE * 4];

    // 對應 SVG 512x512 -> 128x128（縮放 0.25）
    let bg_margin = 6.0_f32;
    let bg_radius = 26.0_f32;
    let bg_end = SIZE as f32 - bg_margin;

    // 3x3 方塊配置：(row, col, color_start, color_end)
    let cells: [(usize, usize, [f32; 3], [f32; 3]); 9] = [
        (0, 0, [56.0, 189.0, 248.0], [2.0, 132.0, 199.0]),   // 青
        (0, 1, [56.0, 189.0, 248.0], [2.0, 132.0, 199.0]),   // 青
        (0, 2, [30.0, 41.0, 59.0], [30.0, 41.0, 59.0]),      // 空槽
        (1, 0, [251.0, 191.0, 36.0], [217.0, 119.0, 6.0]),   // 琥珀
        (1, 1, [56.0, 189.0, 248.0], [2.0, 132.0, 199.0]),   // 青
        (1, 2, [52.0, 211.0, 153.0], [5.0, 150.0, 105.0]),   // 翠綠
        (2, 0, [251.0, 191.0, 36.0], [217.0, 119.0, 6.0]),   // 琥珀
        (2, 1, [251.0, 191.0, 36.0], [217.0, 119.0, 6.0]),   // 琥珀
        (2, 2, [52.0, 211.0, 153.0], [5.0, 150.0, 105.0]),   // 翠綠
    ];

    for y in 0..SIZE {
        for x in 0..SIZE {
            let fx = x as f32 + 0.5;
            let fy = y as f32 + 0.5;
            let idx = (y * SIZE + x) * 4;

            if !inside_rounded_rect(fx, fy, bg_margin, bg_margin, bg_end, bg_end, bg_radius) {
                continue;
            }

            let t_bg = ((fx + fy) / (2.0 * SIZE as f32)).clamp(0.0, 1.0);
            let mut r = lerp(15.0, 30.0, t_bg);
            let mut g = lerp(23.0, 41.0, t_bg);
            let mut b = lerp(42.0, 59.0, t_bg);

            for &(row, col, c0, c1) in &cells {
                let bx = 24.0 + col as f32 * 28.0;
                let by = 24.0 + row as f32 * 28.0;
                let bw = 24.0;
                if inside_rounded_rect(fx, fy, bx, by, bx + bw, by + bw, 4.5) {
                    let lt = (((fx - bx) + (fy - by)) / (2.0 * bw)).clamp(0.0, 1.0);
                    r = lerp(c0[0], c1[0], lt);
                    g = lerp(c0[1], c1[1], lt);
                    b = lerp(c0[2], c1[2], lt);
                    break;
                }
            }

            rgba[idx] = r.round() as u8;
            rgba[idx + 1] = g.round() as u8;
            rgba[idx + 2] = b.round() as u8;
            rgba[idx + 3] = 255;
        }
    }

    egui::IconData {
        rgba,
        width: SIZE as u32,
        height: SIZE as u32,
    }
}

#[inline]
fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn inside_rounded_rect(
    px: f32,
    py: f32,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    radius: f32,
) -> bool {
    if px < x0 || px > x1 || py < y0 || py > y1 {
        return false;
    }
    let cx = px.clamp(x0 + radius, x1 - radius);
    let cy = py.clamp(y0 + radius, y1 - radius);
    let dx = px - cx;
    let dy = py - cy;
    dx * dx + dy * dy <= radius * radius
}
