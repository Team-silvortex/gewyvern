//! One reviewed policy per Cargo package. Only that package watches its source.
mod policy_build;

use std::{env, fs, io, path::PathBuf};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let reader = env!("CARGO_PKG_NAME")
        .strip_prefix("gewyvern-evidence-")
        .ok_or("expected a named evidence host")?;
    let out = PathBuf::from(env::var_os("OUT_DIR").ok_or("missing OUT_DIR")?);
    let policy = policy_build::select(reader)?;
    let source = root.join(policy.path);
    println!("cargo:rerun-if-changed={}", source.display());
    let code = policy.compile(&root)?;
    println!("cargo:rustc-env=EVIDENCE_TEMPLATE={}", policy.template);
    println!("cargo:rustc-env=EVIDENCE_SOURCE={}", source.display());
    let path = out.join(format!("{}.rs", policy.template));
    match fs::read(&path) {
        Ok(prev) if prev == code.as_bytes() => {}
        Err(err) if err.kind() != io::ErrorKind::NotFound => return Err(err.into()),
        _ => fs::write(path, code)?,
    }
    Ok(())
}
