//! 載入 Windows 系統繁體中文字體至 egui，確保中文介面清晰無亂碼。

use std::fs;

/// 嘗試從 Windows 系統字體目錄載入微軟正黑體（Microsoft JhengHei）作為主要字體。
pub fn configure_chinese_fonts(ctx: &egui::Context) {
    let candidates = [
        r"C:\Windows\Fonts\msjh.ttc",
        r"C:\Windows\Fonts\msjh.ttf",
        r"C:\Windows\Fonts\msyh.ttc",
        r"C:\Windows\Fonts\mingliu.ttc",
    ];

    for path in candidates {
        if let Ok(bytes) = fs::read(path) {
            let mut fonts = egui::FontDefinitions::default();
            fonts
                .font_data
                .insert("cjk_ui".to_owned(), egui::FontData::from_owned(bytes));

            if let Some(prop) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
                prop.insert(0, "cjk_ui".to_owned());
            }
            if let Some(mono) = fonts.families.get_mut(&egui::FontFamily::Monospace) {
                mono.push("cjk_ui".to_owned());
            }
            ctx.set_fonts(fonts);
            return;
        }
    }
}
