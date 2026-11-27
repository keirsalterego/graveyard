//! Bakes the git commit and a dirty flag into the binary, so every trace names the code that ran.

use std::process::Command;

const INPUTS: [&str; 7] = ["src", "prompts", "config", "dashboard", "Cargo.toml", "Cargo.lock", "build.rs"];

fn git(args: &[&str]) -> Option<String> {
    let out = Command::new("git").args(args).output().ok().filter(|o| o.status.success())?;
    Some(String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

fn main() {
    for p in [".git/HEAD", ".git/index", ".git/refs"].iter().chain(&INPUTS) {
        println!("cargo:rerun-if-changed={p}");
    }
    // A container build has no .git; the Dockerfile passes both values in from the host's checkout.
    println!("cargo:rerun-if-env-changed=GRAVEYARD_COMMIT");
    println!("cargo:rerun-if-env-changed=GRAVEYARD_DIRTY");
    let commit = std::env::var("GRAVEYARD_COMMIT").ok().or_else(|| git(&["rev-parse", "HEAD"])).unwrap_or_else(|| "unknown".into());
    // Only files that go into the binary count; a new trace or note doesn't make the build dirty.
    let mut status = vec!["status", "--porcelain", "--"];
    status.extend(INPUTS);
    let dirty = match std::env::var("GRAVEYARD_DIRTY") {
        Ok(v) => v != "false",
        Err(_) => git(&status).is_none_or(|s| !s.is_empty()),
    };
    println!("cargo:rustc-env=GRAVEYARD_COMMIT={commit}");
    println!("cargo:rustc-env=GRAVEYARD_DIRTY={dirty}");
}
