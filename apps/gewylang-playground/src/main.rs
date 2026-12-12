//! Build a standalone page. No server, JS toolchain or network is needed at runtime.
use base64::{Engine, engine::general_purpose::STANDARD};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

// Apply remapping to dependencies as well as the final cdylib. Stripping
// symbols alone leaves paths in Rust's panic locations.
fn build_roots(root: &Path, target: &Path) -> Vec<(PathBuf, &'static str)> {
    let mut paths = Vec::new();
    for (key, alias) in [
        ("HOME", "build-home"),
        ("USERPROFILE", "build-home"),
        ("RUSTUP_HOME", "rustup"),
        ("CARGO_HOME", "cargo"),
    ] {
        if let Some(path) = env::var_os(key) {
            paths.push((PathBuf::from(path), alias));
        }
    }
    paths.push((root.to_path_buf(), "workspace"));
    paths.push((target.to_path_buf(), "target"));
    paths.retain(|(path, _)| path.is_absolute() && path.parent().is_some());
    paths
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()?;
    let target =
        env::var_os("CARGO_TARGET_DIR").map_or_else(|| root.join("target"), |path| root.join(path));
    let cargo = env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let paths = build_roots(&root, &target);
    let mut flags = env::var("CARGO_ENCODED_RUSTFLAGS").unwrap_or_else(|_| {
        env::var("RUSTFLAGS")
            .unwrap_or_default()
            .split_ascii_whitespace()
            .collect::<Vec<_>>()
            .join("\x1f")
    });
    for (path, alias) in &paths {
        if !flags.is_empty() {
            flags.push('\x1f');
        }
        flags.push_str(&format!("--remap-path-prefix={}={alias}", path.display()));
    }
    let status = Command::new(cargo)
        .current_dir(&root)
        .env("CARGO_ENCODED_RUSTFLAGS", flags)
        .args([
            "rustc",
            "--locked",
            "--lib",
            "-p",
            "gewylang-playground",
            "--target",
            "wasm32-unknown-unknown",
            "--profile",
            "playground",
            "--target-dir",
        ])
        .arg(&target)
        .args(["--", "-C", "link-arg=--max-memory=67108864"])
        .status()?;
    if !status.success() {
        return Err(
            "WebAssembly build failed. Check rustup target add wasm32-unknown-unknown.".into(),
        );
    }
    let wasm = fs::read(target.join("wasm32-unknown-unknown/playground/gewylang_playground.wasm"))?;
    for (path, _) in &paths {
        let prefix = format!("{}{}", path.display(), std::path::MAIN_SEPARATOR);
        if wasm
            .windows(prefix.len())
            .any(|bytes| bytes == prefix.as_bytes())
        {
            return Err("Playground Wasm still contains a local build path".into());
        }
    }
    let logo = include_str!("../../../docs/assets/branding/gewyvern-logo-v1.svg");
    let programs = serde_json::json!([
        include_str!("../../../protocols/cassandra/error/main.gewy"),
        include_str!("../../../protocols/cassandra/result/main.gewy"),
    ]);
    let html = include_str!("../web/index.html")
        .replace("{{version}}", env!("CARGO_PKG_VERSION"))
        .replace("{{logo}}", logo)
        .replace("{{icon}}", &STANDARD.encode(logo))
        .replace("{{style}}", include_str!("../web/style.css"))
        .replace("{{worker}}", include_str!("../web/worker.js"))
        .replace("{{app}}", include_str!("../web/app.js"))
        .replace("{{wasm}}", &STANDARD.encode(wasm))
        .replace(
            "{{programs}}",
            &programs.to_string().replace('<', "\\u003c"),
        );
    let site = target.join("gewylang-playground");
    fs::create_dir_all(&site)?;
    let output = site.join("index.html");
    fs::write(&output, &html)?;
    println!("{} ({} bytes)", output.display(), html.len());
    Ok(())
}
