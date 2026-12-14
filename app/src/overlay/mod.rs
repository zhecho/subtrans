//! The subtitle overlay: what to show (`model`) and the window that shows it (`window`).

pub mod model;
pub mod screen;
pub mod window;

pub use model::{Frame, Line, Status, line_at, menu_status, overlay_chip, status_text};
pub use window::run_overlay;
