use super::*;
use gewyvern::program::build_program_flows;
use gewyvern::reason::build_reason_chains;
use std::hint::black_box;
use std::time::Instant;

#[test]
fn session_ingest_keeps_fact_ids_sorted_and_duplicate_arrival_order() {
    let config = SessionConfig::for_template(udp_debug_template()).unwrap();
    let mut session = RuntimeSession::start(config).unwrap();

    for fact in [
        udp_packet_fact(3, 900, 73),
        udp_packet_fact(1, 900, 71),
        udp_packet_fact(3, 900, 75),
        udp_packet_fact(2, 900, 72),
    ] {
        session.ingest(fact);
    }

    let export = session.export_bundle();
    let facts = &export.facts;
    assert_eq!(
        facts.iter().map(|fact| fact.id.0).collect::<Vec<_>>(),
        vec![1, 2, 3, 3]
    );
    assert_eq!(
        facts
            .iter()
            .map(|fact| match &fact.kind {
                FactKind::PacketMeta(packet) => packet.tot_len,
                kind => panic!("unexpected fact kind: {kind:?}"),
            })
            .collect::<Vec<_>>(),
        vec![71, 72, 73, 75]
    );
    assert_eq!(
        export.reasons[0]
            .l0_facts
            .iter()
            .map(|id| id.0)
            .collect::<Vec<_>>(),
        vec![1, 2, 3, 3]
    );
}

#[test]
#[ignore = "local runtime-ingest performance baseline"]
fn benchmark_runtime_ingest_ordered_8192_facts() {
    const FACTS: u64 = 8_192;
    let input = (1..=FACTS)
        .map(|id| udp_packet_fact(id, (id % 256) + 1, 72))
        .collect::<Vec<_>>();
    let config = SessionConfig::for_template(udp_debug_template()).unwrap();
    let mut session = RuntimeSession::start(config).unwrap();

    let started = Instant::now();
    for fact in input {
        session.ingest(black_box(fact));
    }
    black_box(&session);
    let elapsed = started.elapsed();

    println!(
        "benchmark_runtime_ingest_ordered_8192_facts: facts={FACTS} elapsed_ms={:.3}",
        elapsed.as_secs_f64() * 1_000.0
    );
}

#[test]
#[ignore = "local window and replay performance baseline"]
fn benchmark_runtime_window_8192_facts() {
    const N: u64 = 8192;
    fn median_ms(mut run: impl FnMut() -> Duration) -> f64 {
        run();
        let mut samples = [Duration::ZERO; 7];
        for sample in &mut samples {
            *sample = run();
        }
        samples.sort_unstable();
        samples[3].as_secs_f64() * 1000.0
    }

    let end = SystemTime::UNIX_EPOCH + Duration::from_secs(1);
    let config = SessionConfig::for_template(udp_debug_template()).unwrap();
    let ordered = (1..=N)
        .map(|id| {
            let mut fact = udp_packet_fact(id, (id % 256) + 1, 72);
            fact.ts = end;
            fact
        })
        .collect::<Vec<_>>();
    for order in ["ordered", "reversed", "interleaved"] {
        let mut input = ordered.clone();
        match order {
            "reversed" => input.reverse(),
            "interleaved" => input.sort_by_key(|f| f.id.0 % 8),
            _ => {}
        }
        let elapsed = median_ms(|| {
            let mut session = RuntimeSession::start(config.clone()).unwrap();
            let batch = input.clone();
            let started = Instant::now();
            for fact in batch {
                session.ingest(fact);
            }
            session.freeze(end);
            let elapsed = started.elapsed();
            let export = session.into_export_bundle_with_context(&RuntimeExportContext::default());
            assert_eq!(export.facts, ordered);
            elapsed
        });
        println!("window facts={N} order={order} median_ms={elapsed:.4}");
    }

    let export = concurrent_udp_missing_route_session().into_export_bundle();
    let elapsed = median_ms(|| {
        let started = Instant::now();
        let replay = black_box(&export).replay().unwrap();
        let elapsed = started.elapsed();
        assert_eq!(replay.facts, export.facts);
        assert_eq!(replay.reasons, export.reasons);
        elapsed
    });
    println!("replay facts={} median_ms={elapsed:.4}", export.facts.len());
}

#[test]
#[ignore = "local full export JSON performance baseline"]
fn benchmark_runtime_json_7936_facts() {
    let export = concurrent_udp_missing_route_session().into_export_bundle();
    let expected = export.to_json();
    let mut samples = [Duration::ZERO; 7];
    for elapsed in &mut samples {
        let started = Instant::now();
        let json = black_box(&export).to_json();
        *elapsed = started.elapsed();
        assert_eq!(json, expected);
    }
    samples.sort_unstable();
    println!(
        "export facts={} bytes={} median_ms={:.4}",
        export.facts.len(),
        expected.len(),
        samples[3].as_secs_f64() * 1000.0
    );
    let decoded = ExportBundle::from_json(&expected).unwrap();
    assert_eq!(decoded.to_json(), expected);
    for elapsed in &mut samples {
        let started = Instant::now();
        let read = ExportBundle::from_json(black_box(&expected)).unwrap();
        *elapsed = started.elapsed();
        assert_eq!(read, decoded);
    }
    samples.sort_unstable();
    println!(
        "import facts={} median_ms={:.4}",
        decoded.facts.len(),
        samples[3].as_secs_f64() * 1000.0
    );
    let replay = decoded.replay().unwrap();
    assert_eq!(replay.facts, export.facts);
    assert_eq!(replay.debug_summary, export.debug_summary);
}

#[test]
#[ignore = "local flow-reconstruction performance baseline"]
fn benchmark_flow_reconstruction_8192_facts() {
    const FACTS: u64 = 8_192;
    const ITERATIONS: usize = 50;
    let facts = (1..=FACTS)
        .map(|id| udp_packet_fact(id, (id % 256) + 1, 72))
        .collect::<Vec<_>>();

    let started = Instant::now();
    for _ in 0..ITERATIONS {
        let flows = build_flow_snapshots(black_box(&facts));
        assert_eq!(flows.len(), 256);
        black_box(flows);
    }
    let elapsed = started.elapsed();

    println!(
        "benchmark_flow_reconstruction_8192_facts: facts={FACTS} iterations={ITERATIONS} elapsed_ms={:.3}",
        elapsed.as_secs_f64() * 1_000.0
    );
}

#[test]
#[ignore = "local runtime flow-snapshot performance baseline"]
fn benchmark_runtime_flow_snapshots_8192_facts() {
    const ITERATIONS: usize = 50;
    let (facts, _) = concurrent_udp_reconstruction_input();
    let config = SessionConfig::for_template(udp_process_debug_template()).unwrap();
    let mut session = RuntimeSession::start(config).unwrap();
    for fact in facts {
        session.ingest(fact);
    }

    let started = Instant::now();
    for _ in 0..ITERATIONS {
        let flows = session.flow_snapshots();
        assert_eq!(flows.len(), 256);
        black_box(flows);
    }
    let elapsed = started.elapsed();

    println!(
        "benchmark_runtime_flow_snapshots_8192_facts: facts=8192 iterations={ITERATIONS} elapsed_ms={:.3}",
        elapsed.as_secs_f64() * 1_000.0
    );
}

#[test]
#[ignore = "local program-flow reconstruction performance baseline"]
fn benchmark_program_flow_reconstruction_8192_facts() {
    const ITERATIONS: usize = 10;
    let (facts, flows) = concurrent_udp_reconstruction_input();
    let template = udp_process_debug_template();
    let model = template.program_model.as_ref().unwrap();

    let started = Instant::now();
    for _ in 0..ITERATIONS {
        let program_flows = build_program_flows(model, &flows, black_box(&facts));
        assert_eq!(program_flows.len(), 256);
        black_box(program_flows);
    }
    let elapsed = started.elapsed();

    println!(
        "benchmark_program_flow_reconstruction_8192_facts: facts={} flows={} iterations={ITERATIONS} elapsed_ms={:.3}",
        facts.len(),
        flows.len(),
        elapsed.as_secs_f64() * 1_000.0
    );
}

#[test]
#[ignore = "local reason-chain reconstruction performance baseline"]
fn benchmark_reason_chain_reconstruction_8192_facts() {
    const ITERATIONS: usize = 10;
    let (facts, flows) = concurrent_udp_reconstruction_input();
    let template = udp_process_debug_template();
    let profile = template.reason_profile.as_ref().unwrap();

    let started = Instant::now();
    for _ in 0..ITERATIONS {
        let reasons = build_reason_chains(profile, &flows, black_box(&facts));
        assert_eq!(reasons.len(), 256);
        black_box(reasons);
    }
    let elapsed = started.elapsed();

    println!(
        "benchmark_reason_chain_reconstruction_8192_facts: facts={} flows={} iterations={ITERATIONS} elapsed_ms={:.3}",
        facts.len(),
        flows.len(),
        elapsed.as_secs_f64() * 1_000.0
    );
}

#[test]
#[ignore = "local missing-stage export performance baseline"]
fn benchmark_runtime_export_missing_route_7936_facts() {
    const FLOWS: u64 = 256;
    const ITERATIONS: usize = 10;
    let session = concurrent_udp_missing_route_session();

    let started = Instant::now();
    for _ in 0..ITERATIONS {
        let export = session.export_bundle();
        assert_missing_route_export(&export, FLOWS as usize);
        black_box(export);
    }
    let elapsed = started.elapsed();

    println!(
        "benchmark_runtime_export_missing_route_7936_facts: facts=7936 flows={FLOWS} iterations={ITERATIONS} elapsed_ms={:.3}",
        elapsed.as_secs_f64() * 1_000.0
    );
}

#[test]
#[ignore = "local one-shot export performance baseline"]
fn benchmark_runtime_one_shot_export_missing_route_7936_facts() {
    const FLOWS: usize = 256;
    const ITERATIONS: usize = 10;
    let sessions = (0..ITERATIONS)
        .map(|_| concurrent_udp_missing_route_session())
        .collect::<Vec<_>>();

    let started = Instant::now();
    for session in sessions {
        let export = session.into_export_bundle();
        assert_missing_route_export(&export, FLOWS);
        black_box(export);
    }
    let elapsed = started.elapsed();

    println!(
        "benchmark_runtime_one_shot_export_missing_route_7936_facts: facts=7936 flows={FLOWS} iterations={ITERATIONS} elapsed_ms={:.3}",
        elapsed.as_secs_f64() * 1_000.0
    );
}

fn concurrent_udp_missing_route_session() -> RuntimeSession {
    const FLOWS: u64 = 256;
    const PACKETS_PER_FLOW: u64 = 30;
    let config = SessionConfig::for_template(udp_process_debug_template()).unwrap();
    let mut session = RuntimeSession::start(config).unwrap();
    let mut id = 1;

    for cookie in 1..=FLOWS {
        session.ingest(sock_lineage_fact(
            id,
            cookie,
            10_000 + cookie as u32,
            "bench",
        ));
        id += 1;
    }
    for _ in 0..PACKETS_PER_FLOW {
        for cookie in 1..=FLOWS {
            session.ingest(udp_packet_fact(id, cookie, 72));
            id += 1;
        }
    }
    assert_eq!(id - 1, 7_936);
    session
}

fn assert_missing_route_export(export: &ExportBundle, expected_flows: usize) {
    assert_eq!(export.program_flows.len(), expected_flows);
    assert_eq!(export.program_findings.len(), expected_flows);
    assert_eq!(export.module_findings.len(), expected_flows);
    assert_eq!(export.reasons.len(), expected_flows);
    assert!(export.protocol_ir.is_empty());
    assert!(
        export.program_findings.iter().all(|finding| {
            finding.cause == gewyvern::flow::ProgramFindingCause::MissingCoreStage
        })
    );
}

fn concurrent_udp_reconstruction_input() -> (
    Vec<gewyvern::ledger::FactEnvelope>,
    Vec<gewyvern::flow::FlowSnapshot>,
) {
    const FLOWS: u64 = 256;
    const PACKETS_PER_FLOW: u64 = 30;
    let mut facts = Vec::with_capacity((FLOWS * (PACKETS_PER_FLOW + 2)) as usize);
    let mut id = 1;

    for cookie in 1..=FLOWS {
        facts.push(sock_lineage_fact(
            id,
            cookie,
            10_000 + cookie as u32,
            "bench",
        ));
        id += 1;
    }
    for _ in 0..PACKETS_PER_FLOW {
        for cookie in 1..=FLOWS {
            facts.push(udp_packet_fact(id, cookie, 72));
            id += 1;
        }
    }
    for cookie in 1..=FLOWS {
        facts.push(route_fact(id, cookie, (cookie % 16) as u32 + 1));
        id += 1;
    }

    let flows = build_flow_snapshots(&facts);
    assert_eq!(facts.len(), 8_192);
    assert_eq!(flows.len(), FLOWS as usize);
    (facts, flows)
}
