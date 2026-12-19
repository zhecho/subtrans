// Subtrans: native subtitle translator.
pub mod subs;
pub mod clock;
pub mod bridge;
pub mod mt;
pub mod models;
pub mod cache;
pub mod scheduler;
pub mod overlay;
pub mod settings;
pub mod tray;
pub mod app_state;
pub mod worker_slot;

/// The app version and the commit it is built from, e.g. `0.1.0 (3222b4c, 2026-12-18)`; the
/// commit ends in `-dirty` when the build has changes that are not committed.
pub const VERSION: &str = concat!(env!("CARGO_PKG_VERSION"), " (", env!("SUBTRANS_BUILD"), ")");

/// The Subtrans Link version in the repository's `helper/manifest.json` when the app was built.
pub const LINK_VERSION: &str = env!("SUBTRANS_LINK_VERSION");

#[cfg(test)]
mod tests {
    #[test]
    fn version_names_the_commit() {
        let build = super::VERSION.strip_prefix(concat!(env!("CARGO_PKG_VERSION"), " (")).unwrap();
        let commit = build.split([',', ')']).next().unwrap();
        assert!(commit.len() >= 7, "{}", super::VERSION);
    }
}
