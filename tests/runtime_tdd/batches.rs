use super::*;
use gewyvern::export::ExportError;
use gewyvern::ledger::FactEnvelope;

fn config(min_len: u64) -> SessionConfig {
    let mut template = udp_debug_template();
    let window = template.window_profile.as_mut().unwrap();
    window.duration_ms = 100;
    window.lateness_ms = 20;
    let binding = template.bind().with_fragment_param(
        "udp_packet_meta_fragment",
        "min_len",
        FragmentParamValue::U64(min_len),
    );
    SessionConfig::for_binding(binding).unwrap()
}

fn session(min_len: u64) -> RuntimeSession {
    RuntimeSession::start(config(min_len)).unwrap()
}

fn at(id: u64, ms: u64, len: u32) -> FactEnvelope {
    let mut fact = udp_packet_fact(id, 42, len);
    fact.ts = SystemTime::UNIX_EPOCH + Duration::from_millis(ms);
    fact
}

#[test]
fn live_batch_admission_appends_without_freezing_or_changing_rejection_order() {
    let ctx = RuntimeExportContext::default();
    let mut expected = session(64);
    let mut actual = session(64);
    for (i, batch) in [
        vec![],
        vec![at(7, 300, 1), at(6, 300, 1)],
        vec![at(9, 110, 72), at(5, 111, 1), at(1, 120, 72)],
        vec![at(4, 121, 72), at(1, 150, 72), at(3, 90, 72)],
        vec![at(8, 230, 72), at(2, 190, 72), at(0, 99, 72)],
    ]
    .into_iter()
    .enumerate()
    {
        if i == 4 {
            let end = SystemTime::UNIX_EPOCH + Duration::from_millis(200);
            expected.freeze(end);
            actual.freeze(end);
        }
        for fact in &batch {
            expected.ingest(fact.clone());
        }
        actual.ingest_batch(batch);
        assert_eq!(
            actual.export_bundle_with_context(&ctx),
            expected.export_bundle_with_context(&ctx)
        );
    }
    assert_eq!(
        actual.into_export_bundle_with_context(&ctx),
        expected.into_export_bundle_with_context(&ctx)
    );
}

#[test]
fn owned_and_shared_batches_match_incremental_admission_and_the_input_clock() {
    let ctx = RuntimeExportContext::default();
    let mixed = (0..257)
        .map(|i| at((i * 19) % 41, 100 + i % 150, 60 + (i % 32) as u32))
        .collect::<Vec<_>>();
    for facts in [
        Vec::new(),
        vec![at(5, 310, 1), at(4, 300, 2)],
        vec![at(1, 100, 72), at(2, 201, 1)],
        mixed,
    ] {
        let end = facts
            .iter()
            .map(|f| f.ts)
            .max()
            .unwrap_or(SystemTime::UNIX_EPOCH);
        let mut expected = session(64);
        for f in &facts {
            expected.ingest(f.clone());
        }
        expected.freeze(end);
        let mut shared = RuntimeSession::from_batch(config(64), facts.iter().cloned()).unwrap();
        let mut owned = RuntimeSession::from_batch(config(64), facts).unwrap();
        for runtime in [&mut expected, &mut shared, &mut owned] {
            let mut late = at(0, 0, 72);
            late.ts = end + Duration::from_millis(21);
            runtime.ingest(late);
        }
        let reference = expected.into_export_bundle_with_context(&ctx);
        assert_eq!(
            reference.rejected_facts.last().unwrap().reason,
            RejectedFactReason::AfterLatenessCutoff
        );
        assert_eq!(shared.into_export_bundle_with_context(&ctx), reference);
        assert_eq!(owned.into_export_bundle_with_context(&ctx), reference);
    }
}

#[test]
fn flow_confidence_is_identical_before_and_after_wire_replay() {
    let ctx = RuntimeExportContext::default();
    let mut template = handshake_debug_template();
    template.fragment_set.push("sock_lineage_fragment".into());
    let config = SessionConfig::for_template(template).unwrap();
    for (lineage, route, expected) in [(false, false, 0.7), (true, false, 0.9), (true, true, 1.0)] {
        let mut input = vec![tcp_state_fact(1, 42, 2, 1), packet_fact(2, 42, 0x02)];
        if lineage {
            input.push(sock_lineage_fact(3, 42, 11, "example"));
        }
        if route {
            input.push(route_fact(4, 42, 3));
        }
        let original = RuntimeSession::from_batch(config.clone(), input)
            .unwrap()
            .into_export_bundle_with_context(&ctx);
        let saved = ExportBundle::from_json(&original.to_json()).unwrap();
        assert_eq!(saved.flows.len(), 1);
        assert_eq!(saved.flows[0].confidence, expected);
        assert_eq!(saved.flows, original.flows);
        assert_eq!(saved.replay().unwrap().flows, saved.flows);
    }
}

#[test]
fn packet_minimum_does_not_wrap_at_the_width_of_a_packet_length() {
    let max = u64::from(u32::MAX);
    for (min_len, expected) in [(max, 1), (max + 1, 0), (u64::MAX, 0)] {
        let mut runtime = session(min_len);
        runtime.ingest(at(1, 100, u32::MAX));
        runtime.ingest(at(2, 101, 72));
        let bundle = runtime.into_export_bundle();
        assert_eq!(bundle.facts.len(), expected, "min_len={min_len}");
        assert_eq!(bundle.rejected_facts.len(), 2 - expected);
        assert!(
            bundle
                .rejected_facts
                .iter()
                .all(|r| { r.reason == RejectedFactReason::FilteredByFragmentParam })
        );
    }
}

#[test]
fn replay_cannot_drop_accepted_facts_behind_the_recorded_rejection_summary() {
    let mut runtime = session(64);
    runtime.ingest(at(1, 100, 72));
    runtime.ingest(at(2, 101, 48));
    let bundle = runtime.into_export_bundle();
    let replay = bundle.replay().unwrap();
    assert_eq!(replay.facts, bundle.facts);
    assert_eq!(replay.rejected_facts, bundle.rejected_facts);
    assert_eq!(replay.debug_summary, bundle.debug_summary);

    let mut changed = bundle.clone();
    changed
        .fragment_params
        .get_mut("udp_packet_meta_fragment")
        .unwrap()
        .insert("min_len".into(), FragmentParamValue::U64(80));
    let mut missing = bundle;
    missing.facts[0].fragment_id = "retired_fragment".into();
    for invalid in [changed, missing] {
        let decoded = ExportBundle::from_json(&invalid.to_json()).unwrap();
        assert!(matches!(
            decoded.replay(),
            Err(ExportError::InvalidValue(_))
        ));
    }
}

#[test]
fn replay_recounts_materialized_results_without_clearing_prior_degradation() {
    let mut runtime = session(64);
    runtime.ingest(at(1, 100, 72));
    runtime.ingest(at(2, 101, 48));
    let mut bundle = runtime.into_export_bundle();
    let expected = bundle.debug_summary.clone();
    let summary = &mut bundle.debug_summary;
    summary.accepted_facts = 0;
    summary.rejected_facts = 0;
    summary.fragments_loaded = 99;
    summary.hookpoints_failed = 99;
    summary.flows = 99;
    summary.program_flows = 99;
    summary.program_findings = 99;
    summary.module_findings = 99;
    summary.reasons = 99;
    summary.degraded = false;
    let recorded = ExportBundle::from_json(&bundle.to_json()).unwrap();
    assert_eq!(recorded.replay().unwrap().debug_summary, expected);
    assert_eq!(recorded.debug_summary, bundle.debug_summary);

    let mut clean = session(64).into_export_bundle();
    assert!(!clean.debug_summary.degraded);
    clean.debug_summary.degraded = true;
    assert!(clean.replay().unwrap().debug_summary.degraded);
}

#[test]
fn mixed_order_views_and_freezes_preserve_duplicate_ids_and_audit_order() {
    let end = SystemTime::UNIX_EPOCH + Duration::from_millis(200);
    let mut runtime = session(64);
    for fact in [
        at(9, 221, 81),
        at(4, 100, 74),
        at(1, 99, 71),
        at(7, 200, 2),
        at(4, 220, 84),
        at(3, 200, 73),
        at(2, 99, 1),
    ] {
        runtime.ingest(fact);
    }
    let before = runtime.export_bundle();
    assert_eq!(runtime.flow_snapshots(), before.flows);
    assert_eq!(runtime.reasons(), before.reasons);
    assert_eq!(runtime.clone().into_export_bundle(), before);
    assert_eq!(
        before.facts,
        [
            at(1, 99, 71),
            at(3, 200, 73),
            at(4, 100, 74),
            at(4, 220, 84),
            at(9, 221, 81)
        ]
    );

    runtime.freeze(end);
    runtime.ingest(at(4, 180, 94));
    runtime.ingest(at(2, 110, 72));
    runtime.ingest(at(5, 221, 1));
    runtime.freeze(end);
    let ctx = RuntimeExportContext::default();
    let after = runtime.export_bundle_with_context(&ctx);
    assert_eq!(runtime.into_export_bundle_with_context(&ctx), after);
    assert_eq!(
        after.facts,
        [
            at(2, 110, 72),
            at(3, 200, 73),
            at(4, 100, 74),
            at(4, 220, 84),
            at(4, 180, 94)
        ]
    );
    use RejectedFactReason::*;
    let audit = after
        .rejected_facts
        .iter()
        .map(|r| (r.id.0, r.reason.clone()))
        .collect::<Vec<_>>();
    assert_eq!(
        audit,
        [
            (7, FilteredByFragmentParam),
            (2, FilteredByFragmentParam),
            (1, BeforeWindowStart),
            (9, AfterLatenessCutoff),
            (5, AfterLatenessCutoff)
        ]
    );
    assert_eq!(after.debug_summary.accepted_facts, 5);
    assert_eq!(after.debug_summary.rejected_facts, 5);
    assert!(after.debug_summary.degraded);
}
