//! The GUI's look and pages (the Bluetooth side lives in the `peats` library).

pub mod app_icon;
pub mod demo;
pub mod icons;
#[cfg(windows)]
pub mod instance;
pub mod pages;
pub mod prefs;
pub mod resident;
#[cfg(test)]
mod tests;
pub mod theme;
#[cfg(windows)]
pub mod tray;
pub mod tray_menu;
pub mod updates;
pub mod widgets;
