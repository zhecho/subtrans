//! The subtitle overlay: what to show (`model`) and the window that shows it (`window`).

pub mod model;
pub mod window;

pub use model::{Frame, Line, Status, line_at, status_text};
pub use window::run_overlay;
