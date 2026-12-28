//! The subtitle overlay: what to show (`model`) and the window that shows it (`window`).

pub mod front;
pub mod model;
pub mod screen;
pub mod window;

pub use model::{Frame, Line, Status, Link, Notice, NOTICE_FOR, link_notice_text, menu_link, line_at, menu_model, menu_status, notice_text, status_text, strip_brackets};
pub use window::run_overlay;
