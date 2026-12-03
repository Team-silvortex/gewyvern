use std::{collections::BTreeSet, process::Command};

#[test]
fn operator_build_does_not_pull_in_authority_or_journal() {
    // Dev dependencies intentionally exercise real daemon and effect adapters.
    let output = Command::new(env!("CARGO"))
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .args([
            "tree",
            "--locked",
            "--offline",
            "-p",
            "leserpent-cli",
            "--target",
            "all",
            "--all-features",
            "--edges",
            "normal,build",
            "--prefix",
            "none",
            "--format",
            "{p}",
            "--color",
            "never",
        ])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let tree = String::from_utf8(output.stdout).unwrap();
    let packages: BTreeSet<_> = tree
        .lines()
        .filter_map(|l| l.split_whitespace().next())
        .collect();
    assert!(packages.contains("leserpent-bootstrap-trust"), "{tree}");
    for server_only in [
        "leserpent-adapters",
        "leserpent-runtime",
        "leserpentd",
        "rusqlite",
        "libsqlite3-sys",
    ] {
        assert!(
            !packages.contains(server_only),
            "CLI production closure gained {server_only}:\n{tree}"
        );
    }
}
