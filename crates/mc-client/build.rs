//! Embeds the git commit and branch, as the Java client reads them from
//! `git.properties` for the main menu's build string.

use std::process::Command;

fn git(args: &[&str]) -> Option<String> {
    let out = Command::new("git").args(args).output().ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
        .filter(|s| !s.is_empty())
}

fn main() {
    let commit = git(&["rev-parse", "--short=7", "HEAD"]).unwrap_or_else(|| "?".into());
    let branch = git(&["rev-parse", "--abbrev-ref", "HEAD"]).unwrap_or_else(|| "?".into());
    println!("cargo:rustc-env=CB_GIT_COMMIT={commit}");
    println!("cargo:rustc-env=CB_GIT_BRANCH={branch}");
    println!("cargo:rerun-if-changed=../../.git/HEAD");
}
