//! 標準形狀庫與抗模糊 IoU 模板比對單元測試。

use block_blast_assistant::shapes::{
    find_shape_by_name, match_mask_to_shape, shape_to_template, standard_shapes,
};
use block_blast_assistant::vision::img::{gaussian_blur_3x3_gray, GrayF32Image, MaskImage};

#[test]
fn test_standard_library_non_empty() {
    assert!(standard_shapes().len() >= 35);
}

#[test]
fn test_blurred_mask_matching() {
    let cell_px = 18usize;
    let targets = ["1x4_1", "2x2", "3x3", "L3_0", "T4_0", "S4_0"];

    for name in targets {
        let expected = find_shape_by_name(name).expect("shape should exist");
        let tmpl = shape_to_template(&expected, cell_px);

        // 邊緣補 4px 黑邊並重複套用 3×3 高斯平滑模擬 7×7 模糊
        let pw = tmpl.width + 8;
        let ph = tmpl.height + 8;
        let mut padded = GrayF32Image::zeros(pw, ph);
        for y in 0..tmpl.height {
            for x in 0..tmpl.width {
                if tmpl.get(x, y) > 0 {
                    padded.set(x + 4, y + 4, 255.0);
                }
            }
        }
        let blurred = gaussian_blur_3x3_gray(&gaussian_blur_3x3_gray(&padded));

        let mut noisy = MaskImage::zeros(pw, ph);
        let mut x_min = pw;
        let mut x_max = 0usize;
        let mut y_min = ph;
        let mut y_max = 0usize;
        for y in 0..ph {
            for x in 0..pw {
                if blurred.get(x, y) > 110.0 {
                    noisy.set(x, y, 255);
                    x_min = x_min.min(x);
                    x_max = x_max.max(x);
                    y_min = y_min.min(y);
                    y_max = y_max.max(y);
                }
            }
        }

        let crop = noisy.crop(x_min, y_min, x_max + 1, y_max + 1);
        let (matched, conf) = match_mask_to_shape(&crop, Some(cell_px as f32), None);
        assert_eq!(
            matched.cells, expected.cells,
            "Failed matching {name}, got {}",
            matched.name
        );
        assert!(conf > 0.70, "Low confidence for {name}: {conf}");
    }
}
