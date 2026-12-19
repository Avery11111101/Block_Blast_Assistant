//! 8×8 方塊消除（Block Blast）抗模糊視覺辨識與高分 Combo 指引助手 — Rust 進入點。

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use block_blast_assistant::capture::screen_capture::enable_dpi_awareness;
use block_blast_assistant::ui::app::AssistantApp;
use block_blast_assistant::ui::app_icon::create_app_icon;

fn main() -> eframe::Result<()> {
    enable_dpi_awareness();

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("8×8 方塊消除指引助手")
        .with_icon(create_app_icon())
        .with_inner_size([
            440.0,
            if cfg!(target_os = "macos") {
                830.0
            } else {
                760.0
            },
        ])
        .with_min_inner_size([360.0, 520.0])
        .with_resizable(true);

    // macOS 尚未確認系統權限前不得置頂，避免遮擋系統授權對話框。
    #[cfg(not(target_os = "macos"))]
    {
        viewport = viewport.with_always_on_top();
    }

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "8×8 方塊消除指引助手",
        options,
        Box::new(|cc| Ok(Box::new(AssistantApp::new(cc)))),
    )
}
