use gewylang_compiler::compile_transitions;
use gewylang_syntax::SyntaxError;

fn count(source: &str) -> Result<usize, SyntaxError> {
    compile_transitions(source, "demo", 0, |n, _| {
        *n += 1;
        Ok(())
    })
}

#[test]
fn in_memory_rules_keep_order_ranges_guards_and_outputs() {
    let source = "template :demo
        |> on :read, 0, 19, :ready, :open, next: :done, emit: :success
        |> on :read, 20, next: :failed
        |> on :read, next: :waiting";
    let rows = compile_transitions(source, "demo", Vec::new(), |rows, r| {
        assert_eq!(r.event, "read");
        if rows.is_empty() {
            assert_eq!(r.guards, ["ready", "open"]);
            assert_eq!(r.outputs["emit"], "success");
        }
        rows.push((r.value, r.outputs["next"].to_owned()));
        Ok(())
    })
    .unwrap();
    assert_eq!(
        rows,
        [
            (Some(0..=19), "done".into()),
            (Some(20..=20), "failed".into()),
            (None, "waiting".into()),
        ]
    );
}

#[test]
fn rejects_invalid_profiles_and_ambiguous_arguments() {
    for head in [
        "template :other",
        "template :demo, :other",
        "include \"external.gewy\"",
        "fn unused() =\n    |> on :a, next: :b\ntemplate :demo",
    ] {
        assert!(
            count(&format!("{head}\n|> on :e, next: :s")).is_err(),
            "{head}"
        );
    }
    assert!(count("template :demo").is_err());
    for step in [
        "not_on :a, next: :b",
        "on a, next: :b",
        "on :a, :b",
        "on :a, 3, 2, next: :b",
        "on :a, 1, 1, 1, next: :b",
        "on :a, 18446744073709551616, next: :b",
        "on :a, +1, next: :b",
        "on :a, :b, 1, next: :c",
        "on :a, :b, :b, next: :c",
        "on :a, next: :b, next: :c",
        "on :a, next: :b, :c",
        "on :a, next: :b, 1",
        "on :a, next: $invalid",
        "on :a, next: \"text\"",
        "on :a, next: :b.c",
    ] {
        assert!(
            count(&format!("template :demo\n|> {step}")).is_err(),
            "{step}"
        );
    }
}

#[test]
fn bounds_rows_and_columns_and_locates_host_errors() {
    let mut source = format!("template :demo\n{}", "|> on :a, next: :x\n".repeat(128));
    assert_eq!(count(&source), Ok(128));
    source.push_str("|> on :a, next: :x");
    assert!(count(&source).is_err());
    let fields = (0..14).map(|i| format!(":g{i}, ")).collect::<String>();
    assert_eq!(
        count(&format!("template :demo\n|> on :a, {fields}next: :b")),
        Ok(1)
    );
    assert!(
        count(&format!(
            "template :demo\n|> on :a, {fields}:extra, next: :b"
        ))
        .is_err()
    );
    let err = compile_transitions("template :demo\n|> on :a, next: :b", "demo", (), |_, _| {
        Err("unknown state")
    })
    .unwrap_err();
    assert!(err.to_string().contains("unknown state at 2:"), "{err}");
}
