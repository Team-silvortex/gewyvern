//! Host-only byte-slice runner for the same step() functions used by the
//! observer. No sockets, BPF loader, shell or external service.
use std::fs;
use std::io::Write;
use std::os::unix::fs::DirBuilderExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};

struct TempDir(PathBuf);
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub(super) fn run(name: &str, program: &str, harness: &str) -> Vec<u8> {
    let path = std::env::temp_dir().join(format!("gewyvern-{name}-{}", std::process::id()));
    fs::DirBuilder::new().mode(0o700).create(&path).unwrap();
    let dir = TempDir(path);
    let exe = dir.0.join("memory");
    let (_, source) = program.split_once("#include <bpf/bpf_helpers.h>").unwrap();
    let (parser, _) = source.split_once("#define STREAM_ROW ").unwrap();
    let source = harness.replace("/* INSERT PRODUCTION PARSER */", parser);
    let mut cc = Command::new("cc")
        .args(["-std=c11", "-O2", "-Wall", "-Werror", "-I"])
        .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/ebpf/production"))
        .args(["-x", "c", "-", "-o"])
        .arg(&exe)
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = cc.stdin.take().unwrap();
    stdin
        .write_all(include_bytes!("test_memory.inc.c"))
        .unwrap();
    stdin.write_all(source.as_bytes()).unwrap();
    drop(stdin);
    assert!(cc.wait().unwrap().success());
    let output = Command::new(exe).output().unwrap();
    assert!(output.status.success(), "{output:?}");
    output.stdout
}
