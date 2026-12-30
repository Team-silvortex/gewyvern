//! Backpressure on analysis, not a stop of the entire collector process.
use super::*;

#[test]
#[ignore = "requires an isolated Linux cgroup, eBPF privileges and the local recovery fixture"]
fn continuous_cli_bounds_in_flight_publication_and_drains_on_stop() {
    assert_eq!(unsafe { libc::geteuid() }, 0);
    let engine = std::env::var("GEWY_SERVICE_PRESSURE_ENGINE").expect("compiled recovery fixture");
    assert!(Path::new(&engine).is_absolute());
    let out = PathBuf::from(std::env::var_os("GEWY_SERVICE_PRESSURE_OUT").expect("new directory"));
    let product = CaptureProduct::prepare_service(&out);
    let path = Path::new("/sys/fs/cgroup").join(format!(
        "gewyvern-production-test-pipeline-{}",
        std::process::id()
    ));
    fs::create_dir(&path).unwrap();
    let scope = Scope(path);
    let peers = peers();
    let mut cases = Vec::new();
    for case in [
        "resume",
        "stop",
        "write_failure",
        "read_first",
        "stop_pending",
    ] {
        let dir = out.join(case);
        let prefix = if matches!(case, "read_first" | "stop_pending") {
            64
        } else {
            0
        };
        let stop_pending = !matches!(case, "resume" | "read_first");
        let mut collector = product.start_entry(
            &scope,
            peers.port,
            &dir,
            "dns",
            "udp",
            &[
                "--serve",
                "--capture-window-ms",
                if prefix > 0 { "3000" } else { "200" },
                "--capture-ring-kib",
                "256",
                "--capture-max-facts",
                "4096",
                "--external-engine-bin",
                &engine,
            ],
        );
        ready(&mut collector, &dir);
        let initial = snapshot(&dir);
        if prefix > 0 {
            let mut first = worker(&scope, &peers, 16, 1, &dir);
            assert!(wait(&mut first, 3).success());
        }
        let deadline = Instant::now() + Duration::from_secs(5);
        while !dir.join("blocked").exists() {
            assert!(collector.0.try_wait().unwrap().is_none());
            assert!(
                Instant::now() < deadline,
                "first analysis never reached the gate"
            );
            thread::sleep(Duration::from_millis(5));
        }
        assert!(!attachments(&scope).is_empty());
        // Empty cases span at least five cuts. With a nonempty first cut,
        // leave time to read the committed files before the next cut.
        let start = Instant::now();
        let mut load = paced_worker(&scope, &peers, 2000, 0, 500_000, &dir);
        assert!(wait(&mut load, 3).success());
        let blocked_ms = start.elapsed().as_millis();
        assert!(blocked_ms >= 1000);
        assert_eq!(snapshot(&dir), initial);
        assert!(!dir.join("export.json").exists());
        let mut detach_ms = None;
        if stop_pending {
            let stopping = Instant::now();
            signal(&collector, libc::SIGTERM);
            loop {
                let detached = attachments(&scope).is_empty();
                let elapsed = stopping.elapsed();
                assert!(elapsed < Duration::from_secs(1), "late detach: {elapsed:?}");
                if detached {
                    detach_ms = Some(elapsed.as_millis());
                    break;
                }
                thread::sleep(Duration::from_millis(10));
            }
            // Detachment is not a hand-off: the blocked writer still owns its run.
            assert_scope_busy(&product, &scope, &peers, &dir.join("contender"));
            assert!(collector.0.try_wait().unwrap().is_none());
            assert_eq!(snapshot(&dir), initial, "premature terminal status");
        }
        if case == "write_failure" {
            fs::create_dir(dir.join("export.json")).unwrap();
        }
        fs::write(dir.join("resume"), b"").unwrap();
        // A cached analysis can serve two distinct exports. Inspect actual
        // publications, never infer their number from helper invocations.
        let first = if case == "read_first" {
            let cut = service_pressure::settled(&dir, prefix);
            let before = dns_service_export(&dir, &cut);
            assert_eq!(cut.run_id, initial.run_id);
            assert!(!cut.incomplete && !cut.final_accounted);
            assert_eq!(cut.retained, prefix);
            verify_ids(&before, 1, prefix);
            signal(&collector, libc::SIGTERM);
            Some(cut)
        } else {
            None
        };
        let mut extra = 0;
        if case == "resume" {
            let drained = service_pressure::settled(&dir, 8000);
            assert_eq!(drained.retained, 4096);
            assert_eq!(drained.userspace_dropped, 3904);
            let mut control = worker(&scope, &peers, 1000, 1, &dir);
            assert!(wait(&mut control, 5).success());
            extra = 4000;
            service_pressure::settled(&dir, 8000 + extra);
            signal(&collector, libc::SIGTERM);
        }
        let exit = wait(&mut collector, 10).code().unwrap();
        assert!(dir.join("resumed").exists(), "analysis gate timed out");
        let s = snapshot(&dir);
        assert_eq!(s.run_id, initial.run_id);
        assert_eq!(s.kernel.matched, prefix + 8000 + extra);
        assert_eq!(s.kernel.ring_dropped, 0);
        assert_eq!(s.retained, prefix + 4096 + extra);
        assert_eq!(s.userspace_dropped, 3904);
        assert!(s.incomplete && s.final_accounted && s.reconciles());
        if case == "write_failure" {
            assert_eq!(exit, 1);
            assert_eq!(s.state, CaptureState::Failed);
            let error: Value =
                serde_json::from_slice(&fs::read(dir.join("stderr.log")).unwrap()).unwrap();
            assert_eq!(error["error"]["code"], "output_write_failed");
            assert_eq!(error["error"]["exit_code"], exit);
        } else {
            assert_eq!(exit, 3);
            assert_eq!(s.state, CaptureState::Stopped);
            let final_window = dns_service_export(&dir, &s);
            if case == "stop" || prefix > 0 {
                verify_ids(&final_window, prefix + 1, 4096);
            }
        }
        detached(&scope);
        let mut evidence = json!({
            "case":case,"blocked_load_ms":blocked_ms,"snapshot":s,"exit_code":exit
        });
        if let Some(elapsed) = detach_ms {
            evidence["detach_observed_ms"] = json!(elapsed);
            evidence["contender_after_detach"] = json!("capture_scope_busy");
        }
        if prefix > 0 {
            evidence["handoff"] = json!({
                "running_cut_observed":first,
                "terminal_ids_inclusive":[prefix + 1, prefix + 4096],
                "terminal_facts":4096,
                "stopped_before_release":stop_pending,
            });
        }
        if case == "write_failure" {
            fs::remove_dir(dir.join("export.json")).unwrap();
            fs::rename(dir.join("stderr.log"), dir.join("failed.stderr.log")).unwrap();
            let mut next = product.spawn_entry(
                &scope,
                peers.port,
                &dir,
                "dns",
                "udp",
                &["--serve", "--capture-window-ms", "200"],
            );
            let fresh = ready_after(&mut next, &dir, Some(&s.run_id));
            assert_eq!(fresh.kernel.matched, 0);
            assert!(!fresh.incomplete && !fresh.final_accounted);
            let mut control = worker(&scope, &peers, 16, 1, &dir);
            assert!(wait(&mut control, 5).success());
            let running = service_pressure::settled(&dir, 64);
            assert_eq!(running.run_id, fresh.run_id);
            signal(&next, libc::SIGTERM);
            let restart_exit = wait(&mut next, 10).code().unwrap();
            assert_eq!(restart_exit, 0);
            let recovered = snapshot(&dir);
            assert_eq!(recovered.run_id, fresh.run_id);
            assert_eq!(recovered.state, CaptureState::Stopped);
            assert_eq!(recovered.retained, 64);
            assert!(recovered.final_accounted && recovered.reconciles() && !recovered.incomplete);
            dns_service_export(&dir, &recovered);
            detached(&scope);
            evidence["same_path_restart_exit_code"] = json!(restart_exit);
            evidence["same_path_restart"] = json!(recovered);
        }
        cases.push(evidence);
    }
    product.verify_installed();
    fs::write(
        out.join("summary.json"),
        serde_json::to_vec_pretty(&cases).unwrap(),
    )
    .unwrap();
}

fn verify_ids(window: &ExportBundle, start: u64, count: u64) {
    // The export orders by timestamp; receive order may differ across CPUs.
    let mut ids: Vec<_> = window.facts.iter().map(|fact| fact.id.0).collect();
    ids.sort_unstable();
    assert!(
        ids.into_iter().eq(start..start + count),
        "missing or repeated fact ID"
    );
}
