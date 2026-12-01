//! Client library: assets, save metadata, the client world and (in the
//! binary) the game loop.
//!
//! Kept as a library so the binary stays a thin wrapper and the client logic
//! remains unit-testable.

pub mod accounts;
pub mod assets;
pub mod audio;
pub mod auth;
pub mod cb;
pub mod charset;
pub mod clipboard;
pub mod cpu_profile;
pub mod display;
pub mod dns;
pub mod entity;
pub mod frame_profile;
pub mod game;
pub mod gui;
pub mod heads;
pub mod http;
pub mod i18n;
pub mod keys;
pub mod level;
pub mod memory;
pub mod mouse;
pub mod net;
pub mod of_options;
pub mod options;
pub mod player;
pub mod render;
pub mod resource_packs;
pub mod saves;
pub mod scoreboard;
pub mod screenshot;
pub mod servers;
pub mod session;
pub mod settings;
pub mod shaders;
pub mod skins;
pub mod texture_animation;
pub mod ticks;
pub mod weather;
pub mod win_input;
pub mod workers;
pub mod world_stream;
pub mod world_view;
pub mod zip;

use std::path::PathBuf;

/// `Minecraft.getWorkingDirectory("minecraft")`, the game directory when no
/// `--gameDir` is given: `%APPDATA%\.minecraft` on Windows,
/// `~/Library/Application Support/minecraft` on macOS and `~/.minecraft`
/// elsewhere; the current directory when none is known.
pub fn default_game_dir() -> PathBuf {
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    if cfg!(windows) {
        std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .unwrap_or(home)
            .join(".minecraft")
    } else if cfg!(target_os = "macos") {
        home.join("Library/Application Support/minecraft")
    } else {
        home.join(".minecraft")
    }
}
