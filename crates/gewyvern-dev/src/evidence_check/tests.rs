use super::{READERS, check, policies, policy_build, test_spec};
use crate::{Workflow, repo_root};
use std::{env, fs, path::Path};

#[test]
fn accepts_one_optional_reader_not_a_list_or_a_source_path() {
    let parse = |s: &str| Workflow::parse(s.split_whitespace().map(str::to_owned).collect());
    assert_eq!(
        parse("check evidence").unwrap(),
        Workflow::CheckEvidence(None)
    );
    assert_eq!(
        parse("check evidence mqtt").unwrap(),
        Workflow::CheckEvidence(Some("mqtt".into()))
    );
    assert!(parse("check evidence mqtt smtp").is_err());
    assert_eq!(
        parse("test evidence").unwrap(),
        Workflow::TestEvidence(None)
    );
    assert_eq!(
        parse("test evidence mqtt").unwrap(),
        Workflow::TestEvidence(Some("mqtt".into()))
    );
    assert!(parse("test evidence mqtt smtp").is_err());
    assert!(parse("test mqtt").is_err());

    let root = Path::new("not-a-source-tree");
    for name in ["", "../mqtt", "MQTT", "other", "--report"] {
        assert!(test_spec(root, Some(name)).is_err());
        assert!(
            check(root, Some(name))
                .unwrap_err()
                .contains("unknown evidence reader")
        );
    }
}

#[test]
fn every_scoped_program_matches_the_complete_reviewed_bundle() {
    let root = repo_root().unwrap();
    check(&root, None).unwrap();
    let bundle = policies(&root, None).unwrap();
    assert!(!bundle.is_empty());
    assert!(bundle.iter().map(|p| p.reader).eq(READERS.iter().copied()));
    for entry in bundle {
        let scoped = policies(&root, Some(entry.reader)).unwrap();
        assert_eq!(scoped.len(), 1);
        assert_eq!(scoped[0].template, entry.template);
        let code = scoped[0].compile(&root).unwrap();
        assert!(!code.is_empty() && code == entry.compile(&root).unwrap());
    }
}

#[test]
fn selects_real_cargo_targets_without_a_product_test_filter() {
    let root = repo_root().unwrap();
    for reader in READERS {
        let spec = test_spec(&root, Some(reader)).unwrap();
        assert_eq!(
            spec.arguments,
            [
                "test",
                "--locked",
                "--offline",
                "--profile",
                "lean",
                "--lib",
                "-p",
                &format!("gewyvern-evidence-{reader}")
            ],
            "{reader}"
        );
    }
    let all = test_spec(&root, None).unwrap();
    assert_eq!(
        all.arguments.iter().filter(|a| *a == "-p").count(),
        policy_build::POLICIES.len() + 1
    );
    assert!(
        !all.arguments
            .iter()
            .any(|a| a == "--workspace" || a == "gewyvern")
    );
}

#[test]
fn nested_cargo_uses_the_same_package_environment_as_direct_cargo() {
    let root = repo_root().unwrap();
    let spec = test_spec(&root, Some("mqtt")).unwrap();
    let command = spec.command();
    for key in [
        "CARGO_MANIFEST_DIR",
        "CARGO_PKG_NAME",
        "CARGO_PKG_VERSION_MAJOR",
    ] {
        assert!(
            command
                .get_envs()
                .any(|(k, value)| k == key && value.is_none()),
            "{key}"
        );
    }
    for key in [
        "CARGO_TARGET_DIR",
        "CARGO_NET_OFFLINE",
        "RUSTFLAGS",
        "RUSTUP_TOOLCHAIN",
    ] {
        assert!(!command.get_envs().any(|(k, _)| k == key), "{key}");
    }
    let other = crate::ProcessSpec::new("other", "dotnet", ["test"], &root);
    assert_eq!(other.command().get_envs().count(), 0);
}

#[test]
fn cargo_hosts_are_independent_native_targets() {
    use std::{collections::BTreeSet, process::Command};

    let root = repo_root().unwrap();
    let result = Command::new(env!("CARGO"))
        .current_dir(&root)
        .args([
            "metadata",
            "--format-version=1",
            "--offline",
            "--locked",
            "--no-deps",
        ])
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let metadata: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    let packages = metadata["packages"].as_array().unwrap();
    let shared = "gewyvern-evidence";
    let expected: BTreeSet<_> = policies(&root, None)
        .unwrap()
        .iter()
        .map(|p| format!("{shared}-{}", p.reader))
        .chain([shared.to_owned()])
        .collect();
    let product = packages.iter().find(|p| p["name"] == "gewyvern").unwrap();
    let mut native = BTreeSet::new();
    for dep in product["dependencies"].as_array().unwrap() {
        let name = dep["name"].as_str().unwrap();
        if name.starts_with(shared) {
            assert_eq!(
                dep["target"], r#"cfg(not(target_family = "wasm"))"#,
                "{name}"
            );
            assert!(dep["kind"].is_null());
            native.insert(name.to_owned());
        }
    }
    assert_eq!(native, expected);

    let build = root
        .join("src/evidence/host_build.rs")
        .canonicalize()
        .unwrap();
    let mut hosts = BTreeSet::new();
    for pkg in packages {
        let name = pkg["name"].as_str().unwrap();
        if !name.starts_with(shared) {
            continue;
        }
        hosts.insert(name.to_owned());
        let script = pkg["targets"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["kind"][0] == "custom-build")
            .map(|t| {
                Path::new(t["src_path"].as_str().unwrap())
                    .canonicalize()
                    .unwrap()
            });
        assert_eq!(
            script.as_ref(),
            (name != shared).then_some(&build),
            "{name}"
        );
        for dep in pkg["dependencies"].as_array().unwrap() {
            let other = dep["name"].as_str().unwrap();
            assert!(
                other != "gewyvern" && !other.starts_with("gewyvern-evidence-"),
                "{name} must not compile {other}"
            );
            if dep["kind"].is_null() {
                assert_ne!(
                    other, "gewylang-compiler",
                    "{name} must use generated bindings"
                );
            }
        }
    }
    assert_eq!(hosts, expected);
}

#[test]
fn local_edits_are_read_fresh_and_unlisted_files_are_never_compiled() {
    let root = env::temp_dir().join(format!("gewyvern-evidence-check-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let dir = root.join("src/evidence/mqtt");
    fs::create_dir_all(&dir).unwrap();
    let rules = dir.join("delivery.gewy");
    let mqtt = || check(&root, Some("mqtt"));
    assert!(
        mqtt()
            .unwrap_err()
            .contains("src/evidence/mqtt/delivery.gewy")
    );
    fs::copy(
        repo_root().unwrap().join("src/evidence/mqtt/delivery.gewy"),
        &rules,
    )
    .unwrap();
    mqtt().unwrap();
    fs::write(&rules, "template :wrong").unwrap();
    assert!(
        mqtt()
            .unwrap_err()
            .contains("src/evidence/mqtt/delivery.gewy")
    );

    let err = check(&root, None).unwrap_err();
    assert!(err.contains("missing module"), "{err}");
    fs::create_dir_all(root.join("src/main/evidence_cli")).unwrap();
    for reader in READERS {
        fs::write(
            root.join("src/main/evidence_cli")
                .join(format!("{reader}.rs")),
            "",
        )
        .unwrap();
    }
    for policy in policy_build::POLICIES {
        let dest = root.join(policy.path);
        fs::create_dir_all(dest.parent().unwrap()).unwrap();
        for file in ["lib.rs", "policy.rs", "Cargo.toml"] {
            fs::write(dest.with_file_name(file), "").unwrap();
        }
        fs::copy(repo_root().unwrap().join(policy.path), dest).unwrap();
    }
    for required in ["Cargo.toml", "lib.rs", "policy.rs"] {
        let manifest = dir.join(required);
        fs::remove_file(&manifest).unwrap();
        let err = test_spec(&root, None).unwrap_err();
        assert!(
            err.contains("missing module") && err.contains(required),
            "{err}"
        );
        fs::write(&manifest, "").unwrap();
    }
    let extra = root.join("src/evidence/unlisted");
    fs::create_dir(&extra).unwrap();
    fs::write(extra.join("Cargo.toml"), "").unwrap();
    test_spec(&root, Some("mqtt")).unwrap();
    let err = check(&root, None).unwrap_err();
    assert!(
        err.contains("unregistered host") && err.contains("unlisted"),
        "{err}"
    );
    fs::remove_file(extra.join("Cargo.toml")).unwrap();
    fs::write(dir.join("unreviewed.gewy"), "not a template").unwrap();
    mqtt().unwrap();
    for p in policy_build::POLICIES {
        p.compile(&root).unwrap();
    }
    let err = check(&root, None).unwrap_err();
    assert!(
        err.contains("unregistered policy") && err.contains("unreviewed.gewy"),
        "{err}"
    );
    fs::remove_file(dir.join("unreviewed.gewy")).unwrap();
    fs::write(root.join("src/evidence/shared.rs"), "").unwrap();
    check(&root, None).unwrap();
    fs::write(root.join("src/main/evidence_cli/shared.rs"), "").unwrap();
    let err = check(&root, None).unwrap_err();
    assert!(
        err.contains("unregistered reader") && err.contains("shared"),
        "{err}"
    );
    assert!(!root.join("target").exists());
    fs::remove_dir_all(root).unwrap();
}
