use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

struct Fixture(Child);

impl Drop for Fixture {
    fn drop(&mut self) {
        if matches!(self.0.try_wait(), Ok(None)) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

// The native view probes dispatch inside the UI process. Also exercise line
// framing, ID rotation and EOF from an independent, unprivileged caller.
fn desktop_stdio(visit: impl FnOnce(&mut dyn FnMut(Value, &str, &str) -> Value)) -> usize {
    let path = std::env::var_os("LESERPENT_AVALONIA_PATH").expect("set LESERPENT_AVALONIA_PATH");
    let mut app = Fixture(
        Command::new(path)
            .args(["--verify-desktop-lese", "--stdio"])
            .env_remove("OPENAI_API_KEY")
            .env_remove("LESERPENTD_PATH")
            .env_remove("LESERPENT_DAEMON_PATH")
            .env_remove("LESERPENT_IPC_TOKEN")
            .env_remove("LESERPENT_REMOTE_TOKEN")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );
    let mut input = app.0.stdin.take().unwrap();
    let output = app.0.stdout.take().unwrap();
    let (tx, rx) = mpsc::sync_channel(1);
    let reader = std::thread::spawn(move || {
        for line in BufReader::new(output).lines() {
            if tx.send(line.unwrap()).is_err() {
                break;
            }
        }
    });

    let mut seen = BTreeSet::new();
    let mut next = String::new();
    let mut step = |mut body: Value, expected: &str, action: &str| {
        if !body.is_null() {
            body["schema_version"] = json!(1);
            if body.get("request_id").is_none() {
                body["request_id"] = json!(next);
            }
            writeln!(input, "{body}").unwrap();
            input.flush().unwrap();
        }
        let line = rx
            .recv_timeout(Duration::from_secs(15))
            .expect("missing receipt");
        let receipt: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(receipt["schema_version"], 1);
        assert_eq!(receipt["status"], expected, "expected {action}");
        assert_eq!(receipt["action"], action);
        // An unknown field fails deserialization before a request ID is accepted.
        let echoed = if body.is_null() || body.get("confirmed").is_some() {
            ""
        } else {
            body["request_id"].as_str().unwrap()
        };
        assert_eq!(receipt["request_id"], echoed);
        next = receipt["next_request_id"].as_str().unwrap().to_owned();
        assert_eq!(next.len(), 32);
        assert!(
            next.bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        );
        assert!(seen.insert(next.clone()));
        receipt
    };
    visit(&mut step);
    drop(input);
    let limit = Instant::now() + Duration::from_secs(10);
    while app.0.try_wait().unwrap().is_none() {
        assert!(Instant::now() < limit, "desktop did not exit after EOF");
        std::thread::sleep(Duration::from_millis(30));
    }
    assert!(app.0.wait().unwrap().success());
    assert!(matches!(
        rx.recv_timeout(Duration::from_secs(2)),
        Err(mpsc::RecvTimeoutError::Disconnected)
    ));
    reader.join().unwrap();
    eprintln!(
        "desktop stdio: {} distinct receipts, EOF closed the verifier",
        seen.len()
    );
    seen.len()
}

#[test]
#[ignore = "requires LESERPENT_AVALONIA_PATH with a matching helper and a graphical desktop"]
fn desktop_stdio_isolated_review() {
    assert_eq!(desktop_stdio(review_frames), 27);
}

fn review_frames(step: &mut dyn FnMut(Value, &str, &str) -> Value) {
    let call = |text: &str| json!({"source": format!("fn main() = {text}")});
    let ready = step(Value::Null, "ready", "");
    assert_eq!(ready["window"], "hub");
    step(call("hub.refresh()"), "disabled", "hub-refresh");
    step(
        call("account.request_sign_in()"),
        "disabled",
        "account-sign-in",
    );
    step(call("hub.open_tutorial()"), "applied", "hub-open-tutorial");
    assert_eq!(
        step(call("tutorial.next()"), "applied", "tutorial-next")["step"],
        2
    );
    step(call("tutorial.close()"), "applied", "tutorial-close");
    let open = step(call("hub.open_review()"), "applied", "hub-open-review");
    assert_eq!(open["window"], "review");
    assert!(open["review"]["checkpoint"].is_null());
    assert!(open["review"]["sources"].is_null());
    assert_eq!(open["review"]["progress"]["can_cancel"], false);
    for (source, action) in [
        ("review.restart()", "review-restart"),
        ("review.request_save()", "review-save"),
        ("review.request_restore()", "review-restore"),
        ("review.request_forget()", "review-forget"),
        (r#"review.live(value: "on")"#, "review-live"),
        (
            r#"review.select_daemon(side: "A", value: "d0123456789abcdef0123456789abcdef")"#,
            "review-select-daemon",
        ),
        ("review.cancel()", "review-cancel"),
        ("review.cancel_run()", "review-cancel-run"),
        ("review.planner()", "review-planner"),
        ("review.request_approve()", "review-approve"),
        ("review.clear_previous()", "review-clear-previous"),
    ] {
        step(call(source), "disabled", action);
    }
    step(call(r#"review.live(value: "bad")"#), "invalid_argument", "");
    step(
        call(r#"review.select_instance(side: "B", value: "B")"#),
        "invalid_argument",
        "",
    );
    step(json!({"observe": true, "start_only": true}), "invalid", "");
    step(
        json!({"source": "fn main() = review.run()", "start_only": false}),
        "invalid",
        "",
    );
    for source in [
        "review.request_generate()",
        "review.compare_verify()",
        "review.request_forget()",
    ] {
        let mut request = call(source);
        request["start_only"] = json!(true);
        step(request, "invalid_argument", "");
    }
    let mut run = call("review.run()");
    run["start_only"] = json!(true);
    let response = step(run, "disabled", "review-run");
    assert!(response["review"]["progress"]["visit"].is_null());
    let observed = step(json!({"observe": true}), "observed", "");
    assert_eq!(observed["review"], open["review"]);
}

#[test]
#[ignore = "requires LESERPENT_AVALONIA_PATH, both Lese helpers and a graphical desktop"]
fn desktop_stdio_isolated_product() {
    assert_eq!(desktop_stdio(product_frames), 28);
}

fn product_frames(exchange: &mut dyn FnMut(Value, &str, &str) -> Value) {
    fn row(frame: &Value) -> &str {
        frame["product"]["rows"][0].as_str().expect("product row")
    }

    let observe = || json!({"profile": "product", "observe": true});
    let call = |text: &str| json!({"profile": "product", "source": format!("fn main() = {text}")});
    let mut handles = BTreeSet::new();
    let mut destination = None;
    let mut step = |body: Value, status: &str, action: &str| {
        let reply = exchange(body, status, action);
        // Check decoded values: escaping must not disguise a name or source.
        let wire = reply.to_string().to_ascii_lowercase();
        for forbidden in [
            ".example",
            "://",
            ":9443",
            "sample green",
            "sample blue",
            "runtime-green",
            "runtime-blue",
            "verification runtime",
            "runtime_triage",
            "orun-",
            "sample-",
            "recorded",
            "command_id",
            "fn main",
            "runtime.refresh(",
            "approval_note",
            r#""name":"#,
            r#""address":"#,
            r#""endpoint":"#,
            r#""source":"#,
        ] {
            assert!(!wire.contains(forbidden), "unexpected desktop disclosure");
        }
        if action == "hub-open-daemon" {
            destination = Some(reply["destination"].clone());
        }
        if let Some(target) = &destination {
            assert_eq!(reply["window"], "blocked");
            assert_eq!(&reply["destination"], target);
            assert_eq!(reply["cards"], json!([]));
        } else {
            assert_eq!(reply["window"], "hub");
            assert!(reply["destination"].is_null());
            assert!(reply["product"].is_null());
        }
        if action.is_empty() || action == "hub-open-daemon" {
            assert!(reply["product_result"].is_null());
        } else {
            assert_eq!(reply["product_result"]["status"], status);
        }
        if let Some(view) = reply.get("product") {
            assert_eq!(view["sample"], true);
            assert_eq!(view["truncated"], false);
            assert_eq!(view["rows"].as_array().unwrap().len(), 1);
            let handle = row(&reply);
            let id = handle.strip_prefix('r').expect("opaque row handle");
            assert_eq!(id.len(), 32);
            assert!(
                id.bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
            );
            assert!(handles.insert(handle.to_owned()), "product row reused");
            let actions = view["actions"].as_array().unwrap();
            assert_eq!(
                view["panel_enabled"],
                json!([actions.contains(&json!("runtime-unregister"))])
            );
            for read in [
                "health",
                "runtime-unregistration-receipt",
                "orchestra-history",
                "orchestra-plan-catalog",
                "leselang-export",
            ] {
                assert!(actions.iter().any(|v| v == read), "missing {read}");
            }
        }
        reply
    };

    step(Value::Null, "ready", "");
    step(observe(), "observed", "");
    let hub = step(call("authority.health()"), "disabled", "");
    // Use the current card, not a runtime row or the handle from a prior offer.
    let daemon = hub["cards"]
        .as_array()
        .unwrap()
        .iter()
        .find(|card| card["local"] == false)
        .expect("synthetic daemon card");
    let card = daemon["card"].as_str().unwrap();
    let opened = step(
        json!({"source": format!(r#"fn main() = hub.open_daemon(card: "{card}")"#)}),
        "applied",
        "hub-open-daemon",
    );
    assert_eq!(
        opened["destination"],
        json!({"target": card, "kind": "daemon", "state": "open"})
    );
    assert!(opened["product"].is_null());
    assert!(step(call("authority.health()"), "disabled", "")["product"].is_null());

    // Even with an outstanding product offer, a desktop frame cannot consume it.
    let first = step(observe(), "observed", "");
    assert_ne!(daemon["rows"][0], row(&first));
    let ordinary = step(
        json!({"source": "fn main() = authority.health()"}),
        "disabled",
        "",
    );
    assert!(ordinary["product"].is_null());
    assert!(step(call("authority.health()"), "disabled", "")["product"].is_null());
    step(observe(), "observed", "");
    let wrong = step(
        json!({"profile": "products", "observe": true}),
        "invalid",
        "",
    );
    assert!(wrong["product"].is_null());
    step(observe(), "observed", "");
    let mut forged = call("authority.health()");
    forged["confirmed"] = json!(true);
    assert!(step(forged, "invalid", "")["product"].is_null());
    step(observe(), "observed", "");
    step(
        call("authority.health(confirmed: true)"),
        "invalid_argument",
        "",
    );

    let old = step(observe(), "observed", "");
    let fresh = step(observe(), "observed", "");
    assert_ne!(row(&fresh), row(&old));
    for (id, call_name) in [
        ("runtime-unregister", "runtime.request_unregister"),
        ("rust-web-console", "orchestra.request_session"),
    ] {
        assert!(
            fresh["product"]["actions"]
                .as_array()
                .unwrap()
                .contains(&json!(id))
        );
        let rejected = step(
            call(&format!(r#"{call_name}(row: "{}")"#, row(&old))),
            "stale",
            id,
        );
        assert!(rejected["product_result"]["outcome"].is_null());
    }
    let rejected = step(
        call(&format!(r#"orchestra.history(row: "{}")"#, row(&old))),
        "stale",
        "orchestra-history",
    );
    assert!(rejected["product_result"]["outcome"].is_null());
    let mut expired = call("authority.health()");
    expired["request_id"] = old["next_request_id"].clone();
    assert!(step(expired, "stale", "")["product"].is_null());

    step(observe(), "observed", "");
    let health = step(call("authority.health()"), "applied", "health");
    let facts = &health["product_result"];
    assert_eq!(facts["outcome"], "ready");
    assert_eq!(facts["authority_owned"], true);
    assert!(
        facts["saturated"].is_null(),
        "missing queue is not an idle queue"
    );
    let mut current = health;
    for (command, outcome) in [("recorded", "present"), ("missing", "missing")] {
        current = step(
            call(&format!(
                r#"runtime.unregistration_receipt(command_id: "{command}")"#
            )),
            "applied",
            "runtime-unregistration-receipt",
        );
        assert_eq!(current["product_result"]["outcome"], outcome);
    }
    let history = step(
        call(&format!(r#"orchestra.history(row: "{}")"#, row(&current))),
        "applied",
        "orchestra-history",
    );
    assert_eq!(history["product_result"]["outcome"], "history");
    assert_eq!(history["product_result"]["count"], 1);
    assert_eq!(history["product_result"]["more"], false);
    for id in ["runtime-unregister", "rust-web-console"] {
        assert!(
            !history["product"]["actions"]
                .as_array()
                .unwrap()
                .contains(&json!(id)),
            "a separate Orchestra workspace must not inherit an instance request"
        );
    }
    let catalog = step(
        call(&format!(
            r#"orchestra.plan_catalog(row: "{}")"#,
            row(&history)
        )),
        "applied",
        "orchestra-plan-catalog",
    );
    assert_eq!(catalog["product_result"]["outcome"], "catalog");
    assert_eq!(catalog["product_result"]["count"], 1);

    // Leave the read-only preview open. No close/confirmation command is needed.
    let preview = step(
        call(&format!(
            r#"leselang.export_refresh(row: "{}")"#,
            row(&catalog)
        )),
        "applied",
        "leselang-export",
    );
    assert_eq!(preview["product_result"]["outcome"], "preview");
    assert!(preview["product_result"]["count"].as_u64().unwrap() > 0);
    assert!(preview["product"].is_null());
    assert!(step(observe(), "observed", "")["product"].is_null());
}
