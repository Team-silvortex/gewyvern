//! Only bundled, reviewed transition profiles generate host code.
use std::{env, fs, path::PathBuf};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out = PathBuf::from(env::var_os("OUT_DIR").ok_or("missing OUT_DIR")?);
    let mut files = Vec::new();
    for (protocol, name) in [
        ("smtp", "submission"),
        ("mqtt", "delivery"),
        ("redis", "serial"),
        ("memcached", "binary"),
    ] {
        let path = format!("src/evidence/{protocol}/{name}.gewy");
        println!("cargo:rerun-if-changed={path}");
        let source = fs::read_to_string(&path)?;
        let template = format!("{protocol}_{name}");
        let code = gewylang_compiler::compile_transition_bindings(&source, &template)
            .map_err(|error| format!("{path}: {error}"))?;
        files.push((out.join(format!("{template}.rs")), code));
    }
    for (path, code) in files {
        fs::write(path, code)?;
    }
    Ok(())
}
