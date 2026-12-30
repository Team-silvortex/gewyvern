use serde_json::{Value, json};
use std::io::Write;
use std::process::{Command, Stdio};

const ID: &str = "0123456789abcdef0123456789abcdef";
const CARD: &str = "cabcdef0123456789abcdef0123456789";
const ROW: &str = "rabcdef0123456789abcdef0123456789";
const PLAN: &str = "desktop-plan-v1";
const NEXT: &str = "fn main() = tutorial.next()";

fn submit(command: &str, input: &[u8]) -> Option<Value> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_leserpent-lese"))
        .arg(command)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input).unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.stderr.is_empty());
    match output.status.code() {
        Some(0) => Some(serde_json::from_slice(&output.stdout).unwrap()),
        Some(1) => {
            assert!(output.stdout.is_empty());
            None
        }
        code => panic!("unexpected {command} exit: {code:?}"),
    }
}

fn envelope(source: &str) -> Value {
    json!({"schema_version":1, "request_id":ID, "source":source})
}

fn expect(source: &str, status: &str, action: &str, value: &str) {
    let response = submit(PLAN, envelope(source).to_string().as_bytes()).unwrap();
    assert_eq!(
        response,
        json!({"schema_version":1, "request_id":ID, "status":status, "action":action, "value":value}),
        "{source}"
    );
}

fn expect_side(source: &str, action: &str, side: &str, value: &str) {
    let response = submit(PLAN, envelope(source).to_string().as_bytes()).unwrap();
    assert_eq!(
        response,
        json!({"schema_version":1, "request_id":ID, "status":"planned",
            "action":action, "side":side, "value":value}),
        "{source}"
    );
}

#[test]
fn desktop_catalog_and_all_vm_proposals_agree() {
    let catalog = submit("--desktop-catalog", b"").unwrap();
    assert_eq!(catalog["schema_version"], 1);
    assert_eq!(catalog["profile"], "leserpent.desktop");
    let limits = &catalog["limits"];
    assert_eq!(limits["requests"], 1);
    assert_eq!(limits["source_bytes"], 1024);
    assert_eq!(limits["card_prefix"], "c");
    assert_eq!(limits["row_prefix"], "r");
    assert_eq!(limits["handle_lower_hex_digits"], 32);
    assert_eq!(limits["rule_allowed_controls"], json!(["\t", "\n", "\r"]));
    assert_eq!(limits["review_sides"], json!(["A", "B"]));
    assert_eq!(limits["review_verify_modes"], json!(["on", "off"]));
    assert_eq!(limits["review_alias_part_bytes"], 96);
    assert_eq!(limits["review_revision_min"], "1");
    assert_eq!(limits["review_revision_max"], "18446744073709551615");
    assert_eq!(limits["review_since_max_ms"], 253_402_300_799_999_u64);
    assert_eq!(
        limits["review_since_utc"],
        "yyyy-MM-dd HH:mm:ss[.fff][ UTC]"
    );
    assert_eq!(limits["review_since_clear"], "");
    let operations = catalog["operations"].as_array().unwrap();
    let cases = [
        ("hub-open-tutorial", "hub.open_tutorial", "", ""),
        ("hub-open-language", "hub.open_language", "", ""),
        ("hub-open-review", "hub.open_review", "", ""),
        ("hub-advanced", "hub.advanced", "", ""),
        ("hub-filter-focus", "hub.filter_focus", "", ""),
        ("hub-filter-set", "hub.filter_set", "text", "room 3"),
        ("hub-filter-clear", "hub.filter_clear", "", ""),
        ("hub-open-rule", "hub.open_rule", "card", CARD),
        ("hub-open-daemon", "hub.open_daemon", "card", CARD),
        ("hub-manage", "hub.manage", "card", CARD),
        ("hub-open-runtime", "hub.open_runtime", "row", ROW),
        ("tutorial-select", "tutorial.select", "step", "6"),
        ("tutorial-previous", "tutorial.previous", "", ""),
        ("tutorial-next", "tutorial.next", "", ""),
        ("tutorial-close", "tutorial.close", "", ""),
        ("language-select", "language.select", "preference", "pt-BR"),
        (
            "language-pack-source",
            "language.pack_source",
            "source",
            "local-orchestra",
        ),
        ("language-pack-download", "language.pack_download", "", ""),
        ("language-pack-install", "language.pack_install", "", ""),
        ("language-pack-remove", "language.pack_remove", "", ""),
        ("language-apply", "language.apply", "", ""),
        ("language-cancel", "language.cancel", "", ""),
        ("rule-edit", "rule.edit", "source", "fn main() = true"),
        ("rule-run", "rule.run", "", ""),
        ("rule-reset", "rule.reset", "", ""),
        ("rule-close", "rule.close", "", ""),
        ("review-pick-file", "review.pick_file", "side", "A"),
        ("review-clear-file", "review.clear_file", "side", "B"),
        ("review-since", "review.since", "value", "1797163200136"),
        ("review-pick-rule", "review.pick_rule", "", ""),
        ("review-clear-rule", "review.clear_rule", "", ""),
        (
            "review-verify-records",
            "review.verify_records",
            "mode",
            "on",
        ),
        ("review-pick-record", "review.pick_record", "side", "A"),
        ("review-clear-record", "review.clear_record", "side", "B"),
        ("review-alias", "review.alias", "side", "A"),
        ("review-revision", "review.revision", "side", "B"),
        ("review-compare", "review.compare", "", ""),
        ("review-compare-verify", "review.compare_verify", "", ""),
        ("review-run", "review.run", "", ""),
        ("review-continue", "review.continue", "", ""),
        ("review-why", "review.why", "", ""),
        ("review-previous", "review.previous", "", ""),
        ("review-take-over", "review.take_over", "", ""),
        ("review-hand-back", "review.hand_back", "", ""),
        ("review-end-takeover", "review.end_takeover", "", ""),
    ];
    assert_eq!(operations.len(), cases.len());
    for (id, name, key, value) in cases {
        let op = operations.iter().find(|op| op["id"] == id).unwrap();
        assert_eq!(op["name"], name);
        if matches!(name, "review.alias" | "review.revision") {
            let second = if name == "review.alias" {
                "east/dns"
            } else {
                "11"
            };
            assert_eq!(key, "side");
            assert_eq!(
                op["parameters"],
                json!([
                    {"name":"side", "type":"string", "required":true},
                    {"name":"value", "type":"string", "required":true}
                ])
            );
            expect_side(
                &format!(r#"fn main() = {name}(side: "{value}", value: "{second}")"#),
                id,
                value,
                second,
            );
            continue;
        }
        let (params, args) = match key {
            "" => (json!([]), String::new()),
            "step" => (
                json!([{"name":"step", "type":"integer", "required":true}]),
                format!("step: {value}"),
            ),
            _ => (
                json!([{"name":key, "type":"string", "required":true}]),
                format!(r#"{key}: "{value}""#),
            ),
        };
        assert_eq!(op["parameters"], params);
        expect(&format!("fn main() = {name}({args})"), "planned", id, value);
    }
}

#[test]
fn desktop_requires_one_direct_request_not_a_result_or_a_sequence() {
    for body in [
        "true",
        r#""tutorial-next""#,
        "gui.list()",
        "evidence.assessment()",
        r#"desktop.eval(source: "tutorial.next()")"#,
        "bind(x: tutorial.next(), body: language.apply())",
        "bind(x: tutorial.next(), body: true)",
        "choose(when: true, then: tutorial.next(), otherwise: tutorial.close())",
        "tutorial.select(step: tutorial.next())",
        r#"hub.filter_set(text: strings(a: "a"))"#,
        r#"hub.filter_set(text: "a", text: "b")"#,
        "rule.edit(source: rule.run())",
        r#"rule.edit(source: "a", source: "b")"#,
        r#"bind(x: rule.edit(source: "a"), body: rule.run())"#,
        "review.resume()",
        "review.end_take_over()",
        "bind(x: review.compare(), body: review.continue())",
        "choose(when: true, then: review.take_over(), otherwise: review.hand_back())",
        "review.since(value: review.run())",
        r#"review.pick_file(side: "A", path: "/tmp/sample")"#,
        r#"review.since(value: "", value: "0")"#,
        r#"review.since(side: "A", value: "0")"#,
        r#"review.pick_file(side: "A", value: "east/dns")"#,
        r#"review.pick_record(side: "B", path: "sample")"#,
        r#"review.verify_records(mode: "on", side: "A")"#,
        r#"review.alias(side: "A", value: "east/dns", path: "sample")"#,
        r#"review.revision(side: "B", value: "11", value: "12")"#,
        r#"review.alias(side: review.run(), value: "east/dns")"#,
        r#"review.revision(side: "A", value: review.continue())"#,
        r#"bind(x: review.alias(side: "A", value: "east/dns"), body: review.run())"#,
    ] {
        expect(&format!("fn main() = {body}"), "denied", "", "");
    }
    for source in [
        "fn main() = tutorial.next(",
        "fn main() = tutorial.next(step: 1)",
        "fn main() = tutorial.select()",
        "fn main() = tutorial.select(other: 1)",
        r#"fn main() = tutorial.select(step: "1")"#,
        "fn main() = language.select(preference: 1)",
        r#"fn main() = hub.open_rule(row: "x")"#,
        r#"fn main() = hub.open_runtime(card: "x")"#,
        "fn main() = rule.edit()",
        "fn main() = rule.edit(source: 42)",
        r#"fn main() = rule.run(source: "x")"#,
        "fn main() = review.pick_file()",
        "fn main() = review.clear_file(side: 1)",
        r#"fn main() = review.pick_file(path: "/tmp/sample")"#,
        r#"fn main() = review.pick_rule(path: "rule.lese")"#,
        r#"fn main() = review.clear_rule(side: "A")"#,
        "fn main() = review.since()",
        "fn main() = review.since(value: 0)",
        r#"fn main() = review.since(since: "0")"#,
        r#"fn main() = review.continue(value: "")"#,
        r#"fn main() = review.take_over(side: "B")"#,
        r#"fn main() = review.verify_records(value: "on")"#,
        "fn main() = review.verify_records(mode: 1)",
        r#"fn main() = review.pick_record(path: "sample")"#,
        "fn main() = review.clear_record()",
        "fn main() = review.alias()",
        r#"fn main() = review.alias(side: "A")"#,
        r#"fn main() = review.revision(value: "11")"#,
        r#"fn main() = review.alias(side: "A", alias: "east/dns")"#,
        r#"fn main() = review.revision(side: "A", value: 11)"#,
        r#"fn main() = review.alias(side: 1, value: "east/dns")"#,
        r#"fn main() = review.alias(side: "A", side: "B")"#,
        r#"fn main() = review.revision(value: "11", value: "12")"#,
    ] {
        expect(source, "compile_error", "", "");
    }
    expect(
        "fn extra() = language.apply()\nfn main() = tutorial.next()",
        "denied",
        "",
        "",
    );
    expect(
        "fn main(text: string) = hub.filter_set(text: text)",
        "denied",
        "",
        "",
    );
}

#[test]
fn desktop_review_files_accept_only_uppercase_sides() {
    for (name, id, other) in [
        ("review.pick_file", "review-pick-file", "B"),
        ("review.clear_file", "review-clear-file", "A"),
        ("review.pick_record", "review-pick-record", "B"),
        ("review.clear_record", "review-clear-record", "A"),
    ] {
        let call = |s: &str| format!(r#"fn main() = {name}(side: "{s}")"#);
        expect(&call(other), "planned", id, other);
        for invalid in [
            "", "a", "b", "C", "AB", "left", " A", "B ", r"A\n", "\0", "/tmp/A", r"A\\B",
        ] {
            expect(&call(invalid), "invalid_argument", "", "");
        }
    }
}

#[test]
fn desktop_review_records_require_exact_modes_and_sides() {
    let mode = |s: &str| format!(r#"fn main() = review.verify_records(mode: "{s}")"#);
    expect(&mode("off"), "planned", "review-verify-records", "off");
    for invalid in ["", "ON", "Off", " on", "off ", "true", "1", r"on\n", "a/b"] {
        expect(&mode(invalid), "invalid_argument", "", "");
    }
    for (name, value) in [("review.alias", "east/dns"), ("review.revision", "11")] {
        for side in ["", "a", "b", "C", "AB", "left", " A", "B ", r"A\n", "A/B"] {
            expect(
                &format!(r#"fn main() = {name}(side: "{side}", value: "{value}")"#),
                "invalid_argument",
                "",
                "",
            );
        }
    }
}

#[test]
fn desktop_review_alias_bounds_each_part_and_rejects_locations() {
    let call = |s: &str| format!(r#"fn main() = review.alias(side: "B", value: "{s}")"#);
    let full = "A".repeat(96);
    for alias in ["0/z", "East_1.0/dns-2.a_b", &format!("{full}/{full}")] {
        expect_side(&call(alias), "review-alias", "B", alias);
    }
    for invalid in [
        "",
        "east",
        "/",
        "east/",
        "/dns",
        "a/b/c",
        "a//b",
        "../dns",
        "east/..",
        "/tmp/a",
        r"C:\\a\\b",
        r"east/d\\ns",
        "a@b/c",
        "a/b@c",
        "a:b/c",
        "a/ b",
        "-a/b",
        "a/_b",
        ".a/b",
        "a/.b",
        "a/\u{e9}",
        r"a/b\n",
        "a/\0",
        &format!("{full}a/b"),
        &format!("a/{full}b"),
    ] {
        expect(&call(invalid), "invalid_argument", "", "");
    }
}

#[test]
fn desktop_review_revision_is_a_canonical_positive_u64_string() {
    let call = |s: &str| format!(r#"fn main() = review.revision(side: "A", value: "{s}")"#);
    for revision in ["1", "18446744073709551615"] {
        expect_side(&call(revision), "review-revision", "A", revision);
    }
    for invalid in [
        "",
        "0",
        "01",
        "-1",
        "+1",
        " 1",
        "1 ",
        "1.0",
        "1e1",
        "1/2",
        "\u{ff11}",
        "18446744073709551616",
        r"1\n",
        "1\0",
    ] {
        expect(&call(invalid), "invalid_argument", "", "");
    }
}

#[test]
fn desktop_review_since_preserves_only_clear_or_exact_cutoff_instants() {
    let call = |s: &str| format!(r#"fn main() = review.since(value: "{s}")"#);
    for valid in [
        "",
        "0",
        "253402300799999",
        "1970-01-01 00:00:00",
        "2000-02-29 23:59:59 UTC",
        "2024-02-29 12:00:00.001",
        "9999-12-31 23:59:59.999 UTC",
    ] {
        expect(&call(valid), "planned", "review-since", valid);
    }
    for invalid in [
        " ",
        " 1",
        "1 ",
        "00",
        "+1",
        "-1",
        "1.0",
        "253402300800000",
        "18446744073709551616",
        "0 UTC",
        "1969-12-31 23:59:59.999 UTC",
        "2100-02-29 00:00:00",
        "2026-02-29 00:00:00",
        "2026-04-31 00:00:00",
        "2026-00-01 00:00:00",
        "2026-13-01 00:00:00",
        "2026-01-00 00:00:00",
        "2026-01-01 24:00:00",
        "2026-01-01 00:60:00",
        "2026-01-01 00:00:60",
        "2026-01-01 00:00:00.12",
        "2026-01-01 00:00:00.1234",
        "2026-01-01 00:00:00.00x",
        "2026-01-01 00:00:00 utc",
        "2026-01-01T00:00:00Z",
        "2026-01-01 00:00:00+00:00",
        "2026-01-01 00:00:00 UTC ",
        "2026-01-01 00:00:\u{e9}",
        r"2026-01-01\t00:00:00",
        r"0\n",
        "0\0",
        "../rule.lese",
    ] {
        expect(&call(invalid), "invalid_argument", "", "");
    }
}

#[test]
fn desktop_requires_typed_lowercase_hub_handles() {
    for (name, key, prefix, wrong_kind) in [
        ("hub.open_rule", "card", 'c', ROW),
        ("hub.open_daemon", "card", 'c', ROW),
        ("hub.manage", "card", 'c', ROW),
        ("hub.open_runtime", "row", 'r', CARD),
    ] {
        for invalid in [
            "",
            wrong_kind,
            ID,
            &format!("{}{ID}", prefix.to_ascii_uppercase()),
            &format!("{prefix}{}", ID.to_ascii_uppercase()),
            &format!("{prefix}{}", &ID[1..]),
            &format!("{prefix}{ID}0"),
            &format!("{prefix}g{}", &ID[1..]),
        ] {
            expect(
                &format!(r#"fn main() = {name}({key}: "{invalid}")"#),
                "invalid_argument",
                "",
                "",
            );
        }
    }
}

#[test]
fn desktop_rule_edit_preserves_literal_data_without_checking_the_inner_rule() {
    let edit = |s: &str| format!(r#"fn main() = rule.edit(source: "{s}")"#);
    for text in ["", "  ", "fn main() = (", "fn main() = rule.run()"] {
        expect(&edit(text), "planned", "rule-edit", text);
    }
    expect(
        &edit(r#"fn main() = eq(left: \"ok\",\n\tright: \"ok\")\r\n// \\ "#),
        "planned",
        "rule-edit",
        "fn main() = eq(left: \"ok\",\n\tright: \"ok\")\r\n// \\ ",
    );
    for invalid in ["\0", "a\u{1b}b", "\u{0b}", "\u{7f}", "\u{85}"] {
        expect(&edit(invalid), "invalid_argument", "", "");
    }

    let full = format!("\u{4e2d}{}", "a".repeat(1024 - edit("").len() - 3));
    expect(&edit(&full), "planned", "rule-edit", &full);
    let oversized = envelope(&edit(&format!("{full}a")));
    assert!(submit(PLAN, oversized.to_string().as_bytes()).is_none());
}

#[test]
fn desktop_bounds_steps_and_preserves_decoded_utf16_filter_text() {
    expect(
        "fn main() = tutorial.select(step: 1)",
        "planned",
        "tutorial-select",
        "1",
    );
    for step in [0, 7, u64::MAX] {
        expect(
            &format!("fn main() = tutorial.select(step: {step})"),
            "invalid_argument",
            "",
            "",
        );
    }
    let full = "\u{1d11e}".repeat(64);
    let filter = |s: &str| format!(r#"fn main() = hub.filter_set(text: "{s}")"#);
    expect(&filter(&full), "planned", "hub-filter-set", &full);
    expect(
        &filter(r#"  \"tutorial.next()\" \\ //  "#),
        "planned",
        "hub-filter-set",
        r#"  "tutorial.next()" \ //  "#,
    );
    for invalid in [
        "",
        r"a\nb",
        r"\t",
        "\0",
        "\u{7f}",
        "\u{85}",
        &format!("{full}a"),
    ] {
        expect(&filter(invalid), "invalid_argument", "", "");
    }
}

#[test]
fn desktop_language_values_are_identifiers_not_locations() {
    for (name, key, id, valid, limit) in [
        (
            "language.select",
            "preference",
            "language-select",
            "system",
            32,
        ),
        (
            "language.pack_source",
            "source",
            "language-pack-source",
            "daemon-0123456789abcdef01234567",
            128,
        ),
    ] {
        let call = |s: &str| format!(r#"fn main() = {name}({key}: "{s}")"#);
        expect(&call(valid), "planned", id, valid);
        let full = "a".repeat(limit);
        expect(&call(&full), "planned", id, &full);
        for invalid in [
            "",
            " pt-BR",
            "..",
            "a/b",
            r"a\\b",
            "x.json",
            "https://example.invalid",
            r"bad\nid",
            &format!("{full}a"),
        ] {
            expect(&call(invalid), "invalid_argument", "", "");
        }
    }
}

#[test]
fn desktop_envelope_is_one_bounded_named_object_with_no_external_values() {
    let raw = envelope(NEXT).to_string();
    for invalid in [
        String::new(),
        json!([1, ID, NEXT]).to_string(),
        format!("{raw}{raw}"),
        format!("{raw} trailing"),
        format!(
            r#"{{"source":"{NEXT}","schema_version":1,"request_id":"{ID}","source":"{NEXT}"}}"#
        ),
        json!({"schema_version":1, "request_id":ID}).to_string(),
    ] {
        assert!(submit(PLAN, invalid.as_bytes()).is_none());
    }
    for (key, bad) in [
        ("schema_version", json!(2)),
        ("request_id", json!(ID.to_uppercase())),
        ("request_id", json!("0".repeat(31))),
        ("request_id", json!("0".repeat(33))),
        ("request_id", json!("g".repeat(32))),
        ("source", json!([NEXT])),
        ("source", json!("x".repeat(1025))),
        ("source", json!("\u{00fc}".repeat(513))),
        ("arguments", json!({})),
        ("side", json!("A")),
        ("value", json!("pt-BR")),
        ("action", json!("language-apply")),
        ("status", json!("planned")),
    ] {
        let mut request = envelope(NEXT);
        request[key] = bad;
        assert!(
            submit(PLAN, request.to_string().as_bytes()).is_none(),
            "{key}"
        );
    }
    expect(&format!("{NEXT:1024}"), "planned", "tutorial-next", "");
    let at_limit = format!("{raw:8192}");
    assert_eq!(
        submit(PLAN, at_limit.as_bytes()).unwrap()["status"],
        "planned"
    );
    assert!(submit(PLAN, format!("{at_limit} ").as_bytes()).is_none());
}

#[test]
fn desktop_operations_do_not_extend_existing_profiles() {
    for source in [
        NEXT,
        &format!(r#"fn main() = hub.open_rule(card: "{CARD}")"#),
        &format!(r#"fn main() = hub.open_daemon(card: "{CARD}")"#),
        &format!(r#"fn main() = hub.manage(card: "{CARD}")"#),
        &format!(r#"fn main() = hub.open_runtime(row: "{ROW}")"#),
        r#"fn main() = rule.edit(source: "fn main() = true")"#,
        "fn main() = rule.run()",
        "fn main() = rule.reset()",
        "fn main() = rule.close()",
        r#"fn main() = review.pick_file(side: "A")"#,
        r#"fn main() = review.since(value: "")"#,
        r#"fn main() = review.verify_records(mode: "on")"#,
        r#"fn main() = review.pick_record(side: "A")"#,
        r#"fn main() = review.clear_record(side: "B")"#,
        r#"fn main() = review.alias(side: "A", value: "east/dns")"#,
        r#"fn main() = review.revision(side: "B", value: "11")"#,
        "fn main() = review.continue()",
        "fn main() = review.hand_back()",
    ] {
        assert_other_profiles_reject(source);
    }
}

fn assert_other_profiles_reject(source: &str) {
    let hub = json!({
        "schema_version":1, "source":source, "phase":"loading",
        "visible_runtime_count":0, "refresh_enabled":false
    });
    let check = json!({
        "schema_version":1, "source":source, "assessment":"unknown",
        "left":{"status":"unknown"}, "right":{"status":"unknown"}
    });
    for (command, input) in [("hub-check-v1", hub), ("check-v1", check)] {
        let reply = submit(command, input.to_string().as_bytes()).unwrap();
        assert_eq!(reply["status"], "compile_error", "{command}: {source}");
    }

    let view = json!({
        "reported":"overlap", "overlap_ms":1, "separation_ms":null,
        "left_gap":null, "right_gap":null, "clock_b_minus_a_ms":null,
        "aligned":"unknown_clock", "causality":"not_established"
    });
    let preflight = json!({
        "schema_version":1, "request_id":ID, "value":view.to_string(),
        "proposal":json!({"request_id":ID, "source":source}).to_string()
    });
    let reply = submit("harness-preflight-v1", preflight.to_string().as_bytes()).unwrap();
    assert_eq!(reply["status"], "denied", "{source}");
    assert_eq!(reply["source"], Value::Null);
}
