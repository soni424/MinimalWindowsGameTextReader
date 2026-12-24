//! Game Text Reader: reads game text from the screen aloud.
pub mod app;
pub mod audio;
pub mod capture;
pub mod clipboard;
pub mod desktop;
pub mod eyes;
pub mod image;
pub mod log;
pub mod ocr;
pub mod overlay;
pub mod shell;
pub mod speech;
pub mod system;
pub mod tray;
pub mod ui;
pub mod views;
pub mod voice;
pub mod web;
pub mod window;

/// When and from which source this program was built; set by `build.rs`.
pub const BUILD: &str = env!("GTR_BUILD");
