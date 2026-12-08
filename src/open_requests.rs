//! Files the operating system asks the app to open: from the command line,
//! or (on macOS) from Finder while the app runs. The app picks them up each
//! frame.

use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use eframe::egui;

static WAITING: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
static CONTEXT: OnceLock<egui::Context> = OnceLock::new();

pub fn push(paths: impl IntoIterator<Item = PathBuf>) {
    WAITING
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .extend(paths);
    if let Some(ctx) = CONTEXT.get() {
        ctx.request_repaint();
    }
}

/// Lets requests that arrive later wake the window.
pub fn set_context(ctx: &egui::Context) {
    let _ = CONTEXT.set(ctx.clone());
}

pub fn take() -> Vec<PathBuf> {
    std::mem::take(&mut *WAITING.lock().unwrap_or_else(|e| e.into_inner()))
}
