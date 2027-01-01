mod review {
    use super::*;
    use serde_json::{Value, json};

    // Additional diagnostics are allowed, but a missing field is not an explicit null.
    fn assert_fields(actual: &Value, expected: &Value, path: &str) {
        if let Some(fields) = expected.as_object() {
            for (key, value) in fields {
                let child = actual
                    .get(key)
                    .unwrap_or_else(|| panic!("missing {path}.{key}"));
                assert_fields(child, value, &format!("{path}.{key}"));
            }
        } else {
            assert_eq!(actual, expected, "{path}");
        }
    }

    fn coverage(report: &Value, protocol: &str) -> Value {
        if protocol == "dns" {
            let udp = &report["udp"];
            let tcp = &report["tcp"];
            let window = (!udp.is_null()).then(|| {
                json!({
                    "matched_pairs": udp["matched_pairs"],
                    "query_only": udp["gaps"]["query_only"],
                    "response_only": udp["gaps"]["response_only"],
                    "ambiguous_id": udp["gaps"]["ambiguous_id"],
                    "question_mismatch": udp["gaps"]["question_mismatch"],
                    "incomplete": udp["incomplete"],
                    "same_metadata": report["status_check"]["same_metadata"],
                    "client_timeouts": report["client_context"]["client_timeouts"],
                    "client_retransmissions": report["client_context"]["client_retransmissions"],
                })
            });
            return json!({
                "source": "dns", "udp": window,
                "tcp_candidates": tcp["candidate_pairs"], "tcp_incomplete": tcp["incomplete"],
            });
        }

        // Connection gaps belong to the outer diagnosis, capture state to its transport.
        let mut capture = report;
        while let Some(transport) = capture.get("transport") {
            capture = transport;
        }
        let comparable = match protocol {
            "http" | "redis" => report.get("timing_summary").is_some(),
            "smtp" => true,
            _ => report.get("exchange_summary").is_some(),
        };
        json!({
            "source": "connections", "connections": report["connections"].as_u64().unwrap(),
            "gap_connections": report["gap_connection_indexes"].as_array().unwrap().len(),
            "incomplete": capture["incomplete"], "comparable": comparable,
        })
    }

    fn secondary_fields(protocol: &str) -> (&'static str, &'static str) {
        match protocol {
            "otlp" => ("rejected_exports", "export_rejection_check"),
            "kafka" => ("acknowledged_batches", "batch_ack_check"),
            "amqp" => ("settled_deliveries", "delivery_settlement_check"),
            "nats" => ("received_replies", "reply_receipt_check"),
            "smtp" => ("accepted_messages", "message_acceptance_check"),
            _ => panic!("no secondary count for {protocol}"),
        }
    }

    fn fixture(protocol: &str, sample: &str) -> Vec<u8> {
        if (protocol, sample) == ("nats", "empty") {
            return br#"{"schema_version":1,"kind":"nats_core_exchange_trace","connections":[]}"#
                .to_vec();
        }
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("docs/fixtures");
        fs::read(root.join(format!("{protocol}-evidence-{sample}-synthetic.json"))).unwrap()
    }

    fn parity(
        sandbox: &Sandbox,
        protocol: &str,
        sources: &[(&str, &str)],
        evidence: &str,
        completed: Option<(u64, u64)>,
        secondary: Option<(u64, u64)>,
    ) {
        let mut args = Vec::new();
        let mut originals = Vec::new();
        for &(flag, sample) in sources {
            let bytes = fixture(protocol, sample);
            let name = format!("private-{sample}.json");
            let path = sandbox.path(&name);
            fs::write(&path, &bytes).unwrap();
            originals.push((path, bytes));
            args.extend([flag.to_owned(), name]);
        }
        if let Some((client, _)) = completed {
            args.extend(["--client-completed".to_owned(), client.to_string()]);
        }
        if let Some((client, _)) = secondary {
            let (unit, _) = secondary_fields(protocol);
            args.extend([
                format!("--client-{}", unit.replace('_', "-")),
                client.to_string(),
            ]);
        }
        if sources.contains(&("--udp", "repeats")) {
            args.extend(
                ["--client-timeouts", "0", "--client-retransmissions", "3"].map(String::from),
            );
        }
        let case = format!("{protocol} {args:?}");
        let run = |format: &str| {
            let out = sandbox
                .gewyvern_command()
                .current_dir(&sandbox.root)
                .args(["evidence", protocol])
                .args(&args)
                .arg(format)
                .output()
                .unwrap();
            assert!(out.stderr.is_empty(), "{case} {format}: {out:?}");
            out
        };
        let ordinary = run("--json");
        let report: Value = serde_json::from_slice(&ordinary.stdout).unwrap();
        let compact = run("--review-json");
        assert_eq!(compact.status.code(), ordinary.status.code(), "{case}");
        assert!(compact.stdout.len() <= 4096, "oversized review: {case}");
        let review: Value = serde_json::from_slice(&compact.stdout).unwrap();
        let mismatch = [completed, secondary]
            .into_iter()
            .flatten()
            .any(|(c, o)| c != o);
        let assessment = if mismatch { "gaps" } else { evidence };
        let exit = if assessment == "observed" { 0 } else { 3 };
        assert_eq!(ordinary.status.code(), Some(exit), "{case}");
        assert_eq!(report["kind"], format!("{protocol}_evidence"), "{case}");
        assert_eq!(report["schema_version"], 1, "{case}");
        assert_eq!(report["assessment"], assessment, "{case}");
        assert_eq!(
            report.get("completion_check").is_some(),
            completed.is_some(),
            "{case}"
        );
        let completion = completed.map(|(client, observed)| {
            let check = &report["completion_check"];
            assert_eq!(check["client_completed"], client, "{case}");
            assert_eq!(check["observed_completed"], observed, "{case}");
            json!({"client": client, "observed": observed})
        });
        let extra = secondary.map(|(client, observed)| {
            let (unit, key) = secondary_fields(protocol);
            let check = &report[key];
            assert_eq!(check[format!("client_{unit}")], client, "{case}");
            assert_eq!(check[format!("observed_{unit}")], observed, "{case}");
            json!({"unit": unit, "client": client, "observed": observed})
        });
        let expected = json!({
            "schema_version": 1, "kind": "protocol_review", "protocol": protocol,
            "assessment": report["assessment"], "evidence": evidence,
            "completion": completion, "secondary": extra, "coverage": coverage(&report, protocol),
        });
        assert_fields(&review, &expected, &case);
        // A review must leave the original report and its input untouched.
        let after = run("--json");
        assert_eq!(after.status, ordinary.status, "{case}");
        assert_eq!(
            serde_json::from_slice::<Value>(&after.stdout).unwrap(),
            report,
            "{case}"
        );
        for (path, bytes) in originals {
            assert_eq!(fs::read(path).unwrap(), bytes, "{case}");
        }
        assert_runtime_roots_absent(sandbox);
        assert_compact(&review, &case);
    }

    fn assert_compact(review: &Value, case: &str) {
        let text = review.to_string();
        for hidden in [
            "private-",
            "socket_cookie",
            "local_port",
            "cgroup",
            "scope_sha256",
            "\"run_id\":",
            "payload_bytes",
            "large.fallback.test",
            "\"observations\"",
            "\"examples\"",
            "\"gap_connection_indexes\"",
            "\"exchange_summary\"",
            "\"timing_summary\"",
        ] {
            assert!(!text.contains(hidden), "{case}: leaked {hidden}");
        }
    }

    #[test]
    fn review_matches_saved_connection_reports_and_all_five_secondary_units() {
        let sandbox = Sandbox::new("review-reports");
        for (protocol, sample, count, extra, evidence) in [
            ("http", "timing", 4, None, "observed"),
            ("http2", "ordered", 2, None, "observed"),
            ("grpc", "status", 3, None, "observed"),
            ("otlp", "grpc", 5, Some(2), "observed"),
            ("redis", "timing", 8, None, "gaps"),
            ("postgres", "pending", 1, None, "gaps"),
            ("mysql", "recovery", 11, None, "observed"),
            ("memcached", "pipeline", 8, None, "observed"),
            ("mqtt", "resume", 2, None, "observed"),
            ("kafka", "retry", 4, Some(1), "observed"),
            ("amqp", "channels", 6, Some(3), "observed"),
            ("nats", "requests", 3, Some(3), "observed"),
            ("smtp", "recovery", 3, Some(1), "observed"),
        ] {
            parity(
                &sandbox,
                protocol,
                &[("--report", sample)],
                evidence,
                Some((count, count)),
                extra.map(|n| (n, n)),
            );
        }
    }

    #[test]
    fn review_separates_numeric_differences_from_missing_evidence() {
        let sandbox = Sandbox::new("review-boundaries");
        let report = |name, sample, evidence, counts, extra| {
            parity(
                &sandbox,
                name,
                &[("--report", sample)],
                evidence,
                counts,
                extra,
            );
        };
        report("http", "timing", "observed", Some((u64::MAX, 4)), None);
        report("http", "prefix", "observed", None, None);
        report("redis", "timing", "observed", None, None);
        report("redis", "timing", "gaps", Some((7, 8)), None);
        report("smtp", "backend-gaps", "gaps", Some((1, 1)), None);
        report("kafka", "retry", "observed", None, Some((0, 1)));
        report("amqp", "channels", "observed", Some((8, 6)), Some((1, 3)));
        for client in [0, 1] {
            report(
                "nats",
                "empty",
                "no_observations",
                Some((client, 0)),
                Some((0, 0)),
            );
        }
    }

    #[test]
    fn review_keeps_udp_context_status_and_tcp_candidates_separate() {
        let sandbox = Sandbox::new("review-dns");
        let both = &[("--udp", "udp"), ("--tcp", "tcp")];
        let restart = &[("--udp", "udp"), ("--status", "status-restart")];
        parity(&sandbox, "dns", both, "observed", Some((3, 1)), None);
        parity(&sandbox, "dns", &[("--tcp", "tcp")], "observed", None, None);
        parity(
            &sandbox,
            "dns",
            &[("--udp", "repeats")],
            "gaps",
            Some((1, 1)),
            None,
        );
        parity(&sandbox, "dns", restart, "gaps", Some((1, 1)), None);
    }

    #[test]
    fn review_rejects_unknown_repeated_and_conflicting_flags_before_io() {
        let sandbox = Sandbox::new("review-options");
        for (protocol, source) in [("http", "--report"), ("dns", "--udp")] {
            for flags in [
                &["--review-json", "--private-unknown"][..],
                &["--review-json", "--review-json"],
                &["--review-json", "--json"],
                &["--json", "--review-json"],
                &[
                    "--client-completed",
                    "1",
                    "--review-json",
                    "--client-completed",
                    "1",
                ],
            ] {
                let out = sandbox
                    .gewyvern_command()
                    .current_dir(&sandbox.root)
                    .args(["evidence", protocol, source, "private-missing"])
                    .args(flags)
                    .output()
                    .unwrap();
                assert_eq!(out.status.code(), Some(2), "{protocol} {flags:?}");
                assert!(out.stdout.is_empty());
                assert_machine_error(
                    &out,
                    &format!("evidence_{protocol}_options_invalid"),
                    "input",
                    false,
                    2,
                );
                assert!(!String::from_utf8_lossy(&out.stderr).contains("private"));
            }
        }
        assert_runtime_roots_absent(&sandbox);
    }

    fn stdio_command(sandbox: &Sandbox) -> Command {
        let mut command = sandbox.gewyvern_command();
        command
            .current_dir(&sandbox.root)
            .args(["evidence", "review-stdio-v1"]);
        command
    }

    fn stdio(sandbox: &Sandbox, request: &[u8]) -> Output {
        use std::io::Write;
        use std::process::Stdio;

        let mut child = stdio_command(sandbox)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(request).unwrap();
        child.wait_with_output().unwrap()
    }

    #[track_caller]
    fn stdio_review(out: &Output, exit: i32) -> Value {
        assert_eq!(out.status.code(), Some(exit), "{out:?}");
        assert!(out.stderr.is_empty());
        assert!(out.stdout.len() <= 4096);
        let review: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(review["kind"], "protocol_review");
        assert_eq!(review["schema_version"], 1);
        assert_compact(&review, "review-stdio-v1");
        review
    }

    #[track_caller]
    fn stdio_error(out: &Output, code: &str, category: &str) {
        assert_eq!(out.status.code(), Some(2), "{out:?}");
        assert!(out.stdout.is_empty());
        assert_machine_error(out, code, category, false, 2);
        assert!(!String::from_utf8_lossy(&out.stderr).contains("private-"));
    }

    const INVALID_REQUEST: &str = "evidence_review_options_invalid";

    #[test]
    fn review_distinguishes_missing_association_from_malformed_input() {
        let sandbox = Sandbox::new("review-no-counts");
        for (protocol, sample, flag) in [
            ("http", "prefix", "--client-completed"),
            ("nats", "backend", "--client-received-replies"),
        ] {
            fs::write(sandbox.path("private-report"), fixture(protocol, sample)).unwrap();
            let request = [protocol, "--report", "private-report", flag, "1"];
            stdio_error(
                &stdio(&sandbox, &serde_json::to_vec(&request).unwrap()),
                "evidence_review_comparison_unavailable",
                "input",
            );
        }
        assert_runtime_roots_absent(&sandbox);
    }

    #[test]
    fn review_stdio_limits_the_whole_utf8_request_in_bytes() {
        let sandbox = Sandbox::new("review-stdio-limit");
        let name = "private-\u{6587} sample.json";
        let bytes = fixture("dns", "udp");
        fs::write(sandbox.path(name), &bytes).unwrap();
        let mut request =
            serde_json::to_vec(&["dns", "--udp", name, "--client-completed", "1"]).unwrap();
        request.resize(16 * 1024, b' ');
        let review = stdio_review(&stdio(&sandbox, &request), 0);
        assert_eq!(review["protocol"], "dns");
        assert_eq!(review["assessment"], "observed");
        assert_eq!(review["completion"], json!({"client": 1, "observed": 1}));
        assert_eq!(review["coverage"]["udp"]["matched_pairs"], 1);

        // Still one valid JSON array, but accepting a truncated prefix would dispatch it.
        request.push(b' ');
        stdio_error(&stdio(&sandbox, &request), INVALID_REQUEST, "input");
        assert_eq!(fs::read(sandbox.path(name)).unwrap(), bytes);
        assert_runtime_roots_absent(&sandbox);
    }

    #[test]
    fn review_stdio_forwards_reader_counts_and_returns_only_the_gap_review() {
        let sandbox = Sandbox::new("review-stdio-gap");
        fs::write(sandbox.path("private-empty"), fixture("nats", "empty")).unwrap();
        let request = br#"["nats","--report","private-empty","--client-completed","0",
                           "--client-received-replies","18446744073709551615"]"#;
        let review = stdio_review(&stdio(&sandbox, request), 3);
        assert_eq!(review["protocol"], "nats");
        assert_eq!(review["assessment"], "gaps");
        assert_eq!(review["evidence"], "no_observations");
        assert_eq!(review["completion"], json!({"client": 0, "observed": 0}));
        assert_eq!(
            review["secondary"],
            json!({"unit": "received_replies", "client": u64::MAX, "observed": 0})
        );
        assert_runtime_roots_absent(&sandbox);
    }

    #[test]
    fn review_stdio_rejects_extra_argv_without_consuming_stdin() {
        use std::io::Seek;

        let sandbox = Sandbox::new("review-stdio-argv");
        let path = sandbox.path("private-request");
        fs::write(&path, br#"["dns","--udp","private-missing"]"#).unwrap();
        for arg in ["--help", "--json", "--review-json", "private-extra"] {
            // Cloned file handles share the offset, even after the child exits.
            let mut input = fs::File::open(&path).unwrap();
            let out = stdio_command(&sandbox)
                .arg(arg)
                .stdin(input.try_clone().unwrap())
                .output()
                .unwrap();
            stdio_error(&out, INVALID_REQUEST, "input");
            assert_eq!(input.stream_position().unwrap(), 0, "{arg}");
        }
        assert_runtime_roots_absent(&sandbox);
    }

    #[test]
    fn review_stdio_rejects_malformed_envelopes_other_modes_and_recursion() {
        let sandbox = Sandbox::new("review-stdio-envelope");
        for request in [
            &b""[..],
            b"[\"dns\",\"--udp\",\"private-\xff\"]",
            br#"["dns","--udp","private-missing""#,
            br#"["dns","--udp","private-missing"] []"#,
            br#"{"protocol":"dns","path":"private-missing"}"#,
            br#"[]"#,
            br#"["dns","--udp","private-missing","--client-completed",1]"#,
            br#"["help"]"#,
            br#"["--help"]"#,
            br#"["--version"]"#,
            br#"["http","--report","private-missing","--\u006ason"]"#,
            br#"["private-unknown","--report","private-missing"]"#,
            br#"["evidence","dns","--udp","private-missing"]"#,
            br#"["review-stdio-v1"]"#,
            br#"["review-stdio-v1","dns","--udp","private-missing"]"#,
        ] {
            stdio_error(&stdio(&sandbox, request), INVALID_REQUEST, "input");
        }
        for flag in ["-h", "--help", "--json", "--review-json"] {
            let request = serde_json::to_vec(&["dns", "--udp", "private-missing", flag]).unwrap();
            stdio_error(&stdio(&sandbox, &request), INVALID_REQUEST, "input");
        }
        assert_runtime_roots_absent(&sandbox);
    }

    #[test]
    fn review_stdio_validates_reader_options_before_opening_paths() {
        let sandbox = Sandbox::new("review-stdio-reader");
        // The same missing path produces an IO error only for a valid argument list.
        for (protocol, flag) in [("dns", "--udp"), ("http", "--report")] {
            let run = |tail: &[&str]| {
                let mut args = vec![protocol, flag, "private-missing"];
                args.extend_from_slice(tail);
                stdio(&sandbox, &serde_json::to_vec(&args).unwrap())
            };
            stdio_error(&run(&[]), &format!("evidence_{protocol}_read_failed"), "io");
            for tail in [
                &["--private-unknown"][..],
                &[flag, "private-other"],
                &["--client-completed", "-1"],
                &["--client-completed"],
            ] {
                stdio_error(
                    &run(tail),
                    &format!("evidence_{protocol}_options_invalid"),
                    "input",
                );
            }
        }
        let missing_udp = br#"["dns","--tcp","private-missing","--status","private-other"]"#;
        stdio_error(
            &stdio(&sandbox, missing_udp),
            "evidence_dns_options_invalid",
            "input",
        );
        fs::write(sandbox.path("private-bad"), b"private-not-a-report").unwrap();
        stdio_error(
            &stdio(&sandbox, br#"["http","--report","private-bad"]"#),
            "evidence_http_report_invalid",
            "input",
        );
        assert_runtime_roots_absent(&sandbox);
    }
}
