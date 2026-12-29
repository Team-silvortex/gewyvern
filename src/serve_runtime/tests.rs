use super::*;
use crate::external_analysis::{set_external_analysis_config, test_guard};
use crate::report_runtime::{findings_json, scan_report_json, summary_json, summary_line};
use silvortex_bounded_io::atomic_write_bounded_private_file;
use std::borrow::Cow;
use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

#[test]
fn selected_output_matches_the_api_and_does_not_rebuild_cached_views() {
    let _guard = test_guard();
    set_external_analysis_config(None);
    let name = "scan:http:request";
    let binding =
        gewyvern::dsl::compile_file(&crate::tests::dsl_fixture_path("http_request_path.gewy"))
            .unwrap();
    let export = crate::run_binding_demo(binding);
    let analysis = analysis_snapshot(&export);
    let surface = protocol_surface_for_target(name).unwrap();
    let view = TargetView {
        name,
        export: &export,
        analysis: &analysis,
        surface: Some(&surface),
    };
    let target = view.api_target();
    let cases: &[(&[&str], String)] = &[
        (&[], summary_line(name, &export)),
        (&["--json"], export.to_json()),
        (&["--json", "--summary-only"], summary_json(name, &export)),
        (&["--findings"], findings_text(name, &export)),
        (&["--findings", "--json"], findings_json(name, &export)),
        (
            &["--report-format", "json"],
            crate::single_target_report_json_with_analysis(name, &export, &analysis),
        ),
        (
            &["--report-format", "html", "--json"],
            crate::single_target_report_html_with_analysis(name, &export, &analysis),
        ),
    ];
    for (flags, expected) in cases {
        let cli = Cli::from_args(
            ["--demo", "tcp"]
                .into_iter()
                .chain(flags.iter().copied())
                .map(str::to_owned),
        )
        .unwrap();
        let cached = view.output(&cli, Some(&target));
        assert_eq!(cached, expected.as_str(), "{flags:?}");
        assert_eq!(view.output(&cli, None), cached, "{flags:?}");
        // Text findings are the sole CLI-only body.
        assert_eq!(
            matches!(cached, Cow::Borrowed(_)),
            !cli.findings || cli.json
        );
    }
}

#[test]
fn raw_bundle_skips_display_lookup_but_still_checkpoints_after_output() {
    let _guard = test_guard();
    set_external_analysis_config(None);
    let root = std::env::temp_dir().join(format!(
        "gewyvern-raw-checkpoint-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&root).unwrap();
    let path = root.join("export.json");
    let cli = Cli::from_args(
        ["--demo", "tcp", "--json", "--out", path.to_str().unwrap()].map(str::to_owned),
    )
    .unwrap();
    let binding =
        gewyvern::dsl::compile_file(&crate::tests::dsl_fixture_path("http_request_path.gewy"))
            .unwrap();
    let export = crate::run_binding_demo(binding);
    let calls = std::cell::Cell::new(0);
    let checkpoint = || {
        calls.set(calls.get() + 1);
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            format!("{}\n", export.to_json())
        );
        Err(MachineError::new(
            "capture_status_write_failed",
            ErrorCategory::Io,
            "failed",
            true,
            1,
        ))
    };
    let emit = || {
        emit_rendered_with_checkpoint(
            &cli,
            || -> &'static str { panic!("unexpected display name lookup") },
            &export,
            false,
            None,
            CaptureCommit {
                checkpoint: Some(&checkpoint),
                ..Default::default()
            },
            |_| panic!("no API persistence"),
        )
    };
    assert_eq!(emit().unwrap_err().code, "capture_status_write_failed");
    fs::remove_file(&path).unwrap();
    fs::create_dir(&path).unwrap();
    assert_eq!(emit().unwrap_err().code, "output_write_failed");
    assert_eq!(calls.get(), 1, "failed writes cannot advance status");
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn successive_socket_batches_match_independent_reports() {
    let _guard = test_guard();
    set_external_analysis_config(None);
    let root = std::env::temp_dir().join(format!(
        "gewyvern-batches-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos(),
    ));
    fs::create_dir(&root).unwrap();
    let path = root.join("reports.jsonl");
    let cli = Cli::from_args(
        ["--scan-all", "--json", "--out", path.to_str().unwrap()].map(str::to_owned),
    )
    .unwrap();
    let targets: Vec<_> = crate::scan_targets_for_cli(&cli)
        .unwrap()
        .into_iter()
        .filter(|t| {
            matches!(
                (t.protocol.as_str(), t.entry.as_str()),
                ("dns", "udp") | ("http", "request")
            )
        })
        .collect();
    assert_eq!(targets.len(), 2);
    let mut expected = Vec::new();
    for source in &targets {
        let facts = crate::run_binding_demo(source.binding().unwrap()).facts;
        emit_socket_batch(&cli, &targets, &facts, None).unwrap();
        let outputs = targets
            .iter()
            .map(|target| {
                let export = run_binding_session(
                    target.binding().unwrap(),
                    &facts,
                    &RuntimeExportContext::discover(),
                )
                .unwrap();
                (target.label(), annotate_export_trust(export, &cli))
            })
            .collect::<Vec<_>>();
        expected.push(scan_report_json(&outputs));
    }
    let actual = fs::read_to_string(&path).unwrap();
    fs::remove_dir_all(&root).unwrap();
    assert_ne!(expected[0], expected[1]);
    assert_eq!(actual.lines().collect::<Vec<_>>(), expected);
}

#[test]
fn append_output_does_not_read_or_rewrite_existing_bytes() {
    let root = std::env::temp_dir().join(format!(
        "gewyvern-render-append-{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock must follow the epoch")
            .as_nanos()
    ));
    fs::create_dir_all(&root).expect("test output directory must be created");
    let path = root.join("report.log");
    atomic_write_bounded_private_file(&path, &[0xff, b'\n'], MAX_RENDERED_OUTPUT_BYTES)
        .expect("non-UTF-8 prefix must be written");
    let cli = Cli::from_args(["--out".to_string(), path.to_string_lossy().into_owned()])
        .expect("test CLI must parse");

    write_rendered_output(&cli, "next", true).expect("append must succeed");

    assert_eq!(
        fs::read(&path).expect("appended output must be readable"),
        [0xff, b'\n', b'n', b'e', b'x', b't', b'\n']
    );
    fs::remove_dir_all(root).expect("test output directory must be removed");
}

#[cfg(unix)]
#[test]
fn append_output_rejects_symlinks_without_touching_their_targets() {
    use std::os::unix::fs::symlink;

    let root = std::env::temp_dir().join(format!(
        "gewyvern-render-append-symlink-{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock must follow the epoch")
            .as_nanos()
    ));
    fs::create_dir_all(&root).expect("test output directory must be created");
    let outside = root.join("outside.log");
    let path = root.join("report.log");
    fs::write(&outside, b"outside").expect("outside file must be written");
    symlink(&outside, &path).expect("output symlink must be created");
    let cli = Cli::from_args(["--out".to_string(), path.to_string_lossy().into_owned()])
        .expect("test CLI must parse");

    let error = write_rendered_output(&cli, "next", true).unwrap_err();

    assert_eq!(error.code, "output_append_failed");
    assert_eq!(fs::read(&outside).unwrap(), b"outside");
    assert!(
        fs::symlink_metadata(&path)
            .unwrap()
            .file_type()
            .is_symlink()
    );
    fs::remove_dir_all(root).expect("test output directory must be removed");
}
