//! Kernal Studio: development environment for the Commodore 64.
//!
//! Usage: `c64-ide [--config c64.toml] [project_folder]`
//!
//! Without `--config`: `c64.toml` of the user's configuration folder
//! (`~/.config/kernal-studio` on Linux), or `c64.toml` in the current folder
//! if it is the only one.

// No console window behind the IDE on Windows (kept in debug builds, for the
// messages).
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod about_ui;
mod address_link;
mod app;
mod areas;
mod asset_ui;
mod assets;
mod audio;
mod bitmap_ui;
mod breakpoints;
mod build_marks;
mod calc;
mod centering;
mod commands;
mod compile;
mod completion;
mod config;
mod crash;
mod crt;
#[cfg(test)]
mod cycle_tests;
mod definition;
mod diff;
mod doc_download;
mod docs_ui;
mod document;
mod drive_ui;
mod emu_ui;
mod emulator;
mod find;
mod finder;
mod folding;
mod fonts;
mod git;
mod git_ui;
mod help_topic;
mod help_ui;
mod highlight;
mod icons;
mod imports;
mod indent;
mod joystick;
mod keyboard_ui;
mod keymap;
mod launcher;
mod layout;
mod memory_edit;
mod memory_zones;
mod menu;
mod movie;
mod mp4;
mod music_playback;
mod music_ui;
mod new_file;
mod palette;
mod pixel_tool;
mod program_ui;
mod project;
mod project_dir;
mod project_joystick;
mod project_search;
mod project_settings_ui;
mod recovery;
mod rewind;
mod rom_id;
mod safe_write;
mod saved_folds;
mod session;
mod settings_ui;
mod sid_ui;
mod snapshots_ui;
mod source_symbols;
mod ted_ui;
mod test_resources;
mod theme;
mod theme_ui;
mod title_bar;
mod toolbar;
mod typed_keys;
mod update;
mod version;
mod vic_ui;
mod video;

use std::path::PathBuf;

fn main() -> eframe::Result<()> {
    crash::install(config::crash_log());
    let mut project_path = None;
    let mut config_path = config::default_path();
    let mut chosen_config = None;
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--config" {
            match args.next() {
                Some(p) => {
                    config_path = PathBuf::from(p);
                    chosen_config = Some(config_path.clone());
                }
                None => {
                    eprintln!("--config expects a file path.");
                    std::process::exit(2);
                }
            }
        } else {
            project_path = Some(PathBuf::from(arg));
        }
    }

    let mut viewport = egui::ViewportBuilder::default();
    if let Some(icon) = icons::app_icon(256) {
        viewport = viewport.with_icon(icon);
    }
    c64_i18n::set_lang(config::effective_language(config::read_language(
        &config_path,
    )));
    let options = eframe::NativeOptions {
        viewport: viewport
            .with_title("Kernal Studio")
            .with_app_id("kernal-studio")
            // No system frame when the IDE draws the title bar.
            .with_decorations(!config::read_look(&config_path).integrated_title_bar)
            .with_inner_size([1400.0, 900.0])
            .with_min_inner_size([800.0, 500.0]),
        ..Default::default()
    };
    update::clean();
    let result = eframe::run_native(
        "Kernal Studio",
        options,
        Box::new(move |cc| Ok(Box::new(app::IdeApp::new(cc, project_path, config_path)))),
    );
    update::restart_if_asked(chosen_config.as_deref());
    result
}
