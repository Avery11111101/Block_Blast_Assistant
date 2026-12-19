//! 8×8 方塊消除（Block Blast）抗模糊視覺辨識與高分 Combo 指引助手 — Rust 進入點。

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use block_blast_assistant::capture::screen_capture::enable_dpi_awareness;
use block_blast_assistant::ui::app::AssistantApp;

fn main() -> eframe::Result<()> {
    enable_dpi_awareness();

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("8×8 方塊消除指引助手")
            .with_inner_size([
                420.0,
                if cfg!(target_os = "macos") {
                    830.0
                } else {
                    750.0
                },
            ])
            .with_resizable(false)
            .with_always_on_top(),
        ..Default::default()
    };

    eframe::run_native(
        "8×8 方塊消除指引助手",
        options,
        Box::new(|cc| Ok(Box::new(AssistantApp::new(cc)))),
    )
}
