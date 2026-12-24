// No console window behind the app in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use eframe::egui;
use quickrecord::app::{MIN_SIZE, QuickRecord, SIZE};
use quickrecord::store::Store;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("QuickRecord")
            .with_inner_size(SIZE)
            .with_min_inner_size(MIN_SIZE)
            .with_icon(quickrecord::theme::icon(64)),
        ..Default::default()
    };
    let store = Store::default_folder().map(Store::new);
    eframe::run_native(
        "QuickRecord",
        options,
        Box::new(|cc| Ok(Box::new(QuickRecord::new(&cc.egui_ctx, store, true)))),
    )
}
