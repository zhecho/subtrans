//! Records the git commit the app is built from, so the menu can show which build is running,
//! and the Subtrans Link version it expects in Chrome.

use std::process::Command;

fn git(args: &[&str]) -> Option<String> {
    let out = Command::new("git").args(args).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// The `version` of the Subtrans Link extension in `../helper/manifest.json`.
fn link_version() -> String {
    let manifest = std::fs::read_to_string("../helper/manifest.json").expect("read ../helper/manifest.json");
    let json: serde_json::Value = serde_json::from_str(&manifest).expect("helper/manifest.json is JSON");
    json["version"].as_str().expect("helper/manifest.json has a version").to_string()
}

fn main() {
    println!("cargo:rustc-env=SUBTRANS_LINK_VERSION={}", link_version());
    println!("cargo:rerun-if-changed=../helper/manifest.json");
    let commit = git(&["rev-parse", "--short", "HEAD"]).unwrap_or_else(|| "unknown".into());
    // Tracked files changed since that commit: the build is not exactly the commit.
    let dirty = git(&["status", "--porcelain", "--untracked-files=no"]).is_some_and(|s| !s.is_empty());
    let date = git(&["log", "-1", "--format=%cs"]).unwrap_or_default();
    let build = format!("{commit}{}, {date}", if dirty { "-dirty" } else { "" });
    println!("cargo:rustc-env=SUBTRANS_BUILD={}", build.trim_end_matches(", "));

    // Run again after a commit, a checkout or a change to the sources.
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src");
    if let Some(dir) = git(&["rev-parse", "--absolute-git-dir"]) {
        for f in ["HEAD", "index", "packed-refs"] {
            println!("cargo:rerun-if-changed={dir}/{f}");
        }
        if let Some(head) = git(&["symbolic-ref", "-q", "HEAD"]) {
            println!("cargo:rerun-if-changed={dir}/{head}");
        }
    }
}
