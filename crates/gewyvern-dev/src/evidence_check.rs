//! Choose between the in-memory preflight and the actual Rust host tests.
#[path = "../../../src/evidence/policy_build.rs"]
mod policy_build;

use crate::ProcessSpec;
use policy_build::{POLICIES, Policy, READERS};
use std::{fs, io, path::Path};

fn policies(root: &Path, selected: Option<&str>) -> Result<&'static [Policy], String> {
    match selected {
        Some(name) => policy_build::select(name).map(std::slice::from_ref),
        None => {
            policy_build::validate()?;
            check_inventory(root).map_err(|err| format!("evidence inventory: {err}"))?;
            Ok(POLICIES)
        }
    }
}

pub(super) fn test_spec(root: &Path, selected: Option<&str>) -> Result<ProcessSpec, String> {
    let mut args = vec![
        "test",
        "--locked",
        "--offline",
        "--profile",
        "lean",
        "--lib",
    ]
    .into_iter()
    .map(String::from)
    .collect::<Vec<_>>();
    if selected.is_none() {
        args.extend(["-p".into(), "gewyvern-evidence".into()]);
    }
    for policy in policies(root, selected)? {
        args.extend(["-p".into(), format!("gewyvern-evidence-{}", policy.reader)]);
    }
    Ok(ProcessSpec::new(
        "evidence-hosts",
        crate::cargo(),
        args,
        root,
    ))
}

pub(super) fn check(root: &Path, selected: Option<&str>) -> Result<(), String> {
    let policies = policies(root, selected)?;
    for policy in policies {
        policy.compile(root)?;
    }
    for policy in policies {
        println!("{}: {} ({})", policy.reader, policy.template, policy.path);
    }
    println!(
        "evidence: {} compiled in memory; Rust host not checked",
        policies.len()
    );
    Ok(())
}

// This scan only diagnoses drift. A discovered file is never compiled.
fn check_inventory(root: &Path) -> io::Result<()> {
    let library = root.join("src/evidence");
    let cli = root.join("src/main/evidence_cli");
    for reader in READERS {
        let host = library.join(reader);
        for module in [
            cli.join(format!("{reader}.rs")),
            host.join("Cargo.toml"),
            host.join("lib.rs"),
            host.join("policy.rs"),
        ] {
            if !module.is_file() {
                return Err(io::Error::other(format!(
                    "missing module {}",
                    module.display()
                )));
            }
        }
    }
    for file in fs::read_dir(&cli)? {
        let file = file?;
        let path = file.path();
        if path.extension().is_some_and(|ext| ext == "rs")
            && let Some(name) = path.file_stem().and_then(|s| s.to_str())
            && (library.join(file.file_name()).is_file()
                || library.join(name).join("lib.rs").is_file())
            && !READERS.contains(&name)
        {
            return Err(io::Error::other(format!(
                "unregistered reader `{name}` (see src/evidence/catalog.rs)"
            )));
        }
    }
    for dir in fs::read_dir(&library)? {
        let dir = dir?;
        if !dir.file_type()?.is_dir() {
            continue;
        }
        if dir.path().join("Cargo.toml").is_file()
            && !POLICIES.iter().any(|p| dir.file_name() == p.reader)
        {
            return Err(io::Error::other(format!(
                "unregistered host {} (see src/evidence/catalog.rs)",
                dir.path().display()
            )));
        }
        for file in fs::read_dir(dir.path())? {
            let path = file?.path();
            if path.extension().is_some_and(|ext| ext == "gewy")
                && !POLICIES.iter().any(|p| root.join(p.path) == path)
            {
                return Err(io::Error::other(format!(
                    "unregistered policy {} (see src/evidence/catalog.rs)",
                    path.display()
                )));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
