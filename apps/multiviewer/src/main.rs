//! OMT Multiviewer (egui/eframe + shared wgpu device).

// Hide the console window for release GUI launches on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;

use clap::Parser;
use suite_core::{LaunchOverrides, init_tracing, t};

#[derive(Debug, Parser)]
#[command(name = "omt-multiviewer", about = "OMT Multiviewer")]
struct Args {
    /// UI language (`en` / `ja`).
    #[arg(long)]
    language: Option<String>,
    /// Theme (`light` / `dark` / `system`).
    #[arg(long)]
    theme: Option<String>,
}

fn main() -> anyhow::Result<()> {
    init_tracing();
    let args = Args::parse();
    let overrides = LaunchOverrides::resolve(
        args.language
            .as_deref()
            .and_then(|value| value.parse().ok()),
        args.theme.as_deref().and_then(|value| value.parse().ok()),
        None,
    );
    let title = t(overrides.language, "tool.multiviewer").to_string();
    app::run_eframe(title, overrides.language, overrides.theme)
}
