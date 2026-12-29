use std::fs;
use std::path::Path;

#[path = "native_validation_harness_tdd/backfill_replay.rs"]
mod backfill_replay;
#[path = "native_validation_harness_tdd/capture_pressure.rs"]
mod capture_pressure;
#[path = "native_validation_harness_tdd/udp_errors.rs"]
mod udp_errors;
#[path = "native_validation_harness_tdd/udp_normalization.rs"]
mod udp_normalization;
#[path = "native_validation_harness_tdd/udp_offload.rs"]
mod udp_offload;
#[path = "native_validation_harness_tdd/udp_offload_concurrent.rs"]
mod udp_offload_concurrent;
#[path = "native_validation_harness_tdd/udp_offload_expiry.rs"]
mod udp_offload_expiry;
#[path = "native_validation_harness_tdd/udp_offload_history.rs"]
mod udp_offload_history;
#[path = "native_validation_harness_tdd/udp_offload_ring_pressure.rs"]
mod udp_offload_ring_pressure;
#[path = "native_validation_harness_tdd/udp_offload_service.rs"]
mod udp_offload_service;
#[path = "native_validation_harness_tdd/udp_pressure.rs"]
mod udp_pressure;

fn read_repo_file(relative: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(relative);
    fs::read_to_string(&path).unwrap_or_else(|err| {
        panic!("failed to read {}: {}", path.display(), err);
    })
}

#[test]
fn product_udp_netem_proof_preserves_multiplicity_and_directional_order() {
    let proof: serde_json::Value = serde_json::from_str(&read_repo_file(
        "docs/fixtures/gewyvern_product_udp_netem_linux_x86_64_20261120.json",
    ))
    .unwrap();
    assert_eq!(proof["release_artifact"], false);
    assert_eq!(proof["status_maturity_promoted"], false);
    let runs = proof["runs"].as_array().unwrap();
    assert_eq!(runs.len(), 3);
    let phases = [
        "baseline",
        "delay",
        "request-duplicate",
        "response-duplicate",
        "reorder",
        "recovery",
    ];
    let mut ids = std::collections::BTreeSet::new();
    for run in runs {
        for flag in [
            "ok",
            "production_cli",
            "same_socket_recovery",
            "packet_multiset_matches",
            "directional_order_matches",
            "replay_identical",
            "hooks_detached",
            "owned_resources_removed",
        ] {
            assert_eq!(run[flag], true);
        }
        for flag in [
            "validation_capture_used",
            "host_network_changed",
            "product_cause_classifier_claim",
        ] {
            assert_eq!(run[flag], false);
        }
        assert_eq!(run["selected_requests"], 48);
        assert_eq!(run["client_replies"], 64);
        assert_eq!(run["facts"], 224);
        let status: gewyvern::live_capture::CaptureSnapshot =
            serde_json::from_value(run["capture"].clone()).unwrap();
        assert!(
            status.final_accounted
                && status.reconciles()
                && !status.incomplete
                && !status.has_loss()
        );
        assert_eq!(status.state, gewyvern::live_capture::CaptureState::Stopped);
        assert_eq!(status.retained, 224);
        assert!(ids.insert(status.run_id));
        let oracles = run["oracles"].as_array().unwrap();
        assert_eq!(oracles.len(), 2);
        assert_ne!(oracles[0]["namespace"], oracles[1]["namespace"]);
        for (oracle, server) in oracles.iter().zip([false, true]) {
            assert_eq!(oracle["role"], if server { "server" } else { "client" });
            assert_eq!(oracle["same_sockets_all_phases"], true);
            let observations = oracle["phases"].as_array().unwrap();
            assert_eq!(observations.len(), phases.len());
            for (phase, name) in observations.iter().zip(phases) {
                assert_eq!(phase["phase"], name);
                let rows = phase["observations"].as_array().unwrap();
                assert_eq!(rows.len(), 2);
                for (family, row) in rows.iter().enumerate() {
                    assert_eq!(row["family"], if family == 0 { 4 } else { 6 });
                    assert_eq!(row["cookie"], oracle["cookies"][family]);
                    assert_eq!(row["length"], 32);
                    assert_eq!(row["extra_datagram_observed"], false);
                    let received: Vec<u8> =
                        serde_json::from_value(row["received_ids"].clone()).unwrap();
                    let sent: Vec<u8> = serde_json::from_value(row["sent_ids"].clone()).unwrap();
                    let copies = if name == "request-duplicate"
                        || (!server && name == "response-duplicate")
                    {
                        2
                    } else {
                        1
                    };
                    let expected: Vec<u8> = (0..4)
                        .flat_map(|id| std::iter::repeat_n(id, copies))
                        .collect();
                    let mut sorted = received.clone();
                    sorted.sort();
                    assert_eq!(sorted, expected);
                    assert_eq!(
                        sent,
                        if server {
                            received.clone()
                        } else {
                            vec![0, 1, 2, 3]
                        }
                    );
                    if name == "reorder" {
                        assert!(received.windows(2).any(|pair| pair[0] > pair[1]));
                    } else if copies == 1 {
                        assert_eq!(received, vec![0, 1, 2, 3]);
                    }
                    if name == "delay" && !server {
                        assert!(row["receive_elapsed_ms"][0].as_f64().unwrap() >= 100.0);
                    }
                }
            }
        }
        let injections = run["injections"].as_array().unwrap();
        assert_eq!(injections.len(), 4);
        for (injection, (name, port)) in injections.iter().zip([
            ("delay", 41001),
            ("request-duplicate", 41002),
            ("response-duplicate", 41001),
            ("reorder", 41002),
        ]) {
            assert_eq!(injection["phase"], name);
            assert_eq!(injection["destination_port"], port);
            assert_eq!(injection["rules_removed"], true);
            let queues: Vec<_> = injection["queues"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|q| q["kind"] == "netem")
                .collect();
            assert_eq!(queues.len(), 1);
            let q = queues[0];
            assert_eq!(q["parent"], "1:3");
            assert_eq!(q["handle"], "30:");
            assert_eq!(q["drops"], 0);
            assert_eq!(q["qlen"], 0);
            assert_eq!(
                q["packets"],
                if name.contains("duplicate") { 16 } else { 8 }
            );
            assert_eq!(q["options"]["limit"], 128);
            if name.contains("duplicate") {
                assert_eq!(q["options"]["duplicate"]["duplicate"], 1);
            } else {
                assert_eq!(q["options"]["delay"]["delay"], 0.12);
            }
            if name == "reorder" {
                assert_eq!(q["options"]["gap"], 2);
                assert_eq!(q["options"]["reorder"]["reorder"], 1);
            }
            let mut protocols = std::collections::BTreeSet::new();
            for filter in injection["filters"].as_array().unwrap() {
                if filter.get("options").is_none() {
                    continue;
                }
                assert_eq!(filter["kind"], "flower");
                assert!(protocols.insert(filter["protocol"].as_str().unwrap()));
                assert_eq!(filter["options"]["classid"], "1:3");
                assert_eq!(filter["options"]["keys"]["ip_proto"], "udp");
                assert_eq!(filter["options"]["keys"]["dst_port"], port);
            }
            assert_eq!(protocols, std::collections::BTreeSet::from(["ip", "ipv6"]));
        }
    }
    assert_eq!(ids.len(), 3);
    assert_eq!(proof["cleanup"]["docker_inventory_restored"], true);
    assert_eq!(
        proof["cleanup"]["network_namespace_inventory_restored"],
        true
    );
    assert_eq!(proof["cleanup"]["owned_cgroups_remaining"], 0);
}

#[test]
fn product_udp_network_loss_proof_keeps_delivery_and_capture_loss_distinct() {
    let proof: serde_json::Value = serde_json::from_str(&read_repo_file(
        "docs/fixtures/gewyvern_product_udp_network_loss_linux_x86_64_20261120.json",
    ))
    .unwrap();
    assert_eq!(proof["release_artifact"], false);
    assert_eq!(proof["status_maturity_promoted"], false);
    let runs = proof["runs"].as_array().unwrap();
    assert_eq!(runs.len(), 3);
    let mut ids = std::collections::BTreeSet::new();
    for run in runs {
        for flag in [
            "ok",
            "production_cli",
            "same_socket_recovery",
            "packet_multiset_matches",
            "replay_identical",
            "hooks_detached",
            "owned_resources_removed",
        ] {
            assert_eq!(run[flag], true);
        }
        for flag in [
            "validation_capture_used",
            "host_network_changed",
            "product_cause_classifier_claim",
        ] {
            assert_eq!(run[flag], false);
        }
        assert_eq!(run["selected_requests"], 10);
        assert_eq!(run["successful_exchanges"], 6);
        assert_eq!(run["client_timeouts"], 4);
        assert_eq!(run["tc_drops"], 4);
        assert_eq!(run["facts"], 32);
        let status: gewyvern::live_capture::CaptureSnapshot =
            serde_json::from_value(run["capture"].clone()).unwrap();
        assert!(
            status.final_accounted
                && status.reconciles()
                && !status.incomplete
                && !status.has_loss()
        );
        assert_eq!(status.state, gewyvern::live_capture::CaptureState::Stopped);
        assert_eq!(status.retained, 32);
        assert!(ids.insert(status.run_id));
        let oracles = run["oracles"].as_array().unwrap();
        assert_eq!(oracles.len(), 2);
        assert_ne!(oracles[0]["namespace"], oracles[1]["namespace"]);
        for (oracle, role) in oracles.iter().zip(["client", "server"]) {
            assert_eq!(oracle["role"], role);
            assert_eq!(oracle["same_sockets_all_phases"], true);
            let phases = oracle["phases"].as_array().unwrap();
            assert_eq!(phases.len(), 5);
            for (phase, name) in phases.iter().zip([
                "baseline",
                "request-loss",
                "request-recovery",
                "response-loss",
                "response-recovery",
            ]) {
                assert_eq!(phase["phase"], name);
                let observations = phase["observations"].as_array().unwrap();
                assert_eq!(observations.len(), 2);
                for (family, observation) in observations.iter().enumerate() {
                    let timeout =
                        name == "request-loss" || (role == "client" && name == "response-loss");
                    assert_eq!(observation["family"], if family == 0 { 4 } else { 6 });
                    assert_eq!(observation["cookie"], oracle["cookies"][family]);
                    assert_eq!(observation["timeout"], timeout);
                    assert_eq!(observation["received"], !timeout);
                    assert_eq!(observation["sent"], role == "client" || !timeout);
                    assert_eq!(observation["length"], 32);
                }
            }
        }
        let injections = run["injections"].as_array().unwrap();
        assert_eq!(injections.len(), 2);
        for (injection, (phase, port)) in injections
            .iter()
            .zip([("request-loss", 41002), ("response-loss", 41001)])
        {
            assert_eq!(injection["phase"], phase);
            assert_eq!(injection["destination_port"], port);
            assert_eq!(injection["rules_removed"], true);
            let mut protocols = std::collections::BTreeSet::new();
            for filter in injection["filters"].as_array().unwrap() {
                let Some(actions) = filter
                    .pointer("/options/actions")
                    .and_then(serde_json::Value::as_array)
                else {
                    continue;
                };
                assert_eq!(filter["kind"], "flower");
                assert!(protocols.insert(filter["protocol"].as_str().unwrap()));
                assert_eq!(filter["options"]["keys"]["dst_port"], port);
                assert_eq!(filter["options"]["keys"]["ip_proto"], "udp");
                assert_eq!(actions.len(), 1);
                assert_eq!(actions[0]["kind"], "gact");
                assert_eq!(actions[0]["control_action"]["type"], "drop");
                assert_eq!(actions[0]["stats"]["packets"], 1);
                assert_eq!(actions[0]["stats"]["drops"], 1);
            }
            assert_eq!(protocols, std::collections::BTreeSet::from(["ip", "ipv6"]));
        }
    }
    assert_eq!(ids.len(), 3);
    let lifecycle = proof["lifecycle_regression"]["cases"].as_array().unwrap();
    assert_eq!(proof["lifecycle_regression"]["ok"], true);
    for name in ["kernel_overflow_and_resume", "userspace_budget"] {
        let case = lifecycle.iter().find(|case| case["case"] == name).unwrap();
        let status: gewyvern::live_capture::CaptureSnapshot =
            serde_json::from_value(case["snapshot"].clone()).unwrap();
        assert!(
            status.final_accounted && status.reconciles() && status.incomplete && status.has_loss()
        );
    }
    assert_eq!(proof["cleanup"]["docker_inventory_restored"], true);
    assert_eq!(
        proof["cleanup"]["network_namespace_inventory_restored"],
        true
    );
    assert_eq!(proof["cleanup"]["owned_cgroups_remaining"], 0);
}

#[test]
fn product_udp_network_proof_requires_namespace_separation_and_real_fragmentation() {
    let proof: serde_json::Value = serde_json::from_str(&read_repo_file(
        "docs/fixtures/gewyvern_product_udp_network_linux_x86_64_20261120.json",
    ))
    .unwrap();
    assert_eq!(proof["release_artifact"], false);
    assert_eq!(proof["status_maturity_promoted"], false);
    assert_eq!(proof["results"]["retained_packet_facts"], 360);
    let runs = proof["runs"].as_array().unwrap();
    assert_eq!(runs.len(), 3);
    let mut ids = std::collections::BTreeSet::new();
    for run in runs {
        assert_eq!(run["ok"], true);
        assert_eq!(run["production_cli"], true);
        assert_eq!(run["validation_capture_used"], false);
        assert_eq!(run["host_network_changed"], false);
        assert_eq!(run["owned_resources_removed"], true);
        let cases = run["cases"].as_array().unwrap();
        assert_eq!(cases.len(), 2);
        for (case, fragmented) in cases.iter().zip([false, true]) {
            let lengths = if fragmented {
                vec![1473, 4096, 60000, 1, 0, 32]
            } else {
                vec![0, 1, 128, 129, 1400, 1452, 1, 0, 32]
            };
            assert_eq!(case["payload_lengths"], serde_json::json!(lengths));
            assert_eq!(case["fragmentation"], fragmented);
            assert_eq!(case["mtu"], 1500);
            for flag in [
                "ok",
                "prefix_and_lengths_match",
                "replay_identical",
                "hooks_detached",
                "owned_namespaces_removed",
                "owned_cgroups_removed",
            ] {
                assert_eq!(case[flag], true);
            }
            let namespaces = case["namespace_ids"].as_array().unwrap();
            assert_eq!(namespaces.len(), 2);
            assert_ne!(namespaces[0], namespaces[1]);
            assert!(namespaces.iter().all(|id| id.as_u64().unwrap() > 0));
            let status: gewyvern::live_capture::CaptureSnapshot =
                serde_json::from_value(case["capture"].clone()).unwrap();
            assert!(
                status.final_accounted
                    && status.reconciles()
                    && !status.incomplete
                    && !status.has_loss()
            );
            assert_eq!(status.state, gewyvern::live_capture::CaptureState::Stopped);
            assert_eq!(status.retained, lengths.len() as u64 * 8);
            assert_eq!(case["facts"], status.retained);
            assert!(ids.insert(status.run_id));
            let oracles = case["oracles"].as_array().unwrap();
            assert_eq!(oracles.len(), 2);
            assert_ne!(oracles[0]["namespace"], oracles[1]["namespace"]);
            assert_eq!(oracles[0]["ifindex"], oracles[1]["ifindex"]);
            let mut cookies = std::collections::BTreeSet::new();
            for (oracle, role) in oracles.iter().zip(["client", "server"]) {
                assert_eq!(oracle["role"], role);
                assert_eq!(oracle["native_io_verified"], true);
                assert!(oracle["ifindex"].as_u64().unwrap() > 0);
                let sockets = oracle["cookies"].as_array().unwrap();
                assert_eq!(sockets.len(), 2);
                for socket in sockets {
                    assert!(cookies.insert(socket.as_str().unwrap()));
                }
                let observations = oracle["observations"].as_array().unwrap();
                assert_eq!(observations.len(), lengths.len() * 2);
                for (i, observation) in observations.iter().enumerate() {
                    assert_eq!(observation["family"], if i % 2 == 0 { 4 } else { 6 });
                    assert_eq!(observation["length"], lengths[i / 2]);
                    assert_eq!(observation["captured_prefix_limit"], 128);
                    assert_eq!(observation["full_native_io"], true);
                }
                for key in [
                    "IpFragCreates",
                    "Ip6FragCreates",
                    "IpReasmOKs",
                    "Ip6ReasmOKs",
                ] {
                    assert_eq!(
                        oracle["fragment_counters_delta"][key].as_u64().unwrap() > 0,
                        fragmented
                    );
                }
                for key in [
                    "IpFragFails",
                    "Ip6FragFails",
                    "IpReasmFails",
                    "Ip6ReasmFails",
                ] {
                    assert_eq!(oracle["fragment_counters_delta"][key], 0);
                }
            }
        }
    }
    assert_eq!(ids.len(), 6);
    assert_eq!(proof["cleanup"]["docker_inventory_restored"], true);
    assert_eq!(
        proof["cleanup"]["network_namespace_inventory_restored"],
        true
    );
    assert_eq!(proof["cleanup"]["owned_cgroups_remaining"], 0);
}

#[test]
fn product_udp_boundary_proof_keeps_prefix_limits_roles_and_scope_truthful() {
    let proof: serde_json::Value = serde_json::from_str(&read_repo_file(
        "docs/fixtures/gewyvern_product_udp_boundaries_linux_x86_64_20261120.json",
    ))
    .unwrap();
    assert_eq!(proof["release_artifact"], false);
    assert_eq!(proof["status_maturity_promoted"], false);
    let runs = proof["runs"].as_array().unwrap();
    assert_eq!(runs.len(), 3);
    let mut ids = std::collections::BTreeSet::new();
    for run in runs {
        assert_eq!(run["ok"], true);
        assert_eq!(run["production_cli"], true);
        assert_eq!(run["validation_capture_used"], false);
        assert_eq!(run["native_peers_not_protocol_servers"], true);
        assert_eq!(run["owned_resources_removed"], true);
        assert!(run["loopback_mtu"].as_u64().unwrap() >= 60048);
        assert_eq!(
            run["payload_lengths"],
            serde_json::json!([
                0, 1, 2, 3, 4, 127, 128, 129, 512, 1400, 4096, 60000, 1, 0, 32
            ])
        );
        let cases = run["cases"].as_array().unwrap();
        assert_eq!(cases.len(), 4);
        for (case, mode) in cases
            .iter()
            .zip(["connected", "unconnected", "descendant", "server"])
        {
            assert_eq!(case["mode"], mode);
            for flag in [
                "ok",
                "prefix_and_lengths_match",
                "replay_identical",
                "hooks_detached",
                "owned_cgroups_removed",
            ] {
                assert_eq!(case[flag], true);
            }
            assert_eq!(case["full_payload_claim_above_128"], false);
            assert_eq!(case["facts"], 60);
            let status: gewyvern::live_capture::CaptureSnapshot =
                serde_json::from_value(case["capture"].clone()).unwrap();
            assert_eq!(status.retained, 60);
            assert!(
                status.final_accounted
                    && status.reconciles()
                    && !status.incomplete
                    && !status.has_loss()
            );
            assert_eq!(status.state, gewyvern::live_capture::CaptureState::Stopped);
            assert!(ids.insert(status.run_id));
            let workload = case["workload_scope"].as_str().unwrap();
            assert_eq!(workload.ends_with("/workload"), mode == "descendant");
            let sockets = case["selected_cookies"].as_array().unwrap();
            assert_eq!(sockets.len(), 2);
            assert_ne!(sockets[0], sockets[1]);
            let observations = case["observations"].as_array().unwrap();
            assert_eq!(observations.len(), 30);
            for (i, o) in observations.iter().enumerate() {
                let length = run["payload_lengths"][i / 2].as_u64().unwrap();
                assert_eq!(o["length"], length);
                assert_eq!(o["family"], if i % 2 == 0 { 4 } else { 6 });
                assert_eq!(o["captured_bytes"], length.min(128));
                assert_eq!(o["full_payload_captured"], length <= 128);
                assert_eq!(o["cookie"], sockets[i % 2]);
            }
            let excluded = case["excluded"].as_array().unwrap();
            assert_eq!(excluded.len(), if mode == "server" { 0 } else { 4 });
            for o in excluded {
                assert!(!sockets.contains(&o["cookie"]));
            }
            if mode == "server" {
                assert_eq!(case["capture_role"], "bound_unconnected_server");
                for family in [4, 6] {
                    let ports: std::collections::BTreeSet<_> = observations
                        .iter()
                        .filter(|o| o["family"] == family)
                        .map(|o| o["remote_port"].as_u64().unwrap())
                        .collect();
                    assert_eq!(ports.len(), 2);
                }
            }
        }
    }
    assert_eq!(ids.len(), 12);
    assert_eq!(proof["cleanup"]["docker_inventory_restored"], true);
    assert_eq!(proof["cleanup"]["owned_cgroups_remaining"], 0);
}

#[test]
fn product_management_udp_proof_requires_all_packages_and_negative_outcomes() {
    let proof: serde_json::Value = serde_json::from_str(&read_repo_file(
        "docs/fixtures/gewyvern_product_management_udp_linux_x86_64_20261113.json",
    ))
    .unwrap();
    assert_eq!(proof["release_artifact"], false);
    assert_eq!(proof["status_maturity_promoted"], false);
    let runs = proof["runs"].as_array().unwrap();
    assert_eq!(runs.len(), 9);
    let mut modes = std::collections::BTreeMap::new();
    let mut ids = std::collections::BTreeSet::new();
    for run in runs {
        assert_eq!(run["ok"], true);
        assert_eq!(run["production_cli"], true);
        assert_eq!(run["validation_capture_used"], false);
        assert_eq!(run["owned_resources_removed"], true);
        let mode = run["mode"].as_str().unwrap();
        *modes.entry(mode).or_insert(0) += 1;
        let slices: Vec<_> = if mode == "production-ntp" {
            let phases = run["phases"].as_array().unwrap();
            assert_eq!(phases.len(), 2);
            assert_eq!(phases[0]["local_reference"], false);
            assert_eq!(phases[1]["local_reference"], true);
            phases.iter().collect()
        } else {
            vec![run]
        };
        for slice in slices {
            assert_eq!(slice["target"]["internal_network"], true);
            assert_eq!(slice["target"]["published_ports"], false);
            assert_eq!(slice["target"]["host_mounts"], false);
            assert_eq!(slice["neighbor_socket_created_outside_scope"], true);
            let sockets = slice["selected_sockets"].as_array().unwrap();
            assert_eq!(sockets.len(), 2);
            assert_ne!(sockets[0]["cookie"], sockets[1]["cookie"]);
            for socket in sockets {
                assert_ne!(socket["cookie"], slice["excluded_neighbor_cookie"]);
            }
            let packages = slice["packages"].as_array().unwrap();
            assert_eq!(
                packages.len(),
                if mode == "production-stun" { 2 } else { 3 }
            );
            for p in packages {
                for flag in [
                    "production_cli",
                    "outside_cgroup_neighbor_excluded",
                    "full_payload_multiset_matches",
                    "replay_identical",
                    "packet_only",
                    "hooks_detached",
                ] {
                    assert_eq!(p[flag], true);
                }
                assert_eq!(p["validation_capture_used"], false);
                assert_eq!(p["process_attribution"], false);
                let snapshot: gewyvern::live_capture::CaptureSnapshot =
                    serde_json::from_value(p["capture"].clone()).unwrap();
                assert!(
                    snapshot.final_accounted
                        && snapshot.reconciles()
                        && !snapshot.incomplete
                        && !snapshot.has_loss()
                );
                assert_eq!(
                    snapshot.state,
                    gewyvern::live_capture::CaptureState::Stopped
                );
                assert!(ids.insert(snapshot.run_id));
                let o = p["observations"].as_array().unwrap();
                let (queries, facts, timeout) = match mode {
                    "production-snmp" => (7, 13, 4),
                    "production-ntp" => (5, 9, 2),
                    "production-stun" => (6, 11, 0),
                    _ => panic!("unexpected product campaign"),
                };
                assert_eq!(o.len(), queries);
                assert_eq!(p["facts"], facts);
                assert_eq!(snapshot.retained, facts);
                for (i, observation) in o.iter().enumerate() {
                    assert_eq!(observation["timeout"], i == timeout);
                }
                if mode == "production-snmp" {
                    assert_eq!(o[3]["detail"]["no_such_object"], true);
                    assert_eq!(o[4]["response_phase_expected"], false);
                } else if mode == "production-ntp" {
                    assert_eq!(slice["target"]["clock_control_disabled"], true);
                    assert_eq!(slice["target"]["sys_time_capability"], false);
                    assert_eq!(slice["target"]["external_time_sources"], false);
                    assert_eq!(o[2]["request_phase_expected"], false);
                    assert_eq!(
                        o[0]["detail"]["reply"]["leap"],
                        if slice["local_reference"] == true {
                            0
                        } else {
                            3
                        }
                    );
                    if p["entry"] == "sync" && slice["local_reference"] == false {
                        assert_eq!(p["phases"]["receive_sync_response"], serde_json::json!([]));
                    }
                } else {
                    assert_eq!(slice["target"]["turn_relay_enabled"], false);
                    assert_eq!(o[0]["request_phase_expected"], false);
                    assert_eq!(o[2]["detail"]["reply"]["error_code"], 420);
                    assert!(o[1]["detail"]["reply"]["mapped_address"].is_string());
                }
            }
        }
    }
    assert_eq!(
        modes,
        std::collections::BTreeMap::from([
            ("production-snmp", 3),
            ("production-ntp", 3),
            ("production-stun", 3)
        ])
    );
    assert_eq!(ids.len(), 33);
    assert_eq!(proof["cleanup"]["docker_inventory_restored"], true);
    assert_eq!(proof["cleanup"]["owned_cgroups_remaining"], 0);
}

#[test]
fn product_dns_proof_requires_real_cli_bytes_both_families_and_target_quirk() {
    let proof: serde_json::Value = serde_json::from_str(&read_repo_file(
        "docs/fixtures/gewyvern_product_dns_linux_x86_64_20261113.json",
    ))
    .unwrap();
    assert_eq!(proof["release_artifact"], false);
    assert_eq!(proof["status_maturity_promoted"], false);
    let runs = proof["runs"].as_array().unwrap();
    assert_eq!(runs.len(), 6);
    let mut families = std::collections::BTreeMap::new();
    let mut ids = std::collections::BTreeSet::new();
    for run in runs {
        for flag in [
            "ok",
            "production_cli",
            "internal_network",
            "pinned_target_truncation_alternates",
            "neighbor_socket_created_outside_scope",
            "owned_resources_removed",
        ] {
            assert_eq!(run[flag], true);
        }
        for flag in ["validation_capture_used", "published_ports"] {
            assert_eq!(run[flag], false);
        }
        let family = run["ip_version"].as_u64().unwrap();
        assert!([4, 6].contains(&family));
        *families.entry(family).or_insert(0) += 1;
        let sockets = run["selected_sockets"].as_array().unwrap();
        assert_eq!(sockets.len(), 2);
        assert_ne!(sockets[0]["cookie"], sockets[1]["cookie"]);
        for socket in sockets {
            assert_ne!(socket["cookie"], run["excluded_neighbor_cookie"]);
        }
        let packages = run["packages"].as_array().unwrap();
        assert_eq!(packages.len(), 2);
        assert_eq!(packages[0]["entry"], "udp");
        assert_eq!(packages[1]["entry"], "error");
        for package in packages {
            for flag in [
                "replay_identical",
                "full_payload_multiset_matches",
                "packet_only",
            ] {
                assert_eq!(package[flag], true);
            }
            assert_eq!(package["process_attribution"], false);
            assert_eq!(package["excluded_neighbor_reply"]["rcode"], 3);
            let observations = package["observations"].as_array().unwrap();
            assert_eq!(observations.len(), 10);
            let expected_codes = [
                Some(0),
                Some(1),
                Some(2),
                Some(3),
                Some(5),
                Some(0),
                Some(0),
                None,
                Some(0),
                Some(0),
            ];
            let mut replies = 0;
            for (i, observation) in observations.iter().enumerate() {
                assert_eq!(observation["reply"]["rcode"].as_u64(), expected_codes[i]);
                assert_eq!(observation["timeout"], i == 7);
                let count = observation["response_count"].as_u64().unwrap();
                assert_eq!(count == 0, i == 7);
                replies += count;
            }
            assert_eq!(observations[5]["reply"]["truncated"], true);
            assert_eq!(observations[6]["reply"]["truncated"], false);
            assert_eq!(
                observations[6]["reply"]["addresses"],
                serde_json::json!([[192, 0, 2, 53]])
            );
            let snapshot: gewyvern::live_capture::CaptureSnapshot =
                serde_json::from_value(package["capture"].clone()).unwrap();
            assert!(
                snapshot.final_accounted
                    && snapshot.reconciles()
                    && !snapshot.incomplete
                    && !snapshot.has_loss()
            );
            assert_eq!(
                snapshot.state,
                gewyvern::live_capture::CaptureState::Stopped
            );
            assert_eq!(snapshot.retained, 10 + replies);
            assert_eq!(package["facts"], snapshot.retained);
            assert!(ids.insert(snapshot.run_id));
        }
    }
    assert_eq!(families, std::collections::BTreeMap::from([(4, 3), (6, 3)]));
    assert_eq!(proof["cleanup"]["docker_inventory_restored"], true);
    assert_eq!(proof["cleanup"]["owned_cgroups_remaining"], 0);
}

#[test]
fn systemd_capture_proof_requires_manager_restarts_and_bounded_failure() {
    let proof: serde_json::Value = serde_json::from_str(&read_repo_file(
        "docs/fixtures/gewyvern_systemd_udp_linux_x86_64_20261113.json",
    ))
    .unwrap();
    assert_eq!(proof["release_artifact"], false);
    assert_eq!(proof["status_maturity_promoted"], false);
    assert_eq!(proof["reproduced_bug"]["observed_restart_count"], 10);
    let runs = proof["runs"].as_array().unwrap();
    assert_eq!(runs.len(), 3);
    let mut ids = std::collections::BTreeSet::new();
    for run in runs {
        for flag in [
            "ok",
            "systemd_unit_executed",
            "generated_unit_unchanged",
            "automatic_restart_verified",
            "tls_pinned_ca",
            "owned_units_removed",
            "owned_cgroup_removed",
        ] {
            assert_eq!(run[flag], true, "{flag}");
        }
        for flag in [
            "native_activation_entrypoint_executed",
            "boot_enablement",
            "host_reboot",
        ] {
            assert_eq!(run[flag], false, "{flag}");
        }
        assert_eq!(run["operator_profile"], "test");
        let cases = run["cases"].as_array().unwrap();
        assert_eq!(cases.len(), 7);
        let mut names = std::collections::BTreeSet::new();
        for case in cases {
            let name = case["case"].as_str().unwrap();
            assert!(names.insert(name));
            let snapshot: gewyvern::live_capture::CaptureSnapshot =
                serde_json::from_value(case["snapshot"].clone()).unwrap();
            assert!(snapshot.final_accounted && snapshot.reconciles());
            assert!(ids.insert(snapshot.run_id.clone()));
            assert_eq!(
                snapshot.state,
                gewyvern::live_capture::CaptureState::Stopped
            );
            if let Some(failed) = case.get("failed_snapshot") {
                let failed: gewyvern::live_capture::CaptureSnapshot =
                    serde_json::from_value(failed.clone()).unwrap();
                assert_eq!(failed.state, gewyvern::live_capture::CaptureState::Failed);
                assert!(failed.incomplete && failed.final_accounted && failed.reconciles());
                assert_ne!(failed.run_id, snapshot.run_id);
                assert_eq!(case["manual_restart_after_repair"], false);
                assert_eq!(case["failure"]["SubState"], "auto-restart");
            }
            match name {
                "systemd_start_and_graceful_stop" => {
                    assert_eq!(snapshot.retained, 64);
                    assert!(case["tls_observed_facts"].as_u64().unwrap() > 0);
                    assert_eq!(case["no_restart_after_stop"], true);
                    assert_eq!(case["properties"]["PrivateTmp"], "yes");
                    assert_eq!(case["properties"]["ProtectSystem"], "strict");
                    assert_eq!(case["properties"]["NoNewPrivileges"], "yes");
                }
                "sigkill_automatic_restart" => {
                    assert_ne!(case["old_run_id"], case["new_run_id"]);
                    assert_eq!(case["new_run_id"], snapshot.run_id);
                    assert_eq!(case["old_final_counters_available"], false);
                    assert_eq!(case["properties"]["NRestarts"], "1");
                    assert_eq!(snapshot.retained, 32);
                }
                "persistent_failure_bounded_and_operator_reset" => {
                    assert_eq!(case["limit"]["ActiveState"], "failed");
                    assert_eq!(case["limit"]["NRestarts"], "5");
                    assert_eq!(case["limit"]["StartLimitBurst"], "5");
                    assert_eq!(case["limit"]["StartLimitIntervalUSec"], "1min");
                    assert_eq!(case["start_limit_logged"], true);
                    assert_eq!(case["manual_reset_required"], true);
                    assert_eq!(snapshot.retained, 32);
                }
                "accounted_loss_no_restart_loop" => {
                    assert_eq!(snapshot.userspace_dropped, 63);
                    assert!(snapshot.incomplete);
                    assert_eq!(case["properties"]["ExecMainStatus"], "3");
                    assert_eq!(case["properties"]["Result"], "success");
                    assert_eq!(case["no_restart"], true);
                }
                "tls_repair_automatic_recovery"
                | "output_repair_automatic_recovery"
                | "scope_recreation_automatic_recovery" => assert_eq!(snapshot.retained, 32),
                _ => panic!("unexpected systemd case {name}"),
            }
            if name != "accounted_loss_no_restart_loop" {
                assert!(!snapshot.incomplete && !snapshot.has_loss());
            }
        }
    }
    for flag in [
        "docker_inventory_restored",
        "preexisting_failed_units_unchanged",
    ] {
        assert_eq!(proof["cleanup"][flag], true);
    }
    assert_eq!(proof["cleanup"]["owned_units_remaining"], 0);
    assert_eq!(proof["cleanup"]["owned_cgroups_remaining"], 0);
}

#[test]
fn installed_capture_proof_preserves_tls_scope_and_supervisor_boundaries() {
    let proof: serde_json::Value = serde_json::from_str(&read_repo_file(
        "docs/fixtures/gewyvern_installed_udp_linux_x86_64_20261113.json",
    ))
    .unwrap();
    assert_eq!(proof["release_artifact"], false);
    assert_eq!(proof["status_maturity_promoted"], false);
    assert_eq!(proof["leserpent_ui_plan_selection"], false);
    assert_eq!(proof["systemd_activation_executed"], false);
    let runs = proof["runs"].as_array().unwrap();
    assert_eq!(runs.len(), 3);
    let mut ids = std::collections::BTreeSet::new();
    for run in runs {
        assert_eq!(run["ok"], true);
        assert_eq!(run["real_installed_binary"], true);
        assert_eq!(run["real_tls"], true);
        assert_eq!(run["owned_cgroup_removed"], true);
        assert_eq!(run["systemd_unit_executed"], false);
        assert_eq!(run["operator_profile"], "test");
        let cases = run["cases"].as_array().unwrap();
        assert_eq!(cases.len(), 8);
        for case in cases {
            if let Some(value) = case.get("snapshot") {
                let snapshot: gewyvern::live_capture::CaptureSnapshot =
                    serde_json::from_value(value.clone()).unwrap();
                assert!(snapshot.final_accounted && snapshot.reconciles());
                assert!(ids.insert(snapshot.run_id));
                match case["case"].as_str().unwrap() {
                    "tls_authenticated_dual_stack_capture" => {
                        assert_eq!(snapshot.kernel.matched, 64);
                        assert!(!snapshot.incomplete);
                        assert_eq!(case["missing_token_status"], 403);
                        assert_eq!(case["wrong_token_status"], 403);
                        assert_eq!(case["wrong_ca_rejected"], true);
                    }
                    "installed_sigkill_restart" => {
                        assert_eq!(snapshot.kernel.matched, 32);
                        assert!(!snapshot.incomplete);
                        assert_eq!(case["old_final_counters_available"], false);
                    }
                    "installed_loss_exit_code_preserved" => {
                        assert_eq!(case["exit_code"], 3);
                        assert_eq!(snapshot.userspace_dropped, 63);
                        assert!(snapshot.incomplete);
                    }
                    _ => {
                        assert_eq!(snapshot.state, gewyvern::live_capture::CaptureState::Failed);
                        assert!(snapshot.incomplete);
                    }
                }
            } else {
                assert_eq!(case["ok"], true);
            }
        }
    }
    assert_eq!(proof["cleanup"]["docker_inventory_restored"], true);
    assert_eq!(proof["cleanup"]["owned_cgroups_remaining"], 0);
}

#[test]
fn production_udp_proof_accounts_loss_without_claiming_unbounded_capture() {
    let proof: serde_json::Value = serde_json::from_str(&read_repo_file(
        "docs/fixtures/gewyvern_production_udp_linux_x86_64_20261113.json",
    ))
    .unwrap();
    assert_eq!(proof["release_artifact"], false);
    assert_eq!(proof["status_maturity_promoted"], false);
    assert_eq!(proof["automatic_product_cli_attachment"], true);
    assert_eq!(proof["cross_window_transaction_continuity"], false);
    assert_eq!(proof["installed_tls_service_capture_selection"], false);
    let runs = proof["runs"].as_array().unwrap();
    assert_eq!(runs.len(), 3);
    let mut run_ids = std::collections::BTreeSet::new();
    for run in runs {
        assert_eq!(run["ok"], true);
        assert_eq!(run["real_production_binary"], true);
        assert_eq!(run["validation_capture_used"], false);
        assert_eq!(run["owned_cgroup_removed"], true);
        assert_eq!(run["no_pinned_objects"], true);
        let cases = run["cases"].as_array().unwrap();
        assert_eq!(cases.len(), 9);
        for case in cases {
            if case["case"] == "sigkill_detaches_unpinned_links" {
                assert_eq!(case["ok"], true);
                assert_eq!(case["final_counters_available"], false);
                continue;
            }
            let snapshot: gewyvern::live_capture::CaptureSnapshot =
                serde_json::from_value(case["snapshot"].clone()).unwrap();
            assert!(snapshot.final_accounted && snapshot.reconciles());
            assert!(run_ids.insert(snapshot.run_id));
            match case["case"].as_str().unwrap() {
                "service_api_sigterm_and_exclusion" => {
                    assert!(!snapshot.incomplete);
                    assert_eq!(case["running_history_snapshots"], 0);
                    assert_eq!(case["terminal_history_snapshots"], 1);
                }
                "kernel_overflow_and_resume" => {
                    assert!(snapshot.kernel.ring_dropped > 0 && snapshot.incomplete);
                    assert_eq!(snapshot.kernel.matched, 10016);
                    assert_eq!(snapshot.decode_rejected, 0);
                }
                "userspace_budget" => {
                    assert_eq!(snapshot.userspace_dropped, 63);
                    assert!(snapshot.incomplete);
                }
                "output_failure_detaches" | "scope_removal_stops_capture" => {
                    assert_eq!(snapshot.state, gewyvern::live_capture::CaptureState::Failed);
                    assert!(snapshot.incomplete);
                }
                _ => assert!(!snapshot.incomplete),
            }
        }
    }
    let first_service = runs[0]["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["case"] == "service_api_sigterm_and_exclusion")
        .unwrap();
    assert_eq!(first_service["snapshot"]["kernel"]["matched"], "12000");
    assert!(first_service["nonempty_windows"].as_u64().unwrap() >= 100);
    assert_eq!(proof["cleanup"]["docker_inventory_restored"], true);
    assert_eq!(proof["cleanup"]["owned_cgroups_remaining"], 0);
    assert_eq!(proof["cleanup"]["owned_compiler_directories_remaining"], 0);
}

#[test]
fn ipv6_product_ingest_proof_does_not_claim_automatic_production_capture() {
    let proof: serde_json::Value = serde_json::from_str(&read_repo_file(
        "docs/fixtures/gewyvern_ipv6_product_ingest_linux_x86_64_20261113.json",
    ))
    .unwrap();
    assert_eq!(proof["release_artifact"], false);
    assert_eq!(proof["status_maturity_promoted"], false);
    assert_eq!(proof["automatic_production_probe_attachment"], false);
    assert_eq!(proof["continuous_production_collector"], false);
    assert_eq!(proof["reproduced_bug"]["before_fix_exit_code"], 101);
    assert_eq!(proof["ipv4_regressions"]["dns"]["ok"], true);
    assert_eq!(proof["ipv4_regressions"]["stun"]["ok"], true);
    let runs = proof["runs"].as_array().unwrap();
    assert_eq!(runs.len(), 3);
    let mut targets = std::collections::BTreeSet::new();
    let mut sessions = 0;
    for run in runs {
        let capture = &run["capture"];
        assert_eq!(capture["ok"], true);
        assert_eq!(capture["ip_version"], 6);
        assert_eq!(capture["ipv6_only"], true);
        assert_eq!(
            capture["egress_counts"],
            serde_json::json!({"total":9,"dropped":0})
        );
        assert_eq!(
            capture["ingress_counts"],
            serde_json::json!({"total":10,"dropped":0})
        );
        assert_eq!(capture["owned_resources_removed"], true);
        assert!(targets.insert(capture["container_id"].as_str().unwrap()));
        let ingest = &run["ingest"];
        assert_eq!(ingest["ok"], true);
        assert_eq!(ingest["automatic_production_probe_attachment"], false);
        assert_eq!(ingest["continuous_production_collector"], false);
        let items = ingest["sessions"].as_array().unwrap();
        assert_eq!(items.len(), 6);
        let mut combinations = std::collections::BTreeSet::new();
        for item in items {
            sessions += 1;
            assert_eq!(item["facts"], 19);
            assert_eq!(item["flows"], 2);
            assert_eq!(item["l3_proto"], 0x86dd);
            assert_eq!(item["process_attribution"], false);
            assert_eq!(item["ingest_trust_mode"], "unverified-local");
            for check in [
                "default_fragment_plan",
                "replay_identical",
                "phase_evidence_matches_kernel_campaign",
                "malformed_input_rejected_then_recovered",
            ] {
                assert_eq!(item[check], true, "{check}");
            }
            combinations.insert((
                item["package"].as_str().unwrap(),
                item["transport"].as_str().unwrap(),
            ));
        }
        for package in ["udp", "error"] {
            for transport in ["unix", "tcp4", "tcp6"] {
                assert!(combinations.contains(&(package, transport)));
            }
        }
    }
    assert_eq!(sessions, 18);
    assert_eq!(proof["totals"]["successful_cli_sessions"], sessions);
    assert_eq!(proof["totals"]["rejected_input_recovery_checks"], sessions);
    for source in [
        "src/packet_capture.rs",
        "src/socket_input/unix_socket.rs",
        "tests/ipv6_capture_ingest_tdd.rs",
    ] {
        assert_eq!(proof["source_sha256"][source].as_str().unwrap().len(), 64);
    }
}

#[test]
fn ipv6_dns_proof_preserves_family_replay_and_ipv4_regressions() {
    let proof: serde_json::Value = serde_json::from_str(&read_repo_file(
        "docs/fixtures/gewyvern_ipv6_dns_linux_x86_64_20261113.json",
    ))
    .unwrap();
    assert_eq!(proof["release_artifact"], false);
    assert_eq!(proof["status_maturity_promoted"], false);
    assert_eq!(proof["execution"]["protocol_rules_changed"], false);
    assert_eq!(proof["execution"]["production_event_abi_changed"], false);
    let runs = proof["runs"].as_array().unwrap();
    assert_eq!(runs.len(), 3);
    let mut identities = std::collections::BTreeSet::new();
    let mut targets = std::collections::BTreeSet::new();
    let mut networks = std::collections::BTreeSet::new();
    let (mut requests, mut responses, mut timeouts, mut replays) = (0, 0, 0, 0);
    for run in runs {
        assert_eq!(run["ok"], true);
        assert_eq!(run["schema_version"], 2);
        assert_eq!(run["capture_event_schema"], 2);
        assert_eq!(run["ip_version"], 6);
        assert_eq!(run["ipv6_only"], true);
        assert_eq!(run["query_type"], "A");
        assert_eq!(run["internal_network"], true);
        assert_eq!(run["published_ports"], false);
        assert_eq!(run["owned_resources_removed"], true);
        assert!(targets.insert(run["container_id"].as_str().unwrap()));
        assert!(networks.insert(run["network_id"].as_str().unwrap()));
        let source: std::net::Ipv6Addr = run["source_address"].as_str().unwrap().parse().unwrap();
        let target: std::net::Ipv6Addr = run["target_address"].as_str().unwrap().parse().unwrap();
        assert!(source.is_unique_local() && target.is_unique_local());
        assert_ne!(source, target);
        assert_eq!(u128::from(source) >> 64, u128::from(target) >> 64);
        assert_eq!(
            run["egress_counts"],
            serde_json::json!({"total":9,"dropped":0})
        );
        assert_eq!(
            run["ingress_counts"],
            serde_json::json!({"total":10,"dropped":0})
        );
        requests += run["egress_counts"]["total"].as_u64().unwrap();
        responses += run["ingress_counts"]["total"].as_u64().unwrap();
        let sockets = run["selected_sockets"].as_array().unwrap();
        assert_eq!(sockets.len(), 2);
        for socket in sockets {
            assert!(identities.insert(socket[0].as_u64().unwrap()));
        }
        assert!(identities.insert(run["unselected_neighbor_cookie"].as_u64().unwrap()));
        assert_eq!(run["unselected_neighbor_reply"]["rcode"], 3);
        let observations = run["observations"].as_array().unwrap();
        assert_eq!(observations.len(), 9);
        for (i, observation) in observations.iter().enumerate() {
            assert_eq!(
                observation["query_sha256"],
                observation["captured_query_sha256"]
            );
            assert_eq!(
                observation["client_response_sha256"],
                observation["captured_response_sha256"]
            );
            assert_eq!(observation["client_reply"], observation["captured_reply"]);
            assert_eq!(observation["timeout"], i == 6);
            assert_eq!(observation["cookie"], sockets[usize::from(i == 8)][0]);
            assert_eq!(
                observation["response_count"],
                [1, 2, 1, 1, 2, 1, 0, 1, 1][i]
            );
            if i == 6 {
                timeouts += 1;
                assert!(observation["client_reply"].is_null());
                assert!(observation["elapsed_us"].as_u64().unwrap() >= 300_000);
                continue;
            }
            let reply = &observation["client_reply"];
            assert_eq!(reply["id"], 0x4411);
            assert_eq!(reply["rcode"], [0, 1, 2, 3, 5, 0, 0, 0, 0][i]);
            assert_eq!(reply["truncated"], i == 5);
            if i == 0 || i == 7 || i == 8 {
                assert_eq!(reply["addresses"], serde_json::json!([[192, 0, 2, 7]]));
            }
        }
        let packages = run["packages"].as_array().unwrap();
        assert_eq!(packages.len(), 2);
        for (i, package) in packages.iter().enumerate() {
            replays += 1;
            assert_eq!(package["l3_proto"], 0x86dd);
            assert_eq!(package["facts"], 19);
            assert_eq!(package["flows"], 2);
            assert_eq!(package["packet_only"], true);
            assert_eq!(package["process_attribution"], false);
            assert_eq!(package["replay_identical"], true);
            let expected = if i == 0 {
                serde_json::json!([sockets[0][0], sockets[1][0]])
            } else {
                serde_json::json!([sockets[0][0]])
            };
            assert_eq!(package["matched_cookies"], expected);
        }
    }
    assert_eq!((requests, responses, timeouts, replays), (27, 30, 3, 6));
    assert_eq!(proof["totals"]["selected_requests"], requests);
    assert_eq!(proof["totals"]["captured_responses"], responses);
    assert_eq!(proof["totals"]["expected_timeouts"], timeouts);
    assert_eq!(proof["totals"]["package_replays"], replays);
    assert_eq!(identities.len(), 9);
    assert_eq!(targets.len(), 3);
    assert_eq!(networks.len(), 3);
    for name in ["dns", "snmp", "ntp", "stun"] {
        assert_eq!(proof["ipv4_regressions"][name]["ok"], true);
    }
    let dns = &proof["ipv4_regressions"]["dns"];
    assert_eq!(dns["ip_version"], 4);
    assert_eq!(dns["ipv6_only"], false);
    for package in dns["packages"].as_array().unwrap() {
        assert_eq!(package["l3_proto"], 0x0800);
    }
    for field in [
        "host_resolver_changed",
        "manual_host_sysctl_configuration_changed",
        "docker_daemon_configuration_changed",
    ] {
        assert_eq!(proof["execution"][field], false);
    }
    assert_eq!(proof["cleanup"]["global_prune_used"], false);
}

#[test]
fn stun_breadth_proof_keeps_binding_candidates_distinct_from_nat_claims() {
    let proof: serde_json::Value = serde_json::from_str(&read_repo_file(
        "docs/fixtures/gewyvern_stun_linux_x86_64_20261113.json",
    ))
    .unwrap();
    assert_eq!(proof["release_artifact"], false);
    assert_eq!(proof["status_maturity_promoted"], false);
    assert_eq!(proof["execution"]["host_count"], 1);
    let runs = proof["runs"].as_array().unwrap();
    assert_eq!(runs.len(), 3);
    let mut identities = std::collections::BTreeSet::new();
    let mut targets = std::collections::BTreeSet::new();
    let (mut requests, mut responses, mut timeouts, mut replays) = (0, 0, 0, 0);
    for run in runs {
        assert_eq!(run["ok"], true);
        let campaign = &run["campaign"];
        assert_eq!(campaign["owned_resources_removed"], true);
        assert_eq!(
            campaign["egress_counts"],
            serde_json::json!({"total":6,"dropped":0})
        );
        assert_eq!(
            campaign["ingress_counts"],
            serde_json::json!({"total":5,"dropped":0})
        );
        requests += campaign["egress_counts"]["total"].as_u64().unwrap();
        responses += campaign["ingress_counts"]["total"].as_u64().unwrap();
        let target = &campaign["target"];
        assert!(targets.insert(target["container_id"].as_str().unwrap()));
        assert_eq!(target["internal_network"], true);
        for field in ["published_ports", "host_mounts", "turn_relay_enabled"] {
            assert_eq!(target[field], false);
        }
        let sockets = campaign["selected_sockets"].as_array().unwrap();
        assert_eq!(sockets.len(), 2);
        for socket in sockets {
            assert!(identities.insert(socket[0].as_u64().unwrap()));
        }
        assert!(identities.insert(campaign["neighbor_cookie"].as_u64().unwrap()));
        let observations = campaign["observations"].as_array().unwrap();
        assert_eq!(observations.len(), 6);
        for (i, observation) in observations.iter().enumerate() {
            assert_eq!(
                observation["client_request_sha256"],
                observation["captured_request_sha256"]
            );
            assert_eq!(
                observation["client_response_sha256"],
                observation["captured_response_sha256"]
            );
            assert_eq!(observation["client_reply"], observation["captured_reply"]);
            assert_eq!(observation["timeout"], i == 0);
            assert_eq!(observation["cookie"], sockets[usize::from(i == 5)][0]);
            if i == 0 {
                timeouts += 1;
                assert_eq!(observation["request_bytes"], 2);
                assert!(observation["client_reply"].is_null());
                assert!(
                    observation["end_ns"].as_u64().unwrap()
                        - observation["start_ns"].as_u64().unwrap()
                        >= 300_000_000
                );
                continue;
            }
            let reply = &observation["client_reply"];
            let transaction = reply["transaction_hex"].as_str().unwrap();
            assert_eq!(transaction.len(), 24);
            assert!(transaction.bytes().all(|b| b.is_ascii_hexdigit()));
            if i == 2 {
                assert_eq!(observation["case"], "unknown-required");
                assert_eq!(reply["error_code"], 420);
                assert_eq!(reply["unknown_attributes"], serde_json::json!([0x7777]));
                assert!(reply["mapped_address"].is_null());
            } else {
                assert!(reply["error_code"].is_null());
                let mapped: std::net::SocketAddr =
                    reply["mapped_address"].as_str().unwrap().parse().unwrap();
                assert_eq!(
                    u64::from(mapped.port()),
                    sockets[usize::from(i == 5)][1].as_u64().unwrap()
                );
            }
        }
        assert_eq!(observations[3]["case"], "recovery-binding");
        assert_eq!(observations[4]["case"], "optional-padded");
        assert_eq!(observations[4]["request_bytes"], 28);
        assert_eq!(
            observations[1]["client_reply"]["transaction_hex"],
            observations[5]["client_reply"]["transaction_hex"]
        );
        assert_ne!(
            observations[1]["client_reply"]["mapped_address"],
            observations[5]["client_reply"]["mapped_address"]
        );
        let packages = campaign["packages"].as_array().unwrap();
        assert_eq!(packages.len(), 2);
        for (i, package) in packages.iter().enumerate() {
            replays += 1;
            assert_eq!(package["replay_identical"], true);
            assert_eq!(package["packet_only"], true);
            assert_eq!(package["NAT_traversal_proven"], false);
            assert_eq!(package["product_transaction_correlation"], false);
            assert_eq!(package["legacy_short_request_matches"], 1);
            assert_eq!(package["short_request_matches"], 0);
            assert_eq!(
                package["matched_request_cookies"],
                serde_json::json!([sockets[0][0], sockets[1][0]])
            );
            let expected = if i == 0 {
                serde_json::json!([sockets[0][0], sockets[1][0]])
            } else {
                serde_json::json!([sockets[0][0]])
            };
            assert_eq!(package["matched_response_cookies"], expected);
        }
    }
    assert_eq!((requests, responses, timeouts, replays), (18, 15, 3, 6));
    assert_eq!(proof["totals"]["selected_requests"], requests);
    assert_eq!(proof["totals"]["captured_responses"], responses);
    assert_eq!(proof["totals"]["expected_timeouts"], timeouts);
    assert_eq!(proof["totals"]["package_replays"], replays);
    assert_eq!(targets.len(), 3);
    assert_eq!(identities.len(), 9);
    assert_eq!(proof["ntp_regression"]["ok"], true);
    assert_eq!(proof["cleanup"]["global_prune_used"], false);
}

#[test]
fn ntp_breadth_proof_separates_real_responses_from_clock_claims() {
    let proof: serde_json::Value = serde_json::from_str(&read_repo_file(
        "docs/fixtures/gewyvern_ntp_linux_x86_64_20261113.json",
    ))
    .unwrap();
    assert_eq!(proof["release_artifact"], false);
    assert_eq!(proof["status_maturity_promoted"], false);
    assert_eq!(proof["execution"]["host_count"], 1);
    let runs = proof["runs"].as_array().unwrap();
    assert_eq!(runs.len(), 3);
    let mut identities = std::collections::BTreeSet::new();
    let mut targets = std::collections::BTreeSet::new();
    let (mut requests, mut responses, mut timeouts, mut replays) = (0, 0, 0, 0);
    for run in runs {
        assert_eq!(run["ok"], true);
        assert_eq!(run["host_clock_adjusted"], false);
        assert_eq!(run["external_time_sources"], false);
        let phases = run["phases"].as_array().unwrap();
        assert_eq!(phases.len(), 2);
        for (index, phase) in phases.iter().enumerate() {
            let local = index == 0;
            assert_eq!(phase["local_reference"], local);
            assert_eq!(phase["owned_resources_removed"], true);
            assert_eq!(
                phase["egress_counts"],
                serde_json::json!({"total":5,"dropped":0})
            );
            assert_eq!(
                phase["ingress_counts"],
                serde_json::json!({"total":4,"dropped":0})
            );
            requests += phase["egress_counts"]["total"].as_u64().unwrap();
            responses += phase["ingress_counts"]["total"].as_u64().unwrap();
            let target = &phase["target"];
            assert!(targets.insert(target["container_id"].as_str().unwrap()));
            for field in ["internal_network", "clock_control_disabled"] {
                assert_eq!(target[field], true);
            }
            for field in [
                "published_ports",
                "host_mounts",
                "sys_time_capability",
                "external_time_sources",
            ] {
                assert_eq!(target[field], false);
            }
            assert!(
                target["entrypoint"]
                    .as_array()
                    .unwrap()
                    .contains(&serde_json::json!("-x"))
            );
            let sockets = phase["selected_sockets"].as_array().unwrap();
            assert_eq!(sockets.len(), 2);
            for socket in sockets {
                assert!(identities.insert(socket[0].as_u64().unwrap()));
            }
            assert!(identities.insert(phase["neighbor_cookie"].as_u64().unwrap()));
            let observations = phase["observations"].as_array().unwrap();
            assert_eq!(observations.len(), 5);
            for (i, observation) in observations.iter().enumerate() {
                assert_eq!(
                    observation["client_request_sha256"],
                    observation["captured_request_sha256"]
                );
                assert_eq!(
                    observation["client_response_sha256"],
                    observation["captured_response_sha256"]
                );
                assert_eq!(observation["client_reply"], observation["captured_reply"]);
                assert_eq!(observation["timeout"], i == 2);
                assert_eq!(observation["cookie"], sockets[usize::from(i == 4)][0]);
                if i == 2 {
                    timeouts += 1;
                    assert_eq!(observation["request_bytes"], 12);
                    assert!(observation["client_reply"].is_null());
                    continue;
                }
                assert_eq!(observation["request_bytes"], 48);
                let reply = &observation["client_reply"];
                assert_eq!(reply["leap"], if local { 0 } else { 3 });
                assert_eq!(reply["stratum"], if local { 10 } else { 0 });
                assert_eq!(reply["version"], if i == 1 || i == 4 { 3 } else { 4 });
                for field in ["origin_hex", "receive_hex", "transmit_hex"] {
                    let value = reply[field].as_str().unwrap();
                    assert_eq!(value.len(), 16);
                    assert!(value.bytes().all(|b| b.is_ascii_hexdigit()));
                    assert_ne!(u64::from_str_radix(value, 16).unwrap(), 0);
                }
            }
            assert_eq!(
                observations[1]["client_reply"]["origin_hex"],
                observations[4]["client_reply"]["origin_hex"]
            );
            let packages = phase["packages"].as_array().unwrap();
            assert_eq!(packages.len(), 3);
            for package in packages {
                replays += 1;
                assert_eq!(package["replay_identical"], true);
                assert_eq!(package["packet_only"], true);
                assert_eq!(package["clock_discipline_proven"], false);
                assert_eq!(package["product_origin_correlation"], false);
                assert_eq!(package["legacy_response_stages"], usize::from(local));
                assert_eq!(
                    package["matched_request_cookies"],
                    serde_json::json!([sockets[0][0], sockets[1][0]])
                );
                let expected = if !local && package["response_phase"] == "receive_sync_response" {
                    serde_json::json!([])
                } else {
                    serde_json::json!([sockets[0][0], sockets[1][0]])
                };
                assert_eq!(package["matched_response_cookies"], expected);
            }
        }
    }
    assert_eq!((requests, responses, timeouts, replays), (30, 24, 6, 18));
    assert_eq!(proof["totals"]["selected_requests"], requests);
    assert_eq!(proof["totals"]["captured_responses"], responses);
    assert_eq!(proof["totals"]["expected_timeouts"], timeouts);
    assert_eq!(proof["totals"]["package_replays"], replays);
    assert_eq!(targets.len(), 6);
    assert_eq!(identities.len(), 18);
    for regression in ["dns_regression", "snmp_regression"] {
        assert_eq!(proof[regression]["ok"], true);
        assert_eq!(proof[regression]["owned_resources_removed"], true);
    }
    assert_eq!(proof["cleanup"]["global_prune_used"], false);
}

#[test]
fn snmp_breadth_proof_keeps_exceptions_timeouts_and_response_scope_honest() {
    let proof: serde_json::Value = serde_json::from_str(&read_repo_file(
        "docs/fixtures/gewyvern_snmp_linux_x86_64_20261113.json",
    ))
    .unwrap();
    assert_eq!(proof["release_artifact"], false);
    assert_eq!(proof["status_maturity_promoted"], false);
    assert_eq!(proof["execution"]["host_count"], 1);
    assert_eq!(proof["totals"]["selected_requests"], 21);
    let runs = proof["runs"].as_array().unwrap();
    assert_eq!(runs.len(), 3);
    let mut identities = std::collections::BTreeSet::new();
    let mut targets = std::collections::BTreeSet::new();
    for run in runs {
        assert_eq!(run["ok"], true);
        assert_eq!(run["internal_network"], true);
        assert_eq!(run["published_ports"], false);
        assert_eq!(run["owned_resources_removed"], true);
        assert_eq!(
            run["ingress_counts"],
            serde_json::json!({"total":6,"dropped":0})
        );
        assert_eq!(
            run["egress_counts"],
            serde_json::json!({"total":7,"dropped":0})
        );
        assert!(targets.insert(run["container_id"].as_str().unwrap()));
        for socket in run["selected_sockets"].as_array().unwrap() {
            assert!(identities.insert(socket[0].as_u64().unwrap()));
        }
        assert!(identities.insert(run["neighbor_cookie"].as_u64().unwrap()));
        let observations = run["observations"].as_array().unwrap();
        assert_eq!(observations.len(), 7);
        for (index, observation) in observations.iter().enumerate() {
            assert_eq!(
                observation["client_request_sha256"],
                observation["captured_request_sha256"]
            );
            assert_eq!(
                observation["client_response_sha256"],
                observation["captured_response_sha256"]
            );
            assert_eq!(observation["timeout"], index == 4);
            assert_eq!(observation["no_such_object"], index == 3);
            assert_eq!(
                observation["cookie"],
                run["selected_sockets"][usize::from(index == 6)][0]
            );
        }
        assert_eq!(observations[0]["request_id"], observations[6]["request_id"]);
        assert_eq!(run["packages"].as_array().unwrap().len(), 3);
        for package in run["packages"].as_array().unwrap() {
            assert_eq!(package["replay_identical"], true);
            assert_eq!(package["transaction_correlation"], false);
            assert_eq!(package["response_is_generic_candidate"], true);
            assert_eq!(package["legacy_fixed_offset_matching_stages"], 0);
        }
    }
    assert_eq!(identities.len(), 9);
    assert_eq!(proof["dns_regression"]["ok"], true);
    assert_eq!(proof["cleanup"]["global_prune_used"], false);
}

#[test]
fn native_validation_harness_exposes_registry_and_debugger_commands() {
    let binary = read_repo_file("src/bin/gewyvern_validate.rs");
    let mod_file = read_repo_file("src/validation_harness.rs");
    let release_gate = read_repo_file("src/validation_harness/release_gate.rs");

    assert!(binary.contains("\"debugger-cross\""));
    assert!(binary.contains("\"container-operator-path-validation\""));
    assert!(binary.contains("\"container-protocol-validation\""));
    assert!(binary.contains("\"container-runtime-validation\""));
    assert!(binary.contains("\"container-validation-summary\""));
    assert!(binary.contains("\"ftp-denied-container-validation\""));
    assert!(binary.contains("\"ldap-bind-denied-container-validation\""));
    assert!(binary.contains("\"leserpent-aot\""));
    assert!(binary.contains("\"leserpent-benchmark\""));
    assert!(binary.contains("\"leserpent-parity-recovery\""));
    assert!(binary.contains("\"leserpent-schema-freeze\""));
    assert!(binary.contains("\"leserpent-transport\""));
    assert!(binary.contains("\"leserpent-accessibility\""));
    assert!(binary.contains("\"leselang-fuzz\""));
    assert!(binary.contains("\"package-install-smoke\""));
    assert!(binary.contains("\"remote-linux-host-validation\""));
    assert!(binary.contains("\"linux-attach-smoke\""));
    assert!(binary.contains("\"linux-kprobe-smoke\""));
    assert!(binary.contains("\"linux-tcp-capture\""));
    assert!(binary.contains("\"linux-udp-capture\""));
    assert!(mod_file.contains("run_linux_udp_dns_validation"));
    assert!(binary.contains("\"linux-tc-smoke\""));
    assert!(binary.contains("evidence-index.json"));
    assert!(binary.contains("\"field-smoke\""));
    assert!(binary.contains("\"high-frequency\""));
    assert!(binary.contains("\"juice-shop-container-validation\""));
    assert!(binary.contains("\"registry\""));
    assert!(binary.contains("\"socket-roundtrip\""));
    assert!(binary.contains("\"training-roundtrip\""));
    assert!(binary.contains("\"external-engine-roundtrip\""));
    assert!(binary.contains("\"resilience-log-evidence\""));
    assert!(binary.contains("\"resilience-roundtrip\""));
    assert!(binary.contains("\"resilience-bundle\""));
    assert!(binary.contains("\"resilience-emit-helper\""));
    assert!(binary.contains("\"resilience-drive-bad-json\""));
    assert!(binary.contains("\"runtime-lifecycle\""));
    assert!(binary.contains("\"runtime-operator\""));
    assert!(binary.contains("run_stack_command"));
    assert!(binary.contains("listed_commands"));
    assert!(binary.contains("STACK_COMMANDS"));
    assert!(binary.contains("--limit"));
    assert!(binary.contains("--json-out"));
    assert!(binary.contains("--json"));
    assert!(binary.contains("--json-errors"));
    assert!(binary.contains("TOP_LEVEL_COMMANDS"));
    assert!(binary.contains("unknown_command_error"));
    assert!(binary.contains("suggest_command"));
    assert!(binary.contains("levenshtein_distance"));
    assert!(binary.contains("print_help_json"));
    assert!(binary.contains("print_validation_report"));
    assert!(binary.contains("emit_json_payload"));
    assert!(binary.contains("JSON_SCHEMA_VERSION"));
    assert!(binary.contains("release_gate_summary_value"));
    assert!(binary.contains("--leserpent-proof"));
    assert!(binary.contains("\"leserpent_parity_recovery\""));
    assert!(binary.contains("\"leserpent_schema_freeze\""));
    assert!(binary.contains("remote_linux_host_summary_value"));
    assert!(binary.contains("parse_bounded_json_file"));
    assert!(binary.contains("read_bounded_recent_lines"));
    assert!(binary.contains("summarize_remote_validation_posture"));
    assert!(binary.contains("parse_bool_string"));
    assert!(binary.contains("\"commands\""));
    assert!(binary.contains("\"evidence_dir\""));
    assert!(binary.contains("\"schema_version\""));
    assert!(binary.contains("\"preflight\""));
    assert!(binary.contains("\"ebpf\""));
    assert!(binary.contains("\"phase_timings\""));
    assert!(binary.contains("\"package_build_timings\""));
    assert!(binary.contains("\"total_seconds\""));
    assert!(binary.contains("\"slowest_phase_entries\""));
    assert!(binary.contains("\"budget_warnings\""));
    assert!(binary.contains("\"recent_ebpf_trend\""));
    assert!(binary.contains("\"recent_ebpf_lines\""));
    assert!(binary.contains("\"remote_ebpf_status_counts\""));
    assert!(binary.contains("\"remote_ebpf_reason_counts\""));
    assert!(binary.contains("\"remote_ebpf_matrix\""));
    assert!(binary.contains("\"validation_posture\""));
    assert!(binary.contains("\"release_gate_signal\""));
    assert!(binary.contains("\"coverage_incomplete\""));
    assert!(binary.contains("\"next_step\""));
    assert!(binary.contains("\"linux_proof_complete\""));
    assert!(binary.contains("\"requires_followup\""));
    assert!(binary.contains("\"gate_posture\""));
    assert!(binary.contains("\"ship_signal\""));
    assert!(binary.contains("summarize_release_gate_posture"));
    assert!(release_gate.contains("release-gate-artifacts.json"));
    assert!(release_gate.contains("release-gate-artifacts.txt"));
    assert!(release_gate.contains("publication_id"));
    assert!(release_gate.contains("atomic_write_release_artifact"));
    assert!(release_gate.contains("validate_release_artifact_publication"));
    assert!(release_gate.contains("file.sync_all()"));
    assert!(
        release_gate.contains("release artifact index and summary publication IDs do not match")
    );
    assert!(binary.contains("\"workspace_sync\" => Some(WORKSPACE_SYNC_BUDGET_SECONDS)"));
    assert!(
        binary.contains("\"remote_package_smoke\" => Some(REMOTE_PACKAGE_SMOKE_BUDGET_SECONDS)")
    );
    assert!(
        binary.contains("\"remote_runtime_smoke\" => Some(REMOTE_RUNTIME_SMOKE_BUDGET_SECONDS)")
    );
    assert!(binary.contains("\"stages\""));
    assert!(binary.contains("\"remote\""));
    assert!(binary.contains("json_out_missing"));
    assert!(binary.contains("did you mean"));
    assert!(binary.contains("--remote-host-validation"));
    assert!(binary.contains("--skip-remote-build"));
    assert!(binary.contains("--keep-remote-dir"));
    assert!(mod_file.contains("run_debugger_cross_validation"));
    assert!(mod_file.contains("run_ftp_denied_container_validation"));
    assert!(mod_file.contains("run_ldap_bind_denied_container_validation"));
    assert!(mod_file.contains("run_leserpent_aot_validation"));
    assert!(mod_file.contains("run_leserpent_benchmark_validation"));
    assert!(mod_file.contains("run_leserpent_parity_recovery_validation"));
    assert!(mod_file.contains("run_leserpent_schema_freeze_validation"));
    assert!(mod_file.contains("run_leserpent_transport_validation"));
    assert!(mod_file.contains("run_leserpent_accessibility_validation"));
    assert!(mod_file.contains("run_leselang_fuzz_validation"));
    assert!(mod_file.contains("run_socket_roundtrip_demo"));
    assert!(mod_file.contains("run_training_dataset_roundtrip_demo"));
    assert!(mod_file.contains("run_external_engine_roundtrip_demo"));
    assert!(mod_file.contains("run_field_smoke_validation"));
    assert!(mod_file.contains("run_high_frequency_validation"));
    assert!(mod_file.contains("run_juice_shop_container_validation"));
    assert!(mod_file.contains("run_registry_validation"));
    assert!(mod_file.contains("run_resilience_log_evidence_validation"));
    assert!(mod_file.contains("run_resilience_roundtrip_validation"));
    assert!(mod_file.contains("run_resilience_bundle_validation"));
    assert!(mod_file.contains("run_resilience_emit_helper_validation"));
    assert!(mod_file.contains("run_resilience_drive_bad_json_validation"));
    assert!(mod_file.contains("run_runtime_lifecycle_validation"));
    assert!(mod_file.contains("run_runtime_operator_validation"));
    assert!(mod_file.contains("run_container_protocol_validation"));
    assert!(mod_file.contains("run_container_operator_path_validation"));
    assert!(mod_file.contains("run_container_runtime_validation"));
    assert!(mod_file.contains("run_container_validation_summary"));
    assert!(mod_file.contains("run_package_install_smoke"));
    assert!(mod_file.contains("run_remote_linux_host_validation"));
    assert!(mod_file.contains("run_linux_attach_smoke"));
    assert!(mod_file.contains("run_linux_kprobe_smoke"));
    assert!(mod_file.contains("run_linux_tcp_capture_validation"));
    assert!(mod_file.contains("run_linux_tc_smoke"));
    assert!(mod_file.contains("run_stack_probe_validation"));
    assert!(mod_file.contains("run_three_module_stack_smoke"));
    assert!(mod_file.contains("run_pathological_container_validation"));
    assert!(
        read_repo_file("src/validation_harness/stack_suites.rs").contains("evidence-index.json")
    );
    assert!(mod_file.contains("write_stack_resilience_summary"));
}

#[test]
fn leserpent_native_aot_proof_is_native_and_fail_closed() {
    let harness = read_repo_file("src/validation_harness/leserpent_aot.rs");
    let main_window =
        read_repo_file("apps/leserpent-avalonia/src/Leserpent.Avalonia/MainWindow.cs");
    let binary = read_repo_file("src/bin/gewyvern_validate.rs");
    let project =
        read_repo_file("apps/leserpent-avalonia/src/Leserpent.Avalonia/Leserpent.Avalonia.csproj");
    let development_lock = read_repo_file(
        "apps/leserpent-avalonia/src/Leserpent.Avalonia/packages.development.lock.json",
    );
    let aot_lock =
        read_repo_file("apps/leserpent-avalonia/src/Leserpent.Avalonia/packages.lock.json");

    assert!(harness.contains("--locked-mode"));
    assert!(harness.contains("--artifacts-path"));
    assert!(harness.contains("dotnet-artifacts"));
    assert!(harness.contains("isolated_dotnet_artifacts"));
    assert!(harness.contains("DOTNET_PROOF_TIMEOUT"));
    assert!(harness.contains("PROOF_FIXTURE_TIMEOUT"));
    assert!(harness.contains("run_command_output_with_timeout"));
    assert!(harness.contains("bounded_dotnet_and_fixture_subprocesses"));
    assert!(harness.contains("clear_previous_evidence"));
    assert!(harness.contains("stale_evidence_invalidation"));
    assert!(harness.contains("failed_fixture_log_retention"));
    assert!(!harness.contains(".output()"));
    assert!(harness.contains("-p:PublishAot=true"));
    assert!(harness.contains("--no-restore"));
    assert!(harness.contains("NativeMagic::Elf"));
    assert!(harness.contains("NativeMagic::MachO64"));
    assert!(!harness.contains("NativeMagic::Pe"));
    assert!(harness.contains("MAX_ARTIFACT_FILES"));
    assert!(harness.contains("strict_artifact_inventory"));
    assert!(harness.contains("complete_evidence_index"));
    assert!(harness.contains("validate_evidence_files"));
    assert!(harness.contains("renderer-debugger-conformance-v1.json"));
    assert!(harness.contains("renderer-presentation-conformance-v1.json"));
    assert!(harness.contains("--verify-focus-retention"));
    assert!(harness.contains("native_presentation_fixture"));
    assert!(harness.contains("native_action_activation"));
    assert!(harness.contains("native_click_exactly_once=true"));
    assert!(harness.contains("unavailable_action_rejected=true"));
    assert!(harness.contains("hidden_action_rejected=true"));
    assert!(harness.contains("non_action_rejected=true"));
    assert!(harness.contains("missing_action_rejected=true"));
    assert!(harness.contains("reopen_window=true"));
    assert!(harness.contains("reclose_window=true"));
    assert!(harness.contains("window_lifecycle_idempotent=true"));
    assert!(harness.contains("window_reopen_fresh_native_window=true"));
    assert!(harness.contains("window_semantic_tree_rematerialized=true"));
    assert!(harness.contains("initial_debugger_cancel_buttons=1"));
    assert!(harness.contains("remaining_debugger_cancel_buttons=0"));
    assert!(main_window.contains("RestoreSurfaceVisibilityAfterHiddenWaitAsync"));
    assert!(main_window.contains("DispatcherPriority.Render"));
    assert!(harness.contains("require_accessibility_proof"));
    assert!(harness.contains("artifact-manifest.json"));
    assert!(harness.contains("evidence-index.json"));
    assert!(!harness.contains("Command::new(\"sh\")"));
    assert!(!harness.contains("sudo"));
    assert!(binary.contains("print_leserpent_aot_help"));
    assert!(binary.contains("missing_native_aot_dependency"));
    assert!(project.contains("packages.development.lock.json"));
    assert!(project.contains("'$(PublishAot)' != 'true'"));
    assert!(project.contains("'$(PublishAot)' == 'true'"));
    assert!(development_lock.contains("Avalonia.Desktop"));
    assert!(!development_lock.contains("Microsoft.DotNet.ILCompiler"));
    assert!(aot_lock.contains("Microsoft.DotNet.ILCompiler"));
}

#[test]
fn leserpent_accessibility_proof_audits_real_controls_and_contrast() {
    let harness = read_repo_file("src/validation_harness/leserpent_accessibility.rs");
    let renderer = read_repo_file(
        "apps/leserpent-avalonia/src/Leserpent.Avalonia/AvaloniaDocumentRenderer.cs",
    );
    let binary = read_repo_file("src/bin/gewyvern_validate.rs");

    assert!(harness.contains("--locked-mode"));
    assert!(harness.contains("--artifacts-path"));
    assert!(harness.contains("dotnet-artifacts"));
    assert!(harness.contains("isolated_dotnet_artifacts"));
    assert!(harness.contains("DOTNET_PROOF_TIMEOUT"));
    assert!(harness.contains("PROOF_FIXTURE_TIMEOUT"));
    assert!(harness.contains("run_command_output_with_timeout"));
    assert!(harness.contains("bounded_dotnet_and_fixture_subprocesses"));
    assert!(harness.contains("clear_previous_evidence"));
    assert!(harness.contains("stale_evidence_invalidation"));
    assert!(harness.contains("failed_fixture_log_retention"));
    assert!(!harness.contains(".output()"));
    assert!(!harness.contains("PublishProfile=NativeAot"));
    assert!(!harness.contains("PublishAot=true"));
    assert!(harness.contains("accessibility-summary.json"));
    assert!(harness.contains("schema_version\": 2"));
    assert!(harness.contains("unique_automation_ids"));
    assert!(harness.contains("wcag_aa_text_contrast"));
    assert!(harness.contains("minimum_contrast"));
    assert!(harness.contains("accessibility_valid=true"));
    assert!(harness.contains("six_product_function_chain_probes"));
    assert!(harness.contains("strict_product_probe_success_markers"));
    assert!(harness.contains("--verify-hub-topology"));
    assert!(harness.contains("--verify-remote-shell-controls"));
    assert!(harness.contains("--verify-bootstrap-controls"));
    assert!(harness.contains("--verify-provisioning-controls"));
    assert!(harness.contains("--verify-retirement-controls"));
    assert!(harness.contains("--verify-daemon-retirement-controls"));
    assert!(harness.contains("late_completion_close_fence=true"));
    assert!(harness.contains("polling_restart_after_close=false"));
    assert!(harness.contains("settled_lifetime_disposal=true"));
    assert!(harness.contains("product_function_chains"));
    assert!(harness.contains("probe-{}.log"));
    assert!(renderer.contains("AuditAccessibility"));
    assert!(renderer.contains("AutomationProperties.GetAutomationId"));
    assert!(renderer.contains("AutomationProperties.GetName"));
    assert!(renderer.contains("AutomationProperties.GetHelpText"));
    assert!(renderer.contains("minimumContrast < 4.5"));
    assert!(renderer.contains("#C44D2D"));
    assert!(!harness.contains("sudo"));
    assert!(binary.contains("print_leserpent_accessibility_help"));
}

#[test]
fn leselang_fuzz_proof_is_named_deterministic_and_retained() {
    let harness = read_repo_file("src/validation_harness/leselang_fuzz.rs");
    let fuzz = read_repo_file("tests/leselang_fuzz_tdd.rs");
    let binary = read_repo_file("src/bin/gewyvern_validate.rs");

    assert!(harness.contains("leselang_fuzz_tdd"));
    assert!(harness.contains("fuzz-config.json"));
    assert!(harness.contains("evidence-index.json"));
    assert!(fuzz.contains("FUZZ_SEED"));
    assert!(fuzz.contains("SOURCE_CASES"));
    assert!(fuzz.contains("CONTINUATION_CASES"));
    assert!(fuzz.contains("decode_continuation"));
    assert!(fuzz.contains("assert_syntax_invariants"));
    assert!(!harness.contains("Command::new(\"sh\")"));
    assert!(binary.contains("print_leselang_fuzz_help"));
}

#[test]
fn leserpent_transport_proof_covers_contract_parity_and_real_ipc() {
    let harness = read_repo_file("src/validation_harness/leserpent_transport.rs");
    let binary = read_repo_file("src/bin/gewyvern_validate.rs");

    assert!(harness.contains("wire-v1-contract"));
    assert!(harness.contains("legacy-v1-compatibility"));
    assert!(harness.contains("cli-leselang-parity"));
    assert!(harness.contains("authenticated-ipc-vertical"));
    assert!(harness.contains("ipc-security-boundary"));
    assert!(harness.contains("invalid-token-rejection"));
    assert!(harness.contains("oversized-frame-rejection"));
    assert!(harness.contains("transport-summary.json"));
    assert!(harness.contains("evidence-index.json"));
    assert!(harness.contains("excluded_future_transports"));
    assert!(!harness.contains("Command::new(\"sh\")"));
    assert!(binary.contains("print_leserpent_transport_help"));
}

#[test]
fn leserpent_benchmark_proof_has_bounded_native_workloads() {
    let harness = read_repo_file("src/validation_harness/leserpent_benchmark.rs");
    let command_harness = read_repo_file("src/validation_harness/command.rs");
    let bounded_process = read_repo_file("crates/silvortex-bounded-io/src/process.rs");
    let runtime = read_repo_file("crates/leserpent-runtime/examples/runtime_benchmark.rs");
    let language = read_repo_file("crates/leserpent-vm/examples/language_benchmark.rs");
    let ui = read_repo_file("crates/leselang-ui/examples/ui_benchmark.rs");
    let remote =
        read_repo_file("apps/leserpent-avalonia/src/Leserpent.RemoteConformance/Program.cs");
    let binary = read_repo_file("src/bin/gewyvern_validate.rs");

    assert!(harness.contains("COLD_OPEN_P95_BUDGET_MS"));
    assert!(harness.contains("EFFECT_ENQUEUE_MIN_PER_SECOND"));
    assert!(harness.contains("LANGUAGE_FULL_PIPELINE_P50_BUDGET_MS"));
    assert!(harness.contains("LANGUAGE_PIPELINE_COMPONENT_RATIO_MAX"));
    assert!(harness.contains("UI_PATCH_P50_BUDGET_MS"));
    assert!(harness.contains("UI_PATCH_TO_DOCUMENT_RATIO_MAX"));
    assert!(harness.contains("RELEASE_BINARY_MAX_BYTES"));
    assert!(harness.contains("REMOTE_INCREMENTAL_P50_BUDGET_MS"));
    assert!(harness.contains("REMOTE_INCREMENTAL_RATIO_MAX"));
    assert!(harness.contains("REMOTE_INCREMENTAL_ALLOCATION_RATIO_MAX"));
    assert!(harness.contains("language-benchmark.json"));
    let language_command = harness
        .split("let language = run_cargo_json(")
        .nth(1)
        .unwrap()
        .split("validate_language_benchmark")
        .next()
        .unwrap();
    assert!(language_command.contains("\"leserpent-vm\".into()"));
    assert!(language_command.contains("\"--no-default-features\".into()"));
    assert!(!language_command.contains("\"leselang-vm\".into()"));
    assert!(harness.contains("remote-workspace-log-benchmark.json"));
    assert!(harness.contains("run_dotnet_json"));
    assert!(harness.contains("--artifacts-path"));
    assert!(harness.contains("dotnet-artifacts"));
    assert!(harness.contains("isolated_dotnet_artifacts"));
    assert!(harness.contains("DOTNET_BENCHMARK_TIMEOUT"));
    assert!(harness.contains("bounded_dotnet_benchmark_subprocess"));
    assert!(command_harness.contains("run_command_output_with_timeout"));
    assert!(command_harness.contains("COMMAND_CAPTURE_LIMIT_BYTES"));
    assert!(command_harness.contains("run_bounded_command_output"));
    assert!(bounded_process.contains("captured output exceeded"));
    assert!(bounded_process.contains("child.try_wait()"));
    assert!(bounded_process.contains("child.kill()"));
    assert!(harness.contains("benchmark-summary.json"));
    assert!(harness.contains("evidence-index.json"));
    assert!(harness.contains("same_host_class_comparison_policy"));
    assert!(runtime.contains("EFFECT_COUNT: usize = 10_000"));
    assert!(runtime.contains("RUNTIME_COUNT: usize = 256"));
    assert!(language.contains("BRANCH_COUNT: usize = 64"));
    assert!(language.contains("ITERATIONS: usize = 500"));
    assert!(language.contains("full_pipeline_p50_ms"));
    assert!(language.contains("effect_request_count"));
    assert!(ui.contains("RUNTIME_COUNT: usize = 256"));
    assert!(ui.contains("apply_patch"));
    assert!(ui.contains("patch_operations"));
    assert!(remote.contains("--benchmark-workspace-logs"));
    assert!(remote.contains("full_log_count = fullLogCount"));
    assert!(remote.contains("incremental_log_count = incrementalLogCount"));
    assert!(remote.contains("incremental_to_full_ratio"));
    assert!(remote.contains("incremental_allocation_ratio"));
    assert!(remote.contains("merged_log_count = incremental.LastLogCount"));
    assert!(!harness.contains("Command::new(\"sh\")"));
    assert!(binary.contains("print_leserpent_benchmark_help"));
}

#[test]
fn leserpent_parity_recovery_proof_is_non_vacuous_and_retained() {
    let harness = read_repo_file("src/validation_harness/leserpent_parity_recovery.rs");
    let dotnet_proof = read_repo_file("src/validation_harness/dotnet_proof.rs");
    let binary = read_repo_file("src/bin/gewyvern_validate.rs");
    let dotnet_vertical = read_repo_file("crates/leserpent-cli/tests/dotnet_remote_vertical.rs");

    assert!(harness.contains("command-origin-lowering"));
    assert!(harness.contains("domain-authorization-idempotency"));
    assert!(harness.contains("debugger-confirmation-boundary"));
    assert!(harness.contains("cli-leselang-origin-parity"));
    assert!(harness.contains("vm-reentry-recovery"));
    assert!(harness.contains("runtime-recovery-injection"));
    assert!(harness.contains("dotnet-control-plane-security"));
    assert!(harness.contains("ProofCommand::DotnetTest"));
    assert!(harness.contains("expected_min_tests: 72"));
    assert!(dotnet_proof.contains("RestoreLockedMode=true"));
    assert!(dotnet_proof.contains("dotnet_passed_test_count"));
    assert!(dotnet_proof.contains("run_locked_dotnet_test"));
    assert!(dotnet_proof.contains("--filter"));
    assert!(dotnet_proof.contains("summaries.len() != 1"));
    assert!(harness.contains("DOTNET_PROOF_TIMEOUT"));
    assert!(harness.contains("TOOL_PROBE_TIMEOUT"));
    assert!(harness.contains("run_command_output_with_timeout"));
    assert!(dotnet_proof.contains("DOTNET_PROOF_TIMEOUT"));
    assert!(dotnet_proof.contains("run_command_output_with_timeout"));
    assert!(!harness.contains(".output()"));
    assert!(!dotnet_proof.contains(".output()"));
    assert!(harness.contains("clear_previous_proof_evidence"));
    assert!(harness.contains("proof_host_metadata"));
    assert!(harness.contains("captured_unix_seconds"));
    assert!(harness.contains("command_version(\"dotnet\""));
    assert!(harness.contains("expected_min_tests: 65"));
    assert!(harness.contains("expected_min_tests: 35"));
    assert!(harness.contains("passed_test_count"));
    assert!(harness.contains("proof-summary.json"));
    assert!(harness.contains("evidence-index.json"));
    assert!(harness.contains("--artifacts-path"));
    assert!(harness.contains("dotnet-artifacts"));
    assert!(harness.contains("proof-local-dotnet-suite-artifacts"));
    assert!(harness.contains("nested-dotnet-artifact-isolation"));
    assert!(dotnet_vertical.contains("--artifacts-path"));
    assert!(dotnet_vertical.contains("TestDotnetArtifacts"));
    assert!(dotnet_vertical.contains("impl Drop for TestDotnetArtifacts"));
    assert!(harness.contains("worker-crash-final-attempt"));
    assert!(harness.contains("strict-health-codec"));
    assert!(harness.contains("authority-health-fail-closed"));
    assert!(harness.contains("gui-leselang-canonical-export"));
    assert!(harness.contains("gui-workspace-query-leselang-export"));
    assert!(harness.contains("explicit-copy-without-execution"));
    assert!(harness.contains("avalonia-workspace-log-filter"));
    assert!(harness.contains("local-only-workspace-log-filter"));
    assert!(harness.contains("history-command-identity"));
    assert!(harness.contains("explicit-bounded-diagnostic-export"));
    assert!(harness.contains("explicit-system-picker-diagnostic-file-export"));
    assert!(harness.contains("bounded-utf8-diagnostic-file"));
    assert!(harness.contains("safe-diagnostic-filename"));
    assert!(harness.contains("overwrite-confirmed-replacement-write"));
    assert!(harness.contains("maximally-escaped-diagnostic-export"));
    assert!(harness.contains("single-flight-workspace-poll"));
    assert!(harness.contains("bounded-live-refresh-backoff"));
    assert!(harness.contains("consecutive-failure-live-refresh-stop"));
    assert!(harness.contains("successful-manual-query-backoff-reset"));
    assert!(harness.contains("skipped-live-query-backoff-neutrality"));
    assert!(harness.contains("manual-query-live-timer-ownership"));
    assert!(harness.contains("live_refresh=true"));
    assert!(harness.contains("file_export=true"));
    assert!(harness.contains("bounded_retry=true"));
    assert!(harness.contains("manual_recovery=true"));
    assert!(harness.contains("skip_neutral=true"));
    assert!(harness.contains("bounded-workspace-delta-summary"));
    assert!(harness.contains("workspace-revision-regression-rejection"));
    assert!(harness.contains("new-error-assertive-workspace-signal"));
    assert!(harness.contains("new-warning-workspace-signal"));
    assert!(harness.contains("initial-snapshot-no-severity-realert"));
    assert!(harness.contains("independent-snapshot-log-order-fence"));
    assert!(harness.contains("independent-snapshot-log-level-fence"));
    assert!(harness.contains("independent-snapshot-window-bound"));
    assert!(harness.contains("independent-snapshot-history-bound"));
    assert!(harness.contains("explicit-workspace-severity-acknowledgement"));
    assert!(harness.contains("pending-error-signal-retention"));
    assert!(harness.contains("severity-signal-nondowngrade"));
    assert!(harness.contains("acknowledged-signal-no-realert"));
    assert!(harness.contains("cursor-bound-live-log-query"));
    assert!(harness.contains("periodic-full-log-resync"));
    assert!(harness.contains("revision-change-full-log-resync"));
    assert!(harness.contains("full-batch-log-resync"));
    assert!(harness.contains("bounded-incremental-log-merge"));
    assert!(harness.contains("stale-incremental-cursor-rejection"));
    assert!(harness.contains("manual-full-workspace-reload"));
    assert!(harness.contains("delta_summary=true"));
    assert!(harness.contains("severity_signal=true"));
    assert!(harness.contains("snapshot_fence=true"));
    assert!(harness.contains("severity_ack=true"));
    assert!(harness.contains("incremental_logs=true"));
    assert!(harness.contains("--verify-workspace-diagnostics"));
    assert!(harness.contains("authenticated-dotnet-health-preflight"));
    assert!(harness.contains("same-revision-workspace-composition"));
    assert!(harness.contains("snapshot-revision-fence"));
    assert!(harness.contains("heartbeat-snapshot-fence"));
    assert!(harness.contains("authority-bound-topology"));
    assert!(harness.contains("topology-regression-fence"));
    assert!(harness.contains("endpoint-redacted-workspace-output"));
    assert!(harness.contains("dotnet-workspace-leselang-rust-parse"));
    assert!(harness.contains("workspace-structured-read-query-lowering"));
    assert!(harness.contains("success_lines:"));
    assert!(harness.contains("required_fragments:"));
    assert!(harness.contains("verify_success_lines"));
    assert!(!harness.contains("success_marker:"));
    for marker in [
        "workspace_atomic=true",
        "logs_bounded=true",
        "endpoint_retained=false",
        "incremental_logs=true",
    ] {
        assert!(harness.contains(marker), "missing proof marker {marker}");
    }
    assert!(!harness.contains("Command::new(\"sh\")"));
    assert!(binary.contains("print_leserpent_parity_recovery_help"));
}

#[test]
fn leserpent_schema_freeze_inventory_is_bounded_non_vacuous_and_candidate_only() {
    let harness = read_repo_file("src/validation_harness/leserpent_schema_freeze.rs");
    let dotnet_proof = read_repo_file("src/validation_harness/dotnet_proof.rs");
    let inventory = read_repo_file("project/release/leserpent-v1-schema-inventory.json");
    let compatibility = read_repo_file("project/release/leserpent-v1-compatibility-baseline.json");
    let scope_freeze = read_repo_file("project/release/leserpent-2-scope-freeze.json");
    let patch_seal = read_repo_file("project/release/leserpent-2-patch-seal.json");
    let docs = read_repo_file("docs/script-entrypoints.md");

    assert!(harness.contains("EXPECTED_FAMILIES"));
    assert!(harness.contains("read_bounded_json_file"));
    assert!(harness.contains("regular non-symlink file"));
    assert!(harness.contains("require_nonzero_test_result"));
    assert!(harness.contains("summaries.len() != 1"));
    assert!(harness.contains("expected_min_tests"));
    assert!(harness.contains("runtime-migration-replay"));
    assert!(harness.contains("legacy-wire-migration"));
    assert!(harness.contains("journal-v1-to-current-replay"));
    assert!(harness.contains("legacy-status-refresh-idempotency"));
    assert!(harness.contains("managed-control-plane-migration"));
    assert!(harness.contains("SqliteOrchestraRunStoreTests"));
    assert!(harness.contains("MANAGED_MIGRATION_MIN_TESTS"));
    assert!(harness.contains("run_locked_dotnet_test"));
    assert!(dotnet_proof.contains("LESERPENT_TEST_CRASH_HARNESS_ASSEMBLY"));
    assert!(dotnet_proof.contains("Leserpent.RuntimeDeletionCrashHarness.dll"));
    assert!(harness.contains("transactional-migration-write-rollback"));
    assert!(harness.contains("retained-json-byte-preservation"));
    assert!(harness.contains("operator-json-rollback"));
    assert!(harness.contains("clear_previous_evidence"));
    assert!(harness.contains("load_and_validate_compatibility_baseline"));
    assert!(harness.contains("load_and_validate_scope_freeze"));
    assert!(harness.contains("load_and_validate_patch_seal"));
    assert!(harness.contains("EXPECTED_SCOPE_CAPABILITIES"));
    assert!(harness.contains("scope_freeze_ready"));
    assert!(harness.contains("patch_slot_count"));
    assert!(harness.contains("unavailable core status cell"));
    assert!(harness.contains("ring::digest::SHA256"));
    assert!(harness.contains("differs from its reviewed v1 baseline"));
    assert!(harness.contains("schema-freeze-summary.json"));
    assert!(harness.contains("evidence-index.json"));
    assert!(inventory.contains("\"freeze_state\": \"candidate\""));
    assert!(inventory.contains("\"family\": \"command\""));
    assert!(inventory.contains("\"family\": \"query\""));
    assert!(inventory.contains("\"family\": \"effect\""));
    assert!(inventory.contains("\"family\": \"ui\""));
    assert!(inventory.contains("\"family\": \"wire\""));
    assert!(!inventory.contains("target_args"));
    assert!(compatibility.contains("\"algorithm\": \"sha256\""));
    assert!(compatibility.contains("renderer-workspace-conformance-v1"));
    assert!(compatibility.contains("legacy-runtime-list-response-v1"));
    assert!(scope_freeze.contains("\"freeze_state\": \"frozen\""));
    assert!(scope_freeze.contains("multi-daemon-gewyvern-orchestration"));
    assert!(scope_freeze.contains("renderer-neutral-gui-automation"));
    assert!(scope_freeze.contains("windows-native-parity"));
    assert!(scope_freeze.contains("full-mobile-device-parity"));
    assert!(scope_freeze.contains("future-hosted-account-production-proof"));
    assert!(scope_freeze.contains("long-tail-native-speaker-review"));
    assert!(!scope_freeze.contains("target_args"));
    assert!(patch_seal.contains("\"release_line\": \"1.20.x\""));
    assert!(patch_seal.contains("\"target_release\": \"2.0.0\""));
    assert!(patch_seal.contains("\"version\": \"1.20.0\""));
    assert!(patch_seal.contains("\"version\": \"1.20.9\""));
    assert!(patch_seal.contains("\"policy\": \"closure-only\""));
    assert!(!patch_seal.contains("target_args"));
    assert!(docs.contains("leserpent-schema-freeze"));
    assert!(docs.contains("leserpent-2-scope-freeze.json"));
    assert!(docs.contains("leserpent-2-patch-seal.json"));
}

#[test]
fn linux_ebpf_smokes_are_native_with_legacy_wrappers() {
    let smoke = read_repo_file("src/linux_ebpf_smoke.rs");
    let bounded_process = read_repo_file("crates/silvortex-bounded-io/src/process.rs");
    let harness = read_repo_file("src/validation_harness/linux_ebpf.rs");
    let binary = read_repo_file("src/bin/gewyvern_validate.rs");
    let attach_script = read_repo_file("scripts/linux/linux_attach_smoke.sh");
    let kprobe_script = read_repo_file("scripts/linux/linux_kprobe_smoke.sh");
    let tc_script = read_repo_file("scripts/linux/linux_tc_smoke.sh");
    let entrypoints = read_repo_file("docs/script-entrypoints.md");
    let pinned_source_evidence: serde_json::Value = serde_json::from_str(&read_repo_file(
        "docs/fixtures/linux_attach_pinned_source_root.json",
    ))
    .expect("pinned Linux attach source-root evidence must be valid JSON");

    assert!(smoke.contains("run_tracepoint_attach_smoke"));
    assert!(smoke.contains("run_kprobe_attach_smoke"));
    assert!(smoke.contains("run_tc_attach_smoke"));
    assert!(smoke.contains("Command::new(\"clang\")"));
    assert!(smoke.contains("Command::new(\"cc\")"));
    assert!(smoke.contains("Command::new(\"tc\")"));
    assert!(smoke.contains("LINUX_SMOKE_COMMAND_TIMEOUT"));
    assert!(smoke.contains("LINUX_SMOKE_COMMAND_OUTPUT_LIMIT_BYTES"));
    assert!(smoke.contains("run_bounded_command_output"));
    assert!(!smoke.contains(".output()"));
    assert!(bounded_process.contains("check_deadline"));
    assert!(bounded_process.contains("impl Drop for Session"));
    assert!(bounded_process.contains("MAX_IO_WORKERS"));
    assert!(!smoke.contains("env!(\"CARGO_MANIFEST_DIR\")"));
    assert!(smoke.contains("materialize_smoke_source"));
    assert!(smoke.contains("create_new(true)"));
    for source in [
        "tracepoint_min.bpf.c",
        "kprobe_min.bpf.c",
        "tc_min.bpf.c",
        "attach_smoke.c",
        "attach_kprobe_smoke.c",
    ] {
        assert!(smoke.contains(&format!("include_str!(\"../ebpf/smoke/{source}\")")));
    }
    assert!(!smoke.contains("std::env::current_dir()"));
    // Keep historical source-root evidence, without confusing it with today's artifact boundary.
    assert_eq!(
        pinned_source_evidence["source_root_policy"],
        "build_time_cargo_manifest_dir"
    );
    assert_eq!(
        pinned_source_evidence["ambient_working_directory_sources"],
        false
    );
    assert_eq!(pinned_source_evidence["results"]["tracepoint_attach"], "ok");
    assert_eq!(pinned_source_evidence["results"]["kprobe_attach"], "ok");
    assert_eq!(pinned_source_evidence["results"]["tc_ingress_attach"], "ok");
    assert_eq!(pinned_source_evidence["matrix"]["ready"], false);
    assert!(smoke.contains("finalize_run_result"));
    assert!(smoke.contains("write_transcript"));
    assert!(harness.contains("run_linux_attach_smoke"));
    assert!(harness.contains("run_linux_kprobe_smoke"));
    assert!(harness.contains("run_linux_tc_smoke"));
    assert!(harness.contains("write_linux_smoke_evidence"));
    assert!(harness.contains("environment.txt"));
    assert!(harness.contains("evidence-index.json"));
    assert!(harness.contains("netdev.txt"));
    assert!(harness.contains("linux_environment_evidence"));
    assert!(harness.contains("bpftool_in_path"));
    assert!(harness.contains("/proc/self/status"));
    assert!(harness.contains("/sys/kernel/btf/vmlinux"));
    assert!(harness.contains("Operation not permitted"));
    assert!(binary.contains("linux-attach-smoke"));
    assert!(binary.contains("linux-kprobe-smoke"));
    assert!(binary.contains("linux-tc-smoke"));
    assert!(
        attach_script.contains("run_native_validation_bin.sh")
            && attach_script.contains("linux-attach-smoke")
    );
    assert!(
        kprobe_script.contains("run_native_validation_bin.sh")
            && kprobe_script.contains("linux-kprobe-smoke")
    );
    assert!(
        tc_script.contains("run_native_validation_bin.sh") && tc_script.contains("linux-tc-smoke")
    );
    assert!(
        entrypoints
            .contains("sudo cargo run --quiet --bin gewyvern_validate -- linux-attach-smoke")
    );
    assert!(entrypoints.contains("thin compatibility"));
    assert!(entrypoints.contains("environment.txt"));
    assert!(entrypoints.contains("evidence-index.json"));
}

#[test]
fn linux_field_reliability_proof_keeps_loss_and_memory_limits_explicit() {
    let proof: serde_json::Value = serde_json::from_str(&read_repo_file(
        "docs/fixtures/gewyvern_ebpf_reliability_linux_x86_64_20261113.json",
    ))
    .unwrap();
    assert_eq!(proof["release_artifact"], false);
    assert_eq!(proof["execution"]["unique_hosts"], 1);
    assert_eq!(
        proof["execution"]["builds_or_tests_concurrent_with_load"],
        false
    );
    let phases = proof["runtime"]["phases"].as_array().unwrap();
    assert_eq!(phases.len(), 5);
    for phase in phases
        .iter()
        .filter(|p| !p["name"].as_str().unwrap().starts_with("baseline"))
    {
        let result = &phase["result"];
        let delivered = result["measured_delivered_events"].as_u64().unwrap();
        let lost = result["measured_output_failures"].as_u64().unwrap();
        assert!(delivered > 8192);
        assert_eq!(
            delivered.checked_add(lost),
            result["measured_events"].as_u64()
        );
        assert_eq!(result["runtime"]["measured_analyzed_facts"], delivered);
        if phase["name"] == "paused-consumer" {
            assert!(lost > 0);
            assert_eq!(result["observation_complete"], false);
        } else {
            assert_eq!(lost, 0);
            assert_eq!(result["observation_complete"], true);
        }
    }
    for mode in ["error", "abort", "kill"] {
        assert_eq!(
            proof["recovery"]["cases"][mode]["links_detached_before_cleanup"],
            true
        );
        assert_eq!(
            proof["recovery"]["cases"][format!("after-{mode}-restart")]["replay_verified"],
            true
        );
    }
    assert_eq!(proof["deployment_fix"]["account_changed"], false);
    assert_eq!(
        proof["deployment_fix"]["arbitrary_command_passwordless_access"],
        false
    );
    assert!(
        proof["interpretation"]["not_claimed"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item == "long-duration leak freedom")
    );
}

#[test]
fn hour_soak_keeps_observers_bounded_and_audit_allocator_out_of_services() {
    let audit = read_repo_file("src/validation_harness/allocation_audit.rs");
    let binary = read_repo_file("src/bin/gewyvern_validate.rs");
    let soak = read_repo_file("src/validation_harness/linux_tcp_capture/linux/stream/soak.rs");
    let journal =
        read_repo_file("src/validation_harness/linux_tcp_capture/linux/stream/soak/journal.rs");
    assert!(!audit.contains("#[global_allocator]"));
    assert!(binary.contains("#[cfg(feature = \"capture-allocation-audit\")]\n#[global_allocator]"));
    assert!(!read_repo_file("src/main.rs").contains("AuditSystem"));
    assert!(soak.contains("no_retained_cycle_reports_at_clean_checkpoints"));
    assert!(soak.contains("constant_space_sample_journals"));
    assert!(soak.contains("observer_only_control_snapshots"));
    assert!(!soak.contains("cycles.push("));
    assert!(journal.contains("BufWriter::with_capacity"));
    assert!(!journal.contains("Vec<Value>"));
}

#[test]
fn real_authentication_breadth_proof_keeps_oracles_packages_and_missing_evidence_separate() {
    let proof: serde_json::Value = serde_json::from_str(&read_repo_file(
        "docs/fixtures/gewyvern_auth_breadth_linux_x86_64_20261113.json",
    ))
    .unwrap();
    assert_eq!(proof["release_artifact"], false);
    assert_eq!(proof["status_maturity_promoted"], false);
    assert_eq!(proof["execution"]["protocol_rule_sources_changed"], false);
    assert_eq!(
        proof["interpretation"]["ldap_bind_phase_is_success_classification"],
        false
    );
    let runs = proof["runs"].as_array().unwrap();
    assert_eq!(runs.len(), 3);
    let mut cookies = std::collections::BTreeSet::new();
    let mut containers = std::collections::BTreeSet::new();
    let mut events = 0;
    let mut states = 0;
    let mut volumes = 0;
    for run in runs {
        assert_eq!(run["ok"], true);
        let phases = run["phases"].as_array().unwrap();
        assert_eq!(phases.len(), 2);
        for (phase, codes) in phases.iter().zip([[530, 230], [49, 0]]) {
            assert_eq!(phase["internal_network"], true);
            assert_eq!(phase["published_ports"], false);
            assert_eq!(phase["owned_resources_removed"], true);
            assert_eq!(phase["anonymous_volumes_removed_with_container"], true);
            assert!(containers.insert(phase["container_id"].as_str().unwrap()));
            assert_eq!(phase["packet_counts"]["dropped"], 0);
            assert_eq!(phase["tcp_state_counts"]["dropped"], 0);
            events += phase["packet_counts"]["total"].as_u64().unwrap();
            states += phase["tcp_state_counts"]["total"].as_u64().unwrap();
            volumes += phase["anonymous_volume_ids"].as_array().unwrap().len();
            let selected = phase["selected_cookies"].as_array().unwrap();
            assert_eq!(selected.len(), 2);
            assert!(cookies.insert(phase["unselected_neighbor_cookie"].as_u64().unwrap()));
            assert_eq!(phase["unselected_neighbor_code"], codes[0]);
            let observations = phase["observations"].as_array().unwrap();
            assert_eq!(observations.len(), 2);
            for (index, observation) in observations.iter().enumerate() {
                assert!(cookies.insert(selected[index].as_u64().unwrap()));
                assert_eq!(observation["cookie"], selected[index]);
                assert_eq!(observation["client_code"], codes[index]);
                assert_eq!(observation["captured_code"], codes[index]);
                assert_eq!(
                    observation["captured_sha256"],
                    observation["response_sha256"]
                );
                assert!(observation["response_bytes"].as_u64().unwrap() > 0);
            }
            let packages = phase["packages"].as_array().unwrap();
            assert_eq!(packages.len(), 2);
            assert_eq!(
                packages[0]["matched_cookies"],
                serde_json::json!([selected[0]])
            );
            let expected = if phase["protocol"] == "ftp" {
                serde_json::json!([selected[1]])
            } else {
                serde_json::json!(selected)
            };
            assert_eq!(packages[1]["matched_cookies"], expected);
            for package in packages {
                assert_eq!(package["replay_identical"], true);
                assert_eq!(package["process_attribution"], false);
                assert_eq!(package["request_payload_observed"], false);
                assert_eq!(package["unobserved_fragments_explicit"], true);
            }
        }
    }
    assert_eq!(cookies.len(), 18);
    assert_eq!(containers.len(), 6);
    assert_eq!(proof["totals"]["packet_events"], events);
    assert_eq!(proof["totals"]["tcp_state_events"], states);
    assert_eq!(proof["totals"]["anonymous_volumes_removed"], volumes);
    assert_eq!(
        proof["cleanup"]["existing_container_identities_unchanged"],
        true
    );
    assert_eq!(
        proof["cleanup"]["existing_volume_inventory_unchanged"],
        true
    );
    assert_eq!(proof["cleanup"]["global_prune_used"], false);
    assert!(
        read_repo_file("src/validation_harness/linux_tcp_capture/linux/docker_target.rs")
            .contains("[\"--force\", \"--volumes\"]")
    );
}

#[test]
fn udp_dns_breadth_proof_preserves_multiple_responses_and_socket_identity() {
    let proof: serde_json::Value = serde_json::from_str(&read_repo_file(
        "docs/fixtures/gewyvern_udp_dns_linux_x86_64_20261113.json",
    ))
    .unwrap();
    assert_eq!(proof["release_artifact"], false);
    assert_eq!(proof["status_maturity_promoted"], false);
    assert_eq!(proof["execution"]["host_count"], 1);
    let runs = proof["runs"].as_array().unwrap();
    assert_eq!(runs.len(), 3);
    let mut cookies = std::collections::BTreeSet::new();
    let mut targets = std::collections::BTreeSet::new();
    for run in runs {
        assert_eq!(run["ok"], true);
        assert_eq!(run["internal_network"], true);
        assert_eq!(run["published_ports"], false);
        assert_eq!(run["owned_resources_removed"], true);
        assert_eq!(
            run["ingress_counts"],
            serde_json::json!({"total":10,"dropped":0})
        );
        assert_eq!(
            run["egress_counts"],
            serde_json::json!({"total":9,"dropped":0})
        );
        assert!(targets.insert(run["container_id"].as_str().unwrap()));
        let selected = run["selected_sockets"].as_array().unwrap();
        assert_eq!(selected.len(), 2);
        for identity in selected {
            assert!(cookies.insert(identity[0].as_u64().unwrap()));
        }
        assert!(cookies.insert(run["unselected_neighbor_cookie"].as_u64().unwrap()));
        assert_eq!(run["unselected_neighbor_reply"]["rcode"], 3);
        let observations = run["observations"].as_array().unwrap();
        assert_eq!(observations.len(), 9);
        for (index, observation) in observations.iter().enumerate() {
            assert_eq!(observation["cookie"], selected[usize::from(index == 8)][0]);
            assert_eq!(
                observation["query_sha256"],
                observation["captured_query_sha256"]
            );
            assert_eq!(
                observation["client_response_sha256"],
                observation["captured_response_sha256"]
            );
            assert_eq!(observation["client_reply"], observation["captured_reply"]);
            assert_eq!(observation["timeout"], index == 6);
            if index == 6 {
                assert!(observation["client_reply"].is_null());
                assert_eq!(observation["response_count"], 0);
                assert!(observation["elapsed_us"].as_u64().unwrap() >= 300_000);
            } else {
                assert_eq!(observation["client_reply"]["id"], 0x4411);
                assert_eq!(
                    observation["client_reply"]["rcode"],
                    [0, 1, 2, 3, 5, 0, 0, 0, 0][index]
                );
                assert_eq!(observation["client_reply"]["truncated"], index == 5);
                assert_eq!(
                    observation["response_count"],
                    if [1, 4].contains(&index) { 2 } else { 1 }
                );
            }
        }
        for package in run["packages"].as_array().unwrap() {
            assert_eq!(package["facts"], 19);
            assert_eq!(package["flows"], 2);
            assert_eq!(package["replay_identical"], true);
            assert_eq!(package["packet_only"], true);
            assert_eq!(package["process_attribution"], false);
        }
    }
    assert_eq!(cookies.len(), 9);
    assert_eq!(proof["totals"]["captured_datagrams"], 57);
    for field in [
        "existing_container_identities_unchanged",
        "existing_network_identities_unchanged",
        "existing_volume_inventory_unchanged",
    ] {
        assert_eq!(proof["cleanup"][field], true);
    }
    assert_eq!(proof["cleanup"]["global_prune_used"], false);
}

#[test]
fn database_cache_proof_cross_checks_framed_values_and_negative_packages() {
    let proof: serde_json::Value = serde_json::from_str(&read_repo_file(
        "docs/fixtures/gewyvern_data_breadth_linux_x86_64_20261113.json",
    ))
    .unwrap();
    assert_eq!(proof["release_artifact"], false);
    assert_eq!(proof["status_maturity_promoted"], false);
    assert_eq!(proof["execution"]["packet_prefix_bytes"], 1024);
    assert_eq!(proof["execution"]["existing_stream_event_bytes"], 128);
    let runs = proof["runs"].as_array().unwrap();
    assert_eq!(runs.len(), 3);
    let mut cookies = std::collections::BTreeSet::new();
    let mut packets = 0;
    let mut states = 0;
    for run in runs {
        assert_eq!(run["ok"], true);
        let phases = run["phases"].as_array().unwrap();
        assert_eq!(phases.len(), 2);
        for phase in phases {
            for field in [
                "internal_network",
                "owned_resources_removed",
                "anonymous_volumes_removed_with_container",
            ] {
                assert_eq!(phase[field], true);
            }
            assert_eq!(phase["published_ports"], false);
            assert!(phase["anonymous_volume_ids"].as_array().unwrap().is_empty());
            assert_eq!(phase["packet_counts"]["dropped"], 0);
            assert_eq!(phase["tcp_state_counts"]["dropped"], 0);
            packets += phase["packet_counts"]["total"].as_u64().unwrap();
            states += phase["tcp_state_counts"]["total"].as_u64().unwrap();
            let selected = phase["selected_cookies"].as_array().unwrap();
            assert_eq!(selected.len(), 2);
            for cookie in selected {
                assert!(cookies.insert(cookie.as_u64().unwrap()));
            }
            assert!(cookies.insert(phase["unselected_neighbor_cookie"].as_u64().unwrap()));
            let observations = phase["observations"].as_array().unwrap();
            assert_eq!(observations.len(), 2);
            for (index, observation) in observations.iter().enumerate() {
                assert_eq!(observation["cookie"], selected[index]);
                assert_eq!(observation["client_result"], observation["captured_result"]);
                assert_eq!(
                    observation["captured_sha256"],
                    observation["response_sha256"]
                );
                assert!(observation["response_bytes"].as_u64().unwrap() > 0);
            }
            if phase["protocol"] == "postgres" {
                assert_eq!(
                    observations[0]["client_result"]["sqlstates"],
                    serde_json::json!(["28P01"])
                );
                assert_eq!(
                    observations[1]["client_result"]["sqlstates"],
                    serde_json::json!(["22012"])
                );
                assert_eq!(
                    observations[1]["client_result"]["rows"],
                    serde_json::json!(["42", "43"])
                );
                assert_eq!(observations[1]["client_result"]["ready"], 4);
            } else {
                let replies = &observations[0]["client_result"]["replies"];
                for (index, code) in [
                    (0, "NOAUTH"),
                    (1, "WRONGPASS"),
                    (5, "WRONGTYPE"),
                    (6, "ERR"),
                ] {
                    assert_eq!(replies[index]["code"], code);
                }
                assert_eq!(replies[7]["value"], "42");
                assert_eq!(
                    observations[1]["client_result"]["replies"][1]["kind"],
                    "nil"
                );
                assert_eq!(
                    observations[1]["client_result"]["replies"][3]["kind"],
                    "bulk"
                );
                assert_eq!(
                    observations[1]["client_result"]["replies"][3]["value"],
                    "-ERR not-an-error"
                );
            }
            let packages = phase["packages"].as_array().unwrap();
            assert_eq!(packages.len(), 3);
            assert_eq!(
                packages[0]["matched_cookies"],
                serde_json::json!([selected[0]])
            );
            assert_eq!(
                packages[1]["matched_cookies"],
                serde_json::json!([selected[usize::from(phase["protocol"] == "postgres")]])
            );
            assert_eq!(packages[2]["matched_cookies"], serde_json::json!(selected));
            for package in packages {
                assert_eq!(package["replay_identical"], true);
                assert_eq!(package["unobserved_fragments_explicit"], true);
                assert_eq!(package["process_attribution"], false);
                assert_eq!(package["request_payload_observed"], false);
            }
        }
    }
    assert_eq!(cookies.len(), 18);
    assert_eq!(proof["totals"]["packet_events"], packets);
    assert_eq!(proof["totals"]["tcp_state_events"], states);
    for field in [
        "existing_container_identities_unchanged",
        "existing_network_identities_unchanged",
        "existing_volume_inventory_unchanged",
    ] {
        assert_eq!(proof["cleanup"][field], true);
    }
    assert_eq!(proof["cleanup"]["global_prune_used"], false);
}

#[test]
fn database_boundary_proof_preserves_failed_transactions_and_lossless_values() {
    let proof: serde_json::Value = serde_json::from_str(&read_repo_file(
        "docs/fixtures/gewyvern_data_boundaries_linux_x86_64_20261113.json",
    ))
    .unwrap();
    assert_eq!(proof["release_artifact"], false);
    assert_eq!(proof["status_maturity_promoted"], false);
    assert_eq!(proof["execution"]["forced_tcp_packet_segmentation"], false);
    assert_eq!(proof["execution"]["image_pulls_during_campaign"], false);
    assert_eq!(proof["execution"]["existing_stream_event_bytes"], 128);
    let runs = proof["runs"].as_array().unwrap();
    assert_eq!(runs.len(), 3);
    let mut cookies = std::collections::BTreeSet::new();
    let (mut packets, mut states, mut bytes) = (0, 0, 0);
    for run in runs {
        assert_eq!(run["schema_version"], 2);
        assert_eq!(run["ok"], true);
        let phases = run["phases"].as_array().unwrap();
        assert_eq!(phases.len(), 2);
        for phase in phases {
            assert_eq!(phase["client_read_chunk_bytes"], 7);
            assert_eq!(phase["client_reads_are_packet_boundaries"], false);
            assert_eq!(phase["packet_counts"]["dropped"], 0);
            assert_eq!(phase["tcp_state_counts"]["dropped"], 0);
            assert_eq!(phase["owned_resources_removed"], true);
            packets += phase["packet_counts"]["total"].as_u64().unwrap();
            states += phase["tcp_state_counts"]["total"].as_u64().unwrap();
            let selected = phase["selected_cookies"].as_array().unwrap();
            assert_eq!(selected.len(), 2);
            for cookie in selected {
                assert!(cookies.insert(cookie.as_u64().unwrap()));
            }
            assert!(cookies.insert(phase["unselected_neighbor_cookie"].as_u64().unwrap()));
            let observations = phase["observations"].as_array().unwrap();
            assert_eq!(observations.len(), 2);
            for (index, observation) in observations.iter().enumerate() {
                assert_eq!(observation["cookie"], selected[index]);
                assert_eq!(observation["client_result"], observation["captured_result"]);
                assert_eq!(
                    observation["response_sha256"],
                    observation["captured_sha256"]
                );
                bytes += observation["response_bytes"].as_u64().unwrap();
            }
            let control = &observations[1]["captured_result"];
            match phase["protocol"].as_str().unwrap() {
                "postgres" => {
                    assert_eq!(phase["selected_query_or_command_count"], 10);
                    assert_eq!(
                        control["rows"],
                        serde_json::json!(["42", "43", null, "", "45"])
                    );
                    assert_eq!(
                        control["sqlstates"],
                        serde_json::json!(["22012", "22012", "25P02"])
                    );
                    assert_eq!(
                        control["ready_states"],
                        serde_json::json!(["I", "I", "I", "I", "I", "I", "T", "E", "E", "I", "I"])
                    );
                    assert_eq!(control["command_tags"][5], "ROLLBACK");
                    assert_eq!(control["completed_queries"], 7);
                }
                "redis" => {
                    assert_eq!(phase["selected_query_or_command_count"], 21);
                    assert_eq!(phase["redis_pipeline_commands"], 3);
                    let replies = control["replies"].as_array().unwrap();
                    assert_eq!(replies.len(), 12);
                    assert_eq!(replies[1]["kind"], "nil");
                    assert_eq!(replies[5], serde_json::json!({"kind":"bulk","value":""}));
                    assert_eq!(
                        replies[7],
                        serde_json::json!({"kind":"bulk","value_hex":"00ff0d0a2d455252","bytes":8})
                    );
                    assert_eq!(replies[8]["value"], "-ERR not-an-error");
                    assert_eq!(replies[9]["kind"], "nil");
                    assert_eq!(replies[10], replies[5]);
                    assert!(replies.iter().all(|reply| reply["kind"] != "error"));
                }
                other => panic!("unexpected data protocol {other}"),
            }
            let packages = phase["packages"].as_array().unwrap();
            assert_eq!(packages.len(), 3);
            assert_eq!(
                packages[0]["matched_cookies"],
                serde_json::json!([selected[0]])
            );
            assert_eq!(
                packages[1]["matched_cookies"],
                serde_json::json!([selected[usize::from(phase["protocol"] == "postgres")]])
            );
            for package in packages {
                assert_eq!(package["replay_identical"], true);
                assert_eq!(package["request_payload_observed"], false);
                assert_eq!(package["process_attribution"], false);
            }
        }
    }
    assert_eq!(cookies.len(), 18);
    assert_eq!(proof["totals"]["packet_events"], packets);
    assert_eq!(proof["totals"]["tcp_state_events"], states);
    assert_eq!(proof["totals"]["server_response_bytes"], bytes);
    assert_eq!(
        proof["cleanup"]["existing_volume_inventory_unchanged"],
        true
    );
    assert_eq!(proof["cleanup"]["global_prune_used"], false);
}

#[test]
fn mysql_memcached_proof_checks_error_identity_and_each_candidate_packet() {
    let proof: serde_json::Value = serde_json::from_str(&read_repo_file(
        "docs/fixtures/gewyvern_mysql_memcached_linux_x86_64_20261113.json",
    ))
    .unwrap();
    assert_eq!(proof["release_artifact"], false);
    assert_eq!(proof["status_maturity_promoted"], false);
    assert_eq!(proof["execution"]["host_count"], 1);
    assert_eq!(proof["execution"]["forced_tcp_packet_segmentation"], false);
    assert_eq!(proof["execution"]["image_pulls_during_campaign"], false);
    let runs = proof["runs"].as_array().unwrap();
    assert_eq!(runs.len(), 3);
    let mut cookies = std::collections::BTreeSet::new();
    let (mut packets, mut states, mut bytes, mut replays) = (0, 0, 0, 0);
    for run in runs {
        assert_eq!(run["schema_version"], 2);
        assert_eq!(run["mode"], "mysql-memcached");
        assert_eq!(run["ok"], true);
        assert!(
            run["checks"]
                .as_array()
                .unwrap()
                .iter()
                .any(|check| check == "matched_packet_status_cross_check")
        );
        let phases = run["phases"].as_array().unwrap();
        assert_eq!(phases.len(), 2);
        for phase in phases {
            assert_eq!(phase["ok"], true);
            assert_eq!(phase["package_failures"], serde_json::json!([]));
            assert_eq!(phase["published_ports"], false);
            assert_eq!(phase["internal_network"], true);
            assert_eq!(phase["owned_resources_removed"], true);
            assert_eq!(phase["packet_counts"]["dropped"], 0);
            assert_eq!(phase["tcp_state_counts"]["dropped"], 0);
            packets += phase["packet_counts"]["total"].as_u64().unwrap();
            states += phase["tcp_state_counts"]["total"].as_u64().unwrap();
            let selected = phase["selected_cookies"].as_array().unwrap();
            assert_eq!(selected.len(), 2);
            for cookie in selected {
                assert!(cookies.insert(cookie.as_u64().unwrap()));
            }
            assert!(cookies.insert(phase["unselected_neighbor_cookie"].as_u64().unwrap()));
            let observations = phase["observations"].as_array().unwrap();
            assert_eq!(observations.len(), 2);
            for (index, observation) in observations.iter().enumerate() {
                assert_eq!(observation["cookie"], selected[index]);
                assert_eq!(observation["client_result"], observation["captured_result"]);
                assert_eq!(
                    observation["response_sha256"],
                    observation["captured_sha256"]
                );
                bytes += observation["response_bytes"].as_u64().unwrap();
            }
            let packages = phase["packages"].as_array().unwrap();
            match phase["protocol"].as_str().unwrap() {
                "mysql" => {
                    assert_eq!(phase["selected_query_or_command_count"], 5);
                    assert_eq!(
                        observations[0]["captured_result"]["auth"],
                        serde_json::json!({"error":1045,"sqlstate":"28000"})
                    );
                    assert_eq!(
                        observations[1]["captured_result"]["results"],
                        serde_json::json!([
                            {"row":"42"},{"error":1064,"sqlstate":"42000"},{"row":null},{"row":""},{"row":"43"}
                        ])
                    );
                    assert_eq!(observations[1]["captured_result"]["ping"], true);
                    assert_eq!(packages.len(), 3);
                    for (index, selected_index) in [0, 1, 1].into_iter().enumerate() {
                        assert_eq!(
                            packages[index]["matched_cookies"],
                            serde_json::json!([selected[selected_index]])
                        );
                    }
                }
                "memcached" => {
                    assert_eq!(phase["selected_query_or_command_count"], 13);
                    let replies = observations[0]["captured_result"]["replies"]
                        .as_array()
                        .unwrap();
                    assert_eq!(
                        replies
                            .iter()
                            .map(|reply| reply["status"].as_u64().unwrap())
                            .collect::<Vec<_>>(),
                        [1, 5, 3, 0, 0, 129, 0, 0]
                    );
                    assert_eq!(replies[1]["opcode"], 14);
                    assert_eq!(replies[6]["value_hex"], "3432");
                    assert_eq!(
                        observations[1]["captured_result"]["replies"][1]["value_hex"],
                        ""
                    );
                    assert_eq!(
                        observations[1]["captured_result"]["replies"][3]["value_hex"],
                        "00ff0d0a2d455252"
                    );
                    assert_eq!(packages.len(), 4);
                    for (index, package) in packages.iter().enumerate() {
                        let expected = if index < 2 {
                            serde_json::json!(selected)
                        } else {
                            serde_json::json!([selected[0]])
                        };
                        assert_eq!(package["matched_cookies"], expected);
                    }
                }
                other => panic!("unexpected database/cache protocol {other}"),
            }
            for package in packages {
                replays += 1;
                assert_eq!(package["replay_identical"], true);
                assert_eq!(package["unobserved_fragments_explicit"], true);
                assert_eq!(package["process_attribution"], false);
                assert_eq!(package["request_payload_observed"], false);
            }
        }
    }
    assert_eq!(cookies.len(), 18);
    assert_eq!(replays, 21);
    assert_eq!(proof["totals"]["packet_events"], packets);
    assert_eq!(proof["totals"]["tcp_state_events"], states);
    assert_eq!(proof["totals"]["server_response_bytes"], bytes);
    assert_eq!(proof["totals"]["package_replays"], replays);
    for field in [
        "existing_container_identities_unchanged",
        "existing_network_identities_unchanged",
        "existing_volume_inventory_unchanged",
    ] {
        assert_eq!(proof["cleanup"][field], true);
    }
    assert_eq!(proof["cleanup"]["global_prune_used"], false);
    assert_eq!(proof["postgres_redis_control"]["ok"], true);
}

#[test]
fn smtp_proof_separates_command_success_from_message_outcomes() {
    let proof: serde_json::Value = serde_json::from_str(&read_repo_file(
        "docs/fixtures/gewyvern_smtp_linux_x86_64_20261113.json",
    ))
    .unwrap();
    assert_eq!(proof["release_artifact"], false);
    assert_eq!(proof["status_maturity_promoted"], false);
    assert_eq!(proof["execution"]["host_count"], 1);
    assert_eq!(proof["execution"]["image_pulls_during_campaign"], false);
    assert_eq!(proof["execution"]["real_post_body_denial_positive"], false);
    assert_eq!(proof["before_fix"]["ok"], false);
    assert_eq!(
        proof["before_fix"]["package_failures"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    let runs = proof["runs"].as_array().unwrap();
    assert_eq!(runs.len(), 3);
    let (mut packets, mut states, mut bytes, mut replays) = (0, 0, 0, 0);
    let mut cookies = std::collections::BTreeSet::new();
    for run in runs {
        assert_eq!(run["ok"], true);
        assert_eq!(run["mode"], "smtp-breadth");
        let phases = run["phases"].as_array().unwrap();
        assert_eq!(phases.len(), 1);
        let phase = &phases[0];
        assert_eq!(phase["protocol"], "smtp");
        assert_eq!(phase["package_failures"], serde_json::json!([]));
        for field in ["ok", "owned_resources_removed", "internal_network"] {
            assert_eq!(phase[field], true);
        }
        assert_eq!(phase["published_ports"], false);
        assert_eq!(phase["packet_counts"]["dropped"], 0);
        assert_eq!(phase["tcp_state_counts"]["dropped"], 0);
        assert_eq!(phase["selected_query_or_command_count"], 19);
        packets += phase["packet_counts"]["total"].as_u64().unwrap();
        states += phase["tcp_state_counts"]["total"].as_u64().unwrap();
        let selected = phase["selected_cookies"].as_array().unwrap();
        assert_eq!(selected.len(), 2);
        for cookie in selected {
            assert!(cookies.insert(cookie.as_u64().unwrap()));
        }
        assert!(cookies.insert(phase["unselected_neighbor_cookie"].as_u64().unwrap()));
        let observations = phase["observations"].as_array().unwrap();
        assert_eq!(observations.len(), 2);
        for (index, observation) in observations.iter().enumerate() {
            assert_eq!(observation["cookie"], selected[index]);
            assert_eq!(observation["client_result"], observation["captured_result"]);
            assert_eq!(
                observation["response_sha256"],
                observation["captured_sha256"]
            );
            bytes += observation["response_bytes"].as_u64().unwrap();
            let replies = observation["client_result"]["replies"].as_array().unwrap();
            let codes: Vec<_> = replies
                .iter()
                .map(|r| r["code"].as_u64().unwrap())
                .collect();
            assert_eq!(
                codes,
                if index == 0 {
                    vec![220, 250, 535, 530, 250, 221]
                } else {
                    vec![
                        220, 250, 235, 503, 250, 550, 250, 354, 250, 250, 250, 250, 354, 250, 221,
                    ]
                }
            );
            assert!(replies[1]["lines"].as_array().unwrap().len() > 1);
            if index == 0 {
                assert_eq!(replies[4]["lines"][0], "2.0.0 Ok");
            } else {
                for at in [8, 13] {
                    assert!(
                        replies[at]["lines"][0]
                            .as_str()
                            .unwrap()
                            .starts_with("2.0.0 Ok: queued as ")
                    );
                }
                assert_eq!(replies[9]["lines"][0], "2.0.0 Ok");
            }
        }
        let packages = phase["packages"].as_array().unwrap();
        assert_eq!(packages.len(), 8);
        let mut paths = std::collections::BTreeSet::new();
        for package in packages {
            let path = package["path"].as_str().unwrap();
            assert!(paths.insert(path));
            let matched = package["matched_cookies"].as_array().unwrap();
            let expected = match path {
                "protocols/smtp/session/main.gewy" => selected.clone(),
                "protocols/smtp/auth-denied/main.gewy" => vec![selected[0].clone()],
                "protocols/smtp/data-denied/main.gewy" => vec![],
                "protocols/smtp/auth/main.gewy"
                | "protocols/smtp/mail/main.gewy"
                | "protocols/smtp/rcpt/main.gewy"
                | "protocols/smtp/rcpt-denied/main.gewy"
                | "protocols/smtp/data/main.gewy" => vec![selected[1].clone()],
                _ => panic!("unexpected SMTP package {path}"),
            };
            assert_eq!(*matched, expected);
            assert_eq!(package["replay_identical"], true);
            assert_eq!(package["process_attribution"], false);
            assert_eq!(package["request_payload_observed"], false);
            assert_eq!(
                package["source_sha256"],
                proof["artifact_bindings"]["build"][path]
            );
            replays += 1;
        }
    }
    assert_eq!(proof["totals"]["packet_events"], packets);
    assert_eq!(proof["totals"]["tcp_state_events"], states);
    assert_eq!(proof["totals"]["server_response_bytes"], bytes);
    assert_eq!(proof["totals"]["package_replays"], replays);
    assert_eq!(proof["messaging_control"]["ok"], true);
    assert_eq!(proof["fresh_http_captures"].as_array().unwrap().len(), 3);
    for http in proof["fresh_http_captures"].as_array().unwrap() {
        assert_eq!(http["ok"], true);
    }
    for key in [
        "existing_container_identities_unchanged",
        "existing_network_identities_unchanged",
        "existing_volume_inventory_unchanged",
    ] {
        assert_eq!(proof["cleanup"][key], true);
    }
    assert_eq!(proof["cleanup"]["global_prune_used"], false);
}

#[test]
fn pop3_proof_preserves_raw_mailbox_bytes_and_discloses_server_size_quirk() {
    let proof: serde_json::Value = serde_json::from_str(&read_repo_file(
        "docs/fixtures/gewyvern_pop3_linux_x86_64_20261113.json",
    ))
    .unwrap();
    assert_eq!(proof["release_artifact"], false);
    assert_eq!(proof["status_maturity_promoted"], false);
    assert_eq!(proof["execution"]["host_count"], 1);
    assert_eq!(proof["execution"]["image_pulls_during_campaign"], false);
    assert_eq!(
        proof["execution"]["breadth_event_dump_stdout_limit"],
        2 * 1024 * 1024
    );
    assert_eq!(proof["before_fix"]["ok"], false);
    assert_eq!(
        proof["before_fix"]["package_failures"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    let runs = proof["runs"].as_array().unwrap();
    assert_eq!(runs.len(), 3);
    let (mut packets, mut states, mut bytes, mut replays) = (0, 0, 0, 0);
    for run in runs {
        assert_eq!(run["ok"], true);
        assert_eq!(run["mode"], "pop3-breadth");
        let phases = run["phases"].as_array().unwrap();
        assert_eq!(phases.len(), 1);
        let phase = &phases[0];
        assert_eq!(phase["protocol"], "pop3");
        assert_eq!(phase["package_failures"], serde_json::json!([]));
        for field in ["ok", "owned_resources_removed", "internal_network"] {
            assert_eq!(phase[field], true);
        }
        assert_eq!(phase["published_ports"], false);
        assert_eq!(phase["packet_counts"]["dropped"], 0);
        assert_eq!(phase["tcp_state_counts"]["dropped"], 0);
        assert_eq!(phase["selected_query_or_command_count"], 20);
        packets += phase["packet_counts"]["total"].as_u64().unwrap();
        states += phase["tcp_state_counts"]["total"].as_u64().unwrap();
        let selected = phase["selected_cookies"].as_array().unwrap();
        assert_eq!(selected.len(), 2);
        assert!(!selected.contains(&phase["unselected_neighbor_cookie"]));
        let observations = phase["observations"].as_array().unwrap();
        assert_eq!(observations.len(), 2);
        for (index, observation) in observations.iter().enumerate() {
            assert_eq!(observation["client_result"], observation["captured_result"]);
            assert_eq!(
                observation["response_sha256"],
                observation["captured_sha256"]
            );
            assert_eq!(observation["cookie"], selected[index]);
            bytes += observation["response_bytes"].as_u64().unwrap();
            let replies = observation["client_result"]["replies"].as_array().unwrap();
            assert_eq!(replies.len(), if index == 0 { 5 } else { 17 });
            if index == 0 {
                assert_eq!(replies[2]["status"], "-ERR invalid password");
                assert_eq!(replies[3]["status"], "-ERR user not authenticated");
                continue;
            }
            assert_eq!(replies[2]["status"], "+OK signed in");
            assert_eq!(replies[6]["ok"], false);
            assert_eq!(replies[12]["ok"], false);
            assert_eq!(replies[14]["status"], replies[3]["status"]);
            assert_eq!(replies[15]["body_hex"], replies[4]["body_hex"]);
            let retrievals = observation["client_result"]["retrievals"]
                .as_array()
                .unwrap();
            assert_eq!(retrievals.len(), 2);
            for retrieval in retrievals {
                assert_eq!(retrieval["size_conformant"], false);
                assert_eq!(retrieval["known_mailpit_extra_crlf"], true);
                assert_eq!(
                    retrieval["unstuffed_octets"].as_u64().unwrap(),
                    retrieval["declared_octets"].as_u64().unwrap() + 2
                );
            }
        }
        let packages = phase["packages"].as_array().unwrap();
        assert_eq!(packages.len(), 3);
        for package in packages {
            let path = package["path"].as_str().unwrap();
            let cookie = match path {
                "protocols/pop3/auth-denied/main.gewy" => &selected[0],
                "protocols/pop3/auth/main.gewy" | "protocols/pop3/list/main.gewy" => &selected[1],
                _ => panic!("unexpected POP3 package {path}"),
            };
            assert_eq!(package["matched_cookies"], serde_json::json!([cookie]));
            assert_eq!(package["replay_identical"], true);
            assert_eq!(package["process_attribution"], false);
            assert_eq!(package["request_payload_observed"], false);
            assert_eq!(
                package["source_sha256"],
                proof["artifact_bindings"]["build"][path]
            );
            replays += 1;
        }
    }
    assert_eq!(proof["totals"]["packet_events"], packets);
    assert_eq!(proof["totals"]["tcp_state_events"], states);
    assert_eq!(proof["totals"]["server_response_bytes"], bytes);
    assert_eq!(proof["totals"]["package_replays"], replays);
    assert_eq!(proof["smtp_control"]["ok"], true);
    let http = proof["fresh_http_captures"].as_array().unwrap();
    assert_eq!(http.len(), 3);
    assert!(http.iter().all(|run| run["ok"] == true));
    for key in [
        "existing_container_identities_unchanged",
        "existing_network_identities_unchanged",
        "existing_volume_inventory_unchanged",
    ] {
        assert_eq!(proof["cleanup"][key], true);
    }
    assert_eq!(proof["cleanup"]["global_prune_used"], false);
}

#[test]
fn rtsp_proof_separates_control_success_from_refusal_and_keepalive() {
    let proof: serde_json::Value = serde_json::from_str(&read_repo_file(
        "docs/fixtures/gewyvern_rtsp_linux_x86_64_20261113.json",
    ))
    .unwrap();
    assert_eq!(proof["release_artifact"], false);
    assert_eq!(proof["status_maturity_promoted"], false);
    assert_eq!(proof["execution"]["host_count"], 1);
    assert_eq!(proof["execution"]["product_max_header_bytes"], 512);
    assert_eq!(
        proof["execution"]["full_dialogue_correlation_in_product"],
        false
    );
    assert_eq!(proof["before_fix"]["ok"], false);
    assert_eq!(
        proof["before_fix"]["package_failures"]
            .as_array()
            .unwrap()
            .len(),
        4
    );
    let runs = proof["runs"].as_array().unwrap();
    assert_eq!(runs.len(), 3);
    let (mut packets, mut states, mut bytes, mut replays) = (0, 0, 0, 0);
    for run in runs {
        assert_eq!(run["ok"], true);
        assert_eq!(run["mode"], "rtsp-breadth");
        let phases = run["phases"].as_array().unwrap();
        assert_eq!(phases.len(), 1);
        let phase = &phases[0];
        assert_eq!(phase["protocol"], "rtsp");
        assert_eq!(phase["package_failures"], serde_json::json!([]));
        for field in ["ok", "owned_resources_removed", "internal_network"] {
            assert_eq!(phase[field], true);
        }
        assert_eq!(phase["published_ports"], false);
        assert_eq!(phase["packet_counts"]["dropped"], 0);
        assert_eq!(phase["tcp_state_counts"]["dropped"], 0);
        assert_eq!(phase["selected_query_or_command_count"], 11);
        packets += phase["packet_counts"]["total"].as_u64().unwrap();
        states += phase["tcp_state_counts"]["total"].as_u64().unwrap();
        let selected = phase["selected_cookies"].as_array().unwrap();
        assert_eq!(selected.len(), 2);
        assert!(!selected.contains(&phase["unselected_neighbor_cookie"]));
        let observations = phase["observations"].as_array().unwrap();
        assert_eq!(observations.len(), 2);
        for (index, observation) in observations.iter().enumerate() {
            assert_eq!(observation["client_result"], observation["captured_result"]);
            assert_eq!(
                observation["response_sha256"],
                observation["captured_sha256"]
            );
            assert_eq!(observation["cookie"], selected[index]);
            bytes += observation["response_bytes"].as_u64().unwrap();
            let replies = observation["client_result"]["replies"].as_array().unwrap();
            let codes: Vec<_> = replies.iter().map(|reply| reply["code"].clone()).collect();
            assert_eq!(
                serde_json::json!(codes),
                if index == 0 {
                    serde_json::json!([200, 404])
                } else {
                    serde_json::json!([200, 200, 461, 200, 200, 200, 200, 200, 200])
                }
            );
            for (at, reply) in replies.iter().enumerate() {
                assert_eq!(reply["cseq"], at + 1);
            }
            if index == 1 {
                assert_eq!(replies[1]["headers"]["content-type"], "application/sdp");
                assert!(replies[1]["body_bytes"].as_u64().unwrap() > 0);
                assert!(replies[2]["headers"]["session"].is_string());
                let session = &replies[3]["headers"]["session"];
                assert!(session.is_string());
                for reply in &replies[4..8] {
                    assert_eq!(&reply["headers"]["session"], session);
                }
                for at in [4, 7] {
                    assert!(
                        replies[at]["headers"]["rtp-info"]
                            .as_str()
                            .unwrap()
                            .starts_with("url=rtsp://")
                    );
                }
                for at in [5, 6] {
                    assert!(replies[at]["headers"]["rtp-info"].is_null());
                }
            }
        }
        let packages = phase["packages"].as_array().unwrap();
        assert_eq!(packages.len(), 4);
        let mut paths = std::collections::BTreeSet::new();
        for package in packages {
            let path = package["path"].as_str().unwrap();
            assert!(paths.insert(path));
            let expected = match path {
                "protocols/rtsp/options/main.gewy" => selected.clone(),
                "protocols/rtsp/describe/main.gewy"
                | "protocols/rtsp/setup/main.gewy"
                | "protocols/rtsp/play/main.gewy" => vec![selected[1].clone()],
                _ => panic!("unexpected RTSP package {path}"),
            };
            assert_eq!(package["matched_cookies"], serde_json::json!(expected));
            assert_eq!(package["replay_identical"], true);
            assert_eq!(package["request_payload_observed"], false);
            assert_eq!(package["process_attribution"], false);
            assert_eq!(
                package["source_sha256"],
                proof["artifact_bindings"]["build"][path]
            );
            replays += 1;
        }
    }
    assert_eq!(proof["totals"]["packet_events"], packets);
    assert_eq!(proof["totals"]["tcp_state_events"], states);
    assert_eq!(proof["totals"]["server_response_bytes"], bytes);
    assert_eq!(proof["totals"]["package_replays"], replays);
    assert_eq!(proof["pop3_control"]["ok"], true);
    let http = proof["fresh_http_captures"].as_array().unwrap();
    assert_eq!(http.len(), 3);
    assert!(http.iter().all(|run| run["ok"] == true));
    for key in [
        "existing_container_identities_unchanged",
        "existing_network_identities_unchanged",
        "existing_volume_inventory_unchanged",
    ] {
        assert_eq!(proof["cleanup"][key], true);
    }
    assert_eq!(proof["cleanup"]["global_prune_used"], false);
}

#[test]
fn messaging_proof_preserves_session_resume_and_byte_counted_message_boundaries() {
    let proof: serde_json::Value = serde_json::from_str(&read_repo_file(
        "docs/fixtures/gewyvern_messaging_linux_x86_64_20261113.json",
    ))
    .unwrap();
    assert_eq!(proof["release_artifact"], false);
    assert_eq!(proof["status_maturity_promoted"], false);
    assert_eq!(proof["execution"]["host_count"], 1);
    assert_eq!(proof["execution"]["image_pulls_during_campaign"], false);
    let runs = proof["runs"].as_array().unwrap();
    assert_eq!(runs.len(), 3);
    let (mut packets, mut states, mut bytes, mut replays) = (0, 0, 0, 0);
    let mut cookies = std::collections::BTreeSet::new();
    for run in runs {
        assert_eq!(run["ok"], true);
        assert_eq!(run["mode"], "messaging-breadth");
        let phases = run["phases"].as_array().unwrap();
        assert_eq!(phases.len(), 2);
        for phase in phases {
            assert_eq!(phase["ok"], true);
            assert_eq!(phase["package_failures"], serde_json::json!([]));
            assert_eq!(phase["owned_resources_removed"], true);
            assert_eq!(phase["published_ports"], false);
            assert_eq!(phase["internal_network"], true);
            assert_eq!(phase["packet_counts"]["dropped"], 0);
            assert_eq!(phase["tcp_state_counts"]["dropped"], 0);
            packets += phase["packet_counts"]["total"].as_u64().unwrap();
            states += phase["tcp_state_counts"]["total"].as_u64().unwrap();
            let selected = phase["selected_cookies"].as_array().unwrap();
            assert_eq!(selected.len(), 2);
            for cookie in selected {
                assert!(cookies.insert(cookie.as_u64().unwrap()));
            }
            assert!(cookies.insert(phase["unselected_neighbor_cookie"].as_u64().unwrap()));
            let observations = phase["observations"].as_array().unwrap();
            assert_eq!(observations.len(), 2);
            for (index, observation) in observations.iter().enumerate() {
                assert_eq!(observation["cookie"], selected[index]);
                assert_eq!(observation["client_result"], observation["captured_result"]);
                assert_eq!(
                    observation["response_sha256"],
                    observation["captured_sha256"]
                );
                bytes += observation["response_bytes"].as_u64().unwrap();
            }
            let replies = observations[1]["captured_result"]["replies"]
                .as_array()
                .unwrap();
            let packages = phase["packages"].as_array().unwrap();
            match phase["protocol"].as_str().unwrap() {
                "mqtt" => {
                    assert_eq!(phase["selected_query_or_command_count"], 9);
                    assert_eq!(observations[0]["captured_result"]["replies"][0]["code"], 2);
                    assert_eq!(
                        replies[0],
                        serde_json::json!({"kind":"connack","session_present":true,"code":0})
                    );
                    assert_eq!(replies[1], serde_json::json!({"kind":"puback","id":7}));
                    assert_eq!(replies[2], serde_json::json!({"kind":"pubrec","id":8}));
                    assert_eq!(replies[3], serde_json::json!({"kind":"pubcomp","id":8}));
                    assert_eq!(replies[4]["value_hex"], "00ff0d0a2d455252");
                    assert_eq!(replies[6]["kind"], "pingresp");
                    assert_eq!(packages.len(), 6);
                    for (index, package) in packages.iter().enumerate() {
                        assert_eq!(
                            package["matched_cookies"],
                            if index == 1 {
                                serde_json::json!(selected)
                            } else {
                                serde_json::json!([selected[1]])
                            }
                        );
                    }
                }
                "nats" => {
                    let replies: Vec<_> = replies
                        .iter()
                        .enumerate()
                        .filter(|(index, reply)| *index == 0 || reply["kind"] != "info")
                        .map(|(_, reply)| reply)
                        .collect();
                    assert_eq!(phase["selected_query_or_command_count"], 16);
                    assert_eq!(
                        observations[0]["captured_result"]["replies"][1]["message"],
                        "Authorization Violation"
                    );
                    assert_eq!(replies[3]["value_hex"], "00ff0d0a2d455252");
                    assert_eq!(replies[5]["value_bytes"], 0);
                    assert_eq!(
                        replies[7]["value_hex"],
                        "2d455252206e6f742d616e2d6572726f72"
                    );
                    assert_eq!(replies[9]["kind"], "error");
                    assert_eq!(replies[10]["kind"], "pong");
                    assert_eq!(replies[11]["value_hex"], "3433");
                    assert_eq!(replies[12]["kind"], "pong");
                    assert_eq!(packages.len(), 3);
                    for (index, package) in packages.iter().enumerate() {
                        assert_eq!(
                            package["matched_cookies"],
                            if index < 2 {
                                serde_json::json!(selected)
                            } else {
                                serde_json::json!([selected[1]])
                            }
                        );
                    }
                }
                other => panic!("unexpected messaging protocol {other}"),
            }
            for package in packages {
                replays += 1;
                assert_eq!(package["replay_identical"], true);
                assert_eq!(package["process_attribution"], false);
                assert_eq!(package["request_payload_observed"], false);
            }
        }
    }
    assert_eq!(cookies.len(), 18);
    assert_eq!(replays, 27);
    assert_eq!(proof["totals"]["packet_events"], packets);
    assert_eq!(proof["totals"]["tcp_state_events"], states);
    assert_eq!(proof["totals"]["server_response_bytes"], bytes);
    for field in [
        "existing_container_identities_unchanged",
        "existing_network_identities_unchanged",
        "existing_volume_inventory_unchanged",
    ] {
        assert_eq!(proof["cleanup"][field], true);
    }
    assert_eq!(proof["cleanup"]["global_prune_used"], false);
    assert_eq!(proof["mysql_memcached_control"]["ok"], true);
}

#[test]
fn linux_memory_soak_proof_distinguishes_reclaimable_pages_from_live_objects() {
    let proof: serde_json::Value = serde_json::from_str(&read_repo_file(
        "docs/fixtures/gewyvern_capture_memory_soak_linux_x86_64_20261113.json",
    ))
    .unwrap();
    assert_eq!(proof["release_artifact"], false);
    assert_eq!(
        proof["execution"]["builds_or_tests_concurrent_with_load"],
        false
    );
    let result = &proof["result"];
    assert_eq!(result["total_load_seconds"], 900);
    assert_eq!(result["forced_trim_during_load"], false);
    let cycles = result["cycles"].as_array().unwrap();
    assert_eq!(cycles.len(), 3);
    let mut measured = 0;
    for cycle in cycles {
        let load = &cycle["load"];
        assert!(load["elapsed_seconds"].as_f64().unwrap() >= 300.0);
        assert_eq!(load["measured_output_failures"], 0);
        assert_eq!(load["measured_events"], load["measured_delivered_events"]);
        measured += load["measured_events"].as_u64().unwrap();
        for counter in ["threads", "file_descriptors"] {
            assert_eq!(cycle["idle"][counter], result["before"][counter]);
        }
    }
    assert!(measured > 70_000_000);
    assert_eq!(proof["interpretation"]["measured_events"], measured);
    let reclaimed = result["before_trim"]["rss_kib"]
        .as_u64()
        .unwrap()
        .checked_sub(result["after_trim"]["rss_kib"].as_u64().unwrap())
        .unwrap();
    assert_eq!(proof["interpretation"]["trim_reclaimed_rss_kib"], reclaimed);
    assert!(reclaimed > 0);
    assert_eq!(
        proof["interpretation"]["post_teardown_nonfree_is_exact_live_rust"],
        false
    );
    assert_eq!(
        proof["interpretation"]["normal_capture_allocator_policy_changed"],
        false
    );
    for case in proof["allocation_lifetime_regression"]["cases"]
        .as_array()
        .unwrap()
    {
        assert_eq!(case["requested_bytes"], case["released_bytes"]);
        assert_eq!(case["alloc_calls"], case["dealloc_calls"]);
    }
    assert!(
        proof["interpretation"]["not_claimed"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v == "indefinite leak freedom")
    );
}

#[test]
fn hour_memory_proof_separates_live_objects_samples_and_allocator_caches() {
    let proof: serde_json::Value = serde_json::from_str(&read_repo_file(
        "docs/fixtures/gewyvern_capture_memory_hour_linux_x86_64_20261113.json",
    ))
    .unwrap();
    assert_eq!(proof["release_artifact"], false);
    assert_eq!(
        proof["execution"]["builds_or_tests_concurrent_with_load"],
        false
    );
    let result = &proof["result"];
    assert_eq!(result["schema_version"], 2);
    assert_eq!(result["total_load_seconds"], 3600);
    assert_eq!(result["forced_trim_during_load"], false);
    let cycles = result["cycles"].as_array().unwrap();
    assert_eq!(cycles.len(), 3);
    let baseline = &cycles[0]["clean"]["rust_allocations"];
    assert!(baseline["live_requested_bytes"].as_u64().unwrap() > 0);
    let mut events = 0;
    for cycle in cycles {
        let load = &cycle["load"];
        assert!(load["elapsed_seconds"].as_f64().unwrap() >= 1200.0);
        assert_eq!(load["measured_output_failures"], 0);
        assert_eq!(load["measured_events"], load["measured_delivered_events"]);
        assert_eq!(
            load["analysis_latency"]["requests"],
            load["measured_events"]
        );
        assert_eq!(load["observation_complete"], true);
        events += load["measured_events"].as_u64().unwrap();
        let journal = &load["observation_journal"];
        assert!(journal["memory_sample_count"].as_u64().unwrap() >= 1200);
        assert_eq!(journal["heap_sample_count"], 41);
        assert_eq!(journal["retained_memory_samples"], 0);
        assert_eq!(journal["retained_heap_samples"], 0);
        assert_eq!(journal["journal_buffer_bytes"], 16384);
        assert_eq!(&cycle["clean"]["rust_allocations"], baseline);
        for counter in ["threads", "file_descriptors"] {
            assert_eq!(cycle["clean"][counter], result["before"][counter]);
        }
    }
    assert!(events > 250_000_000);
    assert_eq!(proof["interpretation"]["measured_events"], events);
    let reclaimed = result["before_trim"]["rss_kib"].as_u64().unwrap()
        - result["after_trim"]["rss_kib"].as_u64().unwrap();
    assert_eq!(proof["interpretation"]["trim_reclaimed_rss_kib"], reclaimed);
    assert!(reclaimed > 0);
    for name in ["default_cache", "disabled_cache"] {
        let control = &proof["observer_controls"][name];
        assert_eq!(control["traffic_generated"], false);
        assert_eq!(control["bpf_attached"], false);
        assert_eq!(control["iterations_per_thread"], 256);
        for series in ["main", "worker"] {
            let samples = &control[series];
            assert_eq!(samples["sample_count"], 256);
            for counter in ["rust_live_requested_bytes", "rust_live_allocations"] {
                assert_eq!(samples[counter]["min"], samples[counter]["max"]);
            }
            if name == "disabled_cache" {
                assert_eq!(
                    samples["allocator_nonfree_bytes"]["min"],
                    samples["allocator_nonfree_bytes"]["max"]
                );
            }
        }
        assert_eq!(
            control["after_thread_exit"]["rust_allocations"],
            control["before"]["rust_allocations"]
        );
        assert_eq!(control["after_thread_exit"]["threads"], 1);
    }
    assert_eq!(
        proof["interpretation"]["normal_capture_allocator_policy_changed"],
        false
    );
    assert_eq!(
        proof["interpretation"]["audited_throughput_is_ordinary_build_benchmark"],
        false
    );
    let cache_capture = &proof["cache_disabled_capture"];
    assert_eq!(cache_capture["total_load_seconds"], 900);
    assert_eq!(cache_capture["forced_trim_during_load"], false);
    let controls = cache_capture["cycles"].as_array().unwrap();
    assert_eq!(controls.len(), 3);
    let mut control_events = 0;
    for cycle in controls {
        assert!(cycle["load"]["elapsed_seconds"].as_f64().unwrap() >= 300.0);
        assert_eq!(cycle["load"]["measured_output_failures"], 0);
        assert_eq!(
            cycle["load"]["measured_events"],
            cycle["load"]["measured_delivered_events"]
        );
        assert_eq!(
            cycle["clean"]["rust_allocations"],
            controls[0]["clean"]["rust_allocations"]
        );
        control_events += cycle["load"]["measured_events"].as_u64().unwrap();
    }
    assert_eq!(
        proof["interpretation"]["cache_disabled_measured_events"],
        control_events
    );
    assert_eq!(
        controls[1]["clean"]["allocator"]["nonfree_upper_bound_bytes"],
        controls[2]["clean"]["allocator"]["nonfree_upper_bound_bytes"]
    );
    assert!(
        proof["interpretation"]["not_claimed"]
            .as_array()
            .unwrap()
            .iter()
            .any(|claim| claim == "indefinite leak freedom")
    );
}

#[test]
fn remote_host_validation_records_phase_timings() {
    let remote_host = read_repo_file("src/validation_harness/remote_host.rs");
    let entrypoints = read_repo_file("docs/script-entrypoints.md");

    assert!(remote_host.contains("struct PhaseTiming"));
    assert!(remote_host.contains("measure_phase(&mut phase_timings, \"remote_preflight\""));
    assert!(remote_host.contains("measure_phase(&mut phase_timings, \"workspace_sync\""));
    assert!(remote_host.contains("compute_local_workspace_sync_key(options.target_kind)"));
    assert!(remote_host.contains("compute_git_workspace_sync_key"));
    assert!(remote_host.contains("compute_dirty_git_workspace_sync_key"));
    assert!(remote_host.contains("try_reuse_dirty_workspace_sync_key_cache"));
    assert!(remote_host.contains("remote-workspace-sync-cache"));
    assert!(remote_host.contains("format!(\"{}.txt\", target_kind.as_str())"));
    assert!(
        remote_host.contains(".args([\"status\", \"--porcelain=v1\", \"--untracked-files=all\"])")
    );
    assert!(remote_host.contains("\"git:{head}\""));
    assert!(remote_host.contains("git-dirty:"));
    assert!(remote_host.contains("ssh_control_path_template"));
    assert!(remote_host.contains("default_ssh_control_path_template"));
    assert!(remote_host.contains("validate_ssh_control_path_template"));
    assert!(remote_host.contains("SSH_CONTROL_TEMP_SUFFIX_RESERVE"));
    assert!(remote_host.contains("MAX_SSH_CONTROL_PATH_BYTES"));
    assert!(remote_host.contains("shell_single_quote(&control_path)"));
    assert!(remote_host.contains("ensure_ssh_control_master"));
    assert!(remote_host.contains("close_ssh_control_master"));
    assert!(remote_host.contains("ControlMaster=yes"));
    assert!(remote_host.contains(".arg(\"-fN\")"));
    assert!(remote_host.contains(".arg(\"check\")"));
    assert!(remote_host.contains(".arg(\"exit\")"));
    assert!(remote_host.contains("ControlMaster=auto"));
    assert!(remote_host.contains("ControlPersist=60"));
    assert!(remote_host.contains("ControlPath="));
    assert!(remote_host.contains("rsync_ssh_command"));
    assert!(remote_host.contains("remote_workspace_sync_key_matches"));
    assert!(remote_host.contains("write_remote_workspace_sync_key"));
    assert!(remote_host.contains(".gewy-workspace-sync-key"));
    assert!(remote_host.contains("workspace sync cache hit; skipping rsync"));
    assert!(remote_host.contains("measure_phase(&mut phase_timings, \"remote_package_build\""));
    assert!(remote_host.contains(
        "measure_phase(\n                &mut phase_timings,\n                \"remote_leserpent_control_plane_aot\""
    ));
    assert!(
        remote_host.contains("measure_phase(&mut phase_timings, \"remote_linux_target_check\"")
    );
    assert!(remote_host.contains("measure_phase(&mut phase_timings, \"remote_rust_quality\""));
    assert!(remote_host.contains("measure_phase(&mut phase_timings, \"remote_package_smoke\""));
    assert!(remote_host.contains("measure_phase(&mut phase_timings, \"remote_runtime_smoke\""));
    assert!(remote_host.contains("\"remote_ebpf_validator_build\""));
    assert!(remote_host.contains("measure_phase(phase_timings, \"remote_ebpf_attach\""));
    assert!(remote_host.contains("REMOTE_EBPF_HELPER"));
    assert!(remote_host.contains("ebpf_helper_available"));
    assert!(remote_host.contains("ebpf_helper_version"));
    assert!(remote_host.contains("ebpf_helper_state"));
    assert!(remote_host.contains("grep -Fxq 'protocol=1'"));
    assert!(remote_host.contains("env!(\"CARGO_PKG_VERSION\")"));
    assert!(!remote_host.contains("sudo -n env"));
    assert!(
        remote_host.contains("measure_phase(&mut phase_timings, \"remote_workspace_materialize\"")
    );
    assert!(remote_host.contains("measure_phase(&mut phase_timings, \"remote_workspace_cleanup\""));
    assert!(remote_host.contains("remote-phase-timings.txt"));
    assert!(remote_host.contains("fn has_command(name: &str) -> bool"));
    assert!(remote_host.contains("env::split_paths(&path)"));
    assert!(!remote_host.contains(".arg(format!(\"command -v {name} >/dev/null 2>&1\"))"));
    assert!(remote_host.contains("checks.push(\"remote_phase_timings\".to_string())"));
    assert!(remote_host.contains("write_remote_ebpf_history"));
    assert!(remote_host.contains("remote-ebpf-history.jsonl"));
    assert!(remote_host.contains("remote-ebpf-history-rejected.jsonl"));
    assert!(remote_host.contains("remote-ebpf-latest.json"));
    assert!(remote_host.contains("remote-ebpf-recent.txt"));
    assert!(remote_host.contains("remote-ebpf-status-summary.json"));
    assert!(remote_host.contains("successful_kernel_counts"));
    assert!(remote_host.contains("MINIMUM_MATRIX_HOSTS"));
    assert!(remote_host.contains("MINIMUM_MATRIX_KERNELS"));
    assert!(remote_host.contains("HISTORY_RETENTION: usize = 32"));
    assert!(remote_host.contains("render_remote_ebpf_recent"));
    assert!(remote_host.contains("summarize_remote_ebpf_history"));
    assert!(remote_host.contains("atomic_write_evidence"));
    assert!(remote_host.contains("valid_remote_ebpf_history_entry"));
    assert!(remote_host.contains("acquire_remote_ebpf_history_lock"));
    assert!(remote_host.contains("acquire_remote_validation_run_lock"));
    assert!(remote_host.contains("remove_stale_remote_evidence_lock"));
    assert!(remote_host.contains("REMOTE_RUN_SEQUENCE"));
    assert!(remote_host.contains("total={:.3}"));
    assert!(remote_host.contains("requested remote workspace"));
    assert!(remote_host.contains("resolved remote workspace"));
    assert!(remote_host.contains("remote source cache"));
    assert!(remote_host.contains("remote cargo target cache"));
    assert!(entrypoints.contains("remote-phase-timings.txt"));
    assert!(entrypoints.contains("workspace sync cache"));
}

#[test]
fn field_smoke_validation_has_native_assertions_and_legacy_wrapper() {
    let field_smoke = read_repo_file("src/validation_harness/field_smoke.rs");
    let script = read_repo_file("scripts/validation/field_validation_smoke.sh");

    assert!(field_smoke.contains("--demo"));
    assert!(field_smoke.contains("http_request_path.gewy"));
    assert!(field_smoke.contains("explain"));
    assert!(field_smoke.contains("gewyvern-field-validation-{}.sock"));
    assert!(field_smoke.contains("--scan-all"));
    assert!(field_smoke.contains("VALIDATION_HELPER_TIMEOUT"));
    assert!(field_smoke.contains("run_command_output_with_timeout"));
    assert!(field_smoke.contains("bounded_socket_sender_subprocess"));
    assert!(!field_smoke.contains(".output()"));
    assert!(script.contains("gewyvern_validate"));
    assert!(script.contains("field-smoke"));
}

#[test]
fn demo_roundtrips_are_native_with_legacy_wrappers() {
    let demo = read_repo_file("src/validation_harness/demo_roundtrip.rs");
    let socket_script = read_repo_file("scripts/demos/socket_roundtrip_demo.sh");
    let training_script = read_repo_file("scripts/demos/training_dataset_roundtrip_demo.sh");
    let external_script = read_repo_file("scripts/demos/external_engine_roundtrip_demo.sh");

    assert!(demo.contains("run_socket_roundtrip_demo"));
    assert!(demo.contains("run_training_dataset_roundtrip_demo"));
    assert!(demo.contains("run_external_engine_roundtrip_demo"));
    assert!(demo.contains("training-dataset.json"));
    assert!(demo.contains("analyze-url"));
    assert!(demo.contains("sample_ids_verified"));
    assert!(demo.contains("gewyvern_socket_send"));
    assert!(demo.contains("PROOF_FIXTURE_TIMEOUT"));
    assert!(demo.contains("VALIDATION_HELPER_TIMEOUT"));
    assert!(demo.contains("run_command_output_with_timeout"));
    assert!(demo.contains("bounded_external_engine_subprocess"));
    assert!(!demo.contains(".output()"));
    assert!(socket_script.contains("socket-roundtrip"));
    assert!(training_script.contains("training-roundtrip"));
    assert!(external_script.contains("external-engine-roundtrip"));
    assert!(!training_script.contains("python3"));
    assert!(!training_script.contains("curl"));
    assert!(!external_script.contains("curl"));
}

#[test]
fn registry_validation_has_native_assertions_and_legacy_wrapper() {
    let registry = read_repo_file("src/validation_harness/registry.rs");
    let script = read_repo_file("scripts/validation/registry_validation.sh");

    assert!(registry.contains("protocols"));
    assert!(registry.contains("gewy.pkg"));
    assert!(registry.contains("main.gewy"));
    assert!(registry.contains("parse_ok"));
    assert!(registry.contains("validation_ok"));
    assert!(registry.contains("diagnostics_ok"));
    assert!(registry.contains("GEWY_REGISTRY_LIMIT"));
    assert!(script.contains("gewyvern_validate"));
    assert!(script.contains("registry"));
}

#[test]
fn high_frequency_validation_has_native_assertions_and_legacy_wrapper() {
    let high_frequency = read_repo_file("src/validation_harness/high_frequency.rs");
    let script = read_repo_file("scripts/validation/high_frequency_validation.sh");

    assert!(high_frequency.contains("http_request_path.gewy"));
    assert!(high_frequency.contains("tls_client_path.gewy"));
    assert!(high_frequency.contains("ssh_session_path.gewy"));
    assert!(high_frequency.contains("socks5_auth_path.gewy"));
    assert!(high_frequency.contains("postgres"));
    assert!(high_frequency.contains("primary_module_kind"));
    assert!(high_frequency.contains("operator_guidance_action"));
    assert!(high_frequency.contains("mixed_dns_tls_http_profile"));
    assert!(script.contains("gewyvern_validate"));
    assert!(script.contains("high-frequency"));
}

#[test]
fn runtime_lifecycle_validation_manages_processes_natively() {
    let lifecycle = read_repo_file("src/validation_harness/runtime_lifecycle.rs");
    let script = read_repo_file("scripts/validation/runtime_lifecycle_validation.sh");

    assert!(lifecycle.contains("start_gewyvern"));
    assert!(lifecycle.contains("wait_for_http_body"));
    assert!(lifecycle.contains("send_invalid_session"));
    assert!(lifecycle.contains("expect_http_unreachable"));
    assert!(lifecycle.contains("expect_socket_send_fails"));
    assert!(lifecycle.contains("run_socket_send_output"));
    assert!(lifecycle.contains("VALIDATION_HELPER_TIMEOUT"));
    assert!(lifecycle.contains("run_command_output_with_timeout"));
    assert!(lifecycle.contains("shutdown_rejection_requires_real_sender_exit"));
    assert!(!lifecycle.contains(".output()"));
    assert!(lifecycle.contains("socket_service_recovered"));
    assert!(script.contains("gewyvern_validate"));
    assert!(script.contains("runtime-lifecycle"));
}

#[test]
fn runtime_operator_validation_moves_live_operator_checks_into_rust() {
    let operator = read_repo_file("src/validation_harness/runtime_operator.rs");
    let script = read_repo_file("scripts/validation/runtime_operator_validation.sh");

    assert!(operator.contains("validate_tcp_operator_path"));
    assert!(operator.contains("validate_udp_operator_path"));
    assert!(operator.contains("training_dataset_sample_ids_roundtrip"));
    assert!(operator.contains("/v1/latest/training-dataset.json"));
    assert!(operator.contains("send_invalid_session"));
    assert!(operator.contains("requires_operator_confirmation"));
    assert!(operator.contains("VALIDATION_HELPER_TIMEOUT"));
    assert!(operator.contains("run_command_output_with_timeout"));
    assert!(operator.contains("bounded_socket_sender_subprocess"));
    assert!(!operator.contains(".output()"));
    assert!(script.contains("gewyvern_validate"));
    assert!(script.contains("runtime-operator"));
    assert!(!script.contains("curl -fsS"));
    assert!(!script.contains("python3"));
}

#[test]
fn three_module_stack_smoke_uses_native_stack_probe_for_json_readiness() {
    let stack_probe = read_repo_file("src/validation_harness/stack_probe.rs");
    let stack_cli = read_repo_file("src/validation_harness_cli_stack.rs");
    let suites = read_repo_file("src/validation_harness/stack_suites.rs");
    let script = read_repo_file("scripts/validation/three_module_stack_smoke.sh");
    let release_gate = read_repo_file("src/validation_harness/release_gate.rs");
    let malformed_injector = suites
        .split_once("fn inject_socket_bad_json")
        .expect("malformed socket injector")
        .1
        .split_once("fn ensure_docker_network")
        .expect("malformed socket injector boundary")
        .0;

    assert!(stack_probe.contains("resilience-healthy"));
    assert!(stack_probe.contains("leserpent-runtime-detail"));
    assert!(stack_cli.contains("stack-check-json"));
    assert!(stack_cli.contains("stack-register-runtime-json"));
    assert!(suites.contains("run_three_module_stack_smoke"));
    assert!(suites.contains("run_stack_probe_validation"));
    assert!(suites.contains("run_stack_probe_validation_with_gewyvern_token"));
    assert!(suites.contains("write_stack_resilience_summary"));
    assert!(suites.contains("GW_API_ADMIN_TOKEN"));
    assert!(suites.contains("PATHO_API_ADMIN_TOKEN"));
    assert!(suites.contains("ETRAGON_SOURCE_ADMIN_TOKEN"));
    assert!(malformed_injector.contains(".arg(\"--env\")"));
    assert!(malformed_injector.contains(".arg(\"GEWY_MALFORMED_SOCKET_COUNT\")"));
    assert!(malformed_injector.contains("test \"$sent\" -eq \"$GEWY_MALFORMED_SOCKET_COUNT\""));
    assert!(suites.contains("stack-smoke-admin-token-0123456789"));
    assert!(suites.contains("pathology-smoke-admin-token-0123456789"));
    assert!(suites.contains("validate_admin_token"));
    assert!(suites.contains(".arg(\"GEWY_API_ADMIN_TOKEN\")"));
    assert!(!suites.contains("format!(\"GEWY_API_ADMIN_TOKEN={}"));
    assert!(!suites.contains("format!(\"ETRAGON_ADMIN_TOKEN={}"));
    assert!(stack_probe.contains("X-Gewyvern-Admin-Token"));
    assert!(stack_cli.contains("--pairing-token"));
    assert!(suites.contains("127.0.0.1:{socket_port}:9000"));
    assert!(suites.contains("127.0.0.1:{api_port}:9100"));
    assert!(suites.contains("127.0.0.1:{}:4321"));
    assert!(suites.contains("docker_host_user_spec"));
    assert!(suites.contains("fn quiet_command_status("));
    assert!(suites.contains(".stdout(Stdio::null())"));
    assert!(suites.matches("quiet_command_status(").count() >= 7);
    assert!(suites.contains(".arg(\"--user\")"));
    assert!(suites.contains("{}:/workspace/dev/gewyvern:ro"));
    assert!(suites.contains("{}:/stack-target:ro"));
    assert!(suites.contains("cargo build --quiet --locked"));
    assert!(suites.contains("cfg.repo_root.join(\"docker/linux-dev\")"));
    assert!(suites.contains("repo.join(\"target/validation/resilience-summary.txt\")"));
    assert!(!suites.contains(".arg(&cfg.repo_root),"));
    assert!(script.contains("container_execution.sh"));
    assert!(script.contains("gewy_container_maybe_run_remote"));
    assert!(script.contains("gewyvern_validate"));
    assert!(script.contains("three-module-stack-smoke"));
    assert!(release_gate.contains("scripts/validation/three_module_stack_smoke.sh"));
    assert!(release_gate.contains("scripts/validation/pathological_container_validation.sh"));
    assert!(!release_gate.contains("run_three_module_stack_smoke()?"));
    assert!(!release_gate.contains("run_pathological_container_validation(None)?"));
    assert!(!script.contains("wait_for_json_python"));
    assert!(!script.contains("assert_json_python"));
    assert!(!script.contains("python3 -c"));
}

#[test]
fn external_engine_roundtrip_rejects_shell_command_bridge() {
    let harness = read_repo_file("src/validation_harness/demo_roundtrip.rs");
    let docs = read_repo_file("docs/book/how-to-wire-etragon-sidecar.md");

    assert!(harness.contains("validate_external_engine_command"));
    assert!(harness.contains("remove_stale_unix_socket"));
    assert!(harness.contains("symlink_metadata"));
    assert!(harness.contains("is_socket"));
    assert!(!harness.contains("Command::new(\"sh\")"));
    assert!(!harness.contains("arg(\"-c\")"));
    assert!(docs.contains("single executable path"));
}

#[test]
fn control_plane_security_limits_all_api_bodies_and_large_persistence_imports() {
    let security =
        read_repo_file("apps/leserpent/src/Leserpent/ControlPlane/ControlPlaneSecurityPolicy.cs");

    assert!(security.contains("ControlPlaneRequestBodyLimitBytes"));
    assert!(security.contains("PersistenceImportBodyLimitBytes"));
    assert!(security.contains("IHttpMaxRequestBodySizeFeature"));
    assert!(security.contains("ApplyRequestBodyLimit"));
    assert!(security.contains("MaxRequestBodySize = maximumBytes"));
    assert!(security.contains("Status413PayloadTooLarge"));
    assert!(security.contains("persistence_import_too_large"));
    assert!(security.contains("control_plane_request_too_large"));
}

#[test]
fn leserpent_security_project_cannot_silently_skip_dotnet_tests() {
    let project = read_repo_file(
        "apps/leserpent/tests/Leserpent.SecurityTests/Leserpent.SecurityTests.csproj",
    );

    assert!(project.contains("<IsTestProject>true</IsTestProject>"));
}

#[test]
fn control_plane_state_defaults_avoid_source_tree_runtime_state() {
    let store =
        read_repo_file("apps/leserpent/src/Leserpent/ControlPlane/ControlPlaneStateStore.cs");
    let gitignore = read_repo_file(".gitignore");
    let sample =
        read_repo_file("apps/leserpent/src/Leserpent/data/control-plane-state.sample.json");

    assert!(store.contains("Environment.SpecialFolder.LocalApplicationData"));
    assert!(store.contains("LESERPENT_STATE_PATH"));
    assert!(!store.contains("ContentRootPath, \"data\", \"control-plane-state.json\""));
    assert!(gitignore.contains("apps/leserpent/src/Leserpent/data/control-plane-state.json"));
    assert!(sample.contains("\"runtimes\": []"));
    assert!(sample.contains("\"sessions\": []"));
}

#[test]
fn control_plane_environment_query_binding_is_explicit_for_runtime_filters() {
    let runtime_endpoints =
        read_repo_file("apps/leserpent/src/Leserpent/ProgramRuntimeEndpoints.cs");
    let fleet_endpoints = read_repo_file("apps/leserpent/src/Leserpent/ProgramFleetEndpoints.cs");

    assert!(runtime_endpoints.contains("using Microsoft.AspNetCore.Mvc;"));
    assert!(fleet_endpoints.contains("using Microsoft.AspNetCore.Mvc;"));
    assert!(runtime_endpoints.contains("[FromQuery(Name = \"environment\")]"));
    assert!(fleet_endpoints.contains("[FromQuery(Name = \"environment\")]"));
}

#[test]
fn resilience_validation_bundle_is_native_with_legacy_wrappers() {
    let resilience = read_repo_file("src/validation_harness/resilience.rs");
    let fault = read_repo_file("scripts/validation/runtime_resilience_fault_injection.sh");
    let evidence = read_repo_file("scripts/validation/runtime_resilience_log_evidence.sh");
    let roundtrip = read_repo_file("scripts/validation/runtime_resilience_roundtrip.sh");
    let bundle = read_repo_file("scripts/validation/runtime_resilience_validation.sh");

    assert!(resilience.contains("run_resilience_log_evidence_validation"));
    assert!(resilience.contains("write_roundtrip_artifacts"));
    assert!(resilience.contains("run_resilience_bundle_validation"));
    assert!(resilience.contains("run_resilience_emit_helper_validation"));
    assert!(resilience.contains("run_resilience_drive_bad_json_validation"));
    assert!(resilience.contains("bounded_tcp_connect"));
    assert!(resilience.contains("external_analysis_circuit_open"));
    assert!(resilience.contains("backoff_ms="));
    assert!(resilience.contains("resilience input must not be a symlink"));
    assert!(!resilience.contains("filter_map(Result::ok)"));
    assert!(fault.contains("resilience-emit-helper"));
    assert!(fault.contains("resilience-drive-bad-json"));
    assert!(evidence.contains("resilience-log-evidence"));
    assert!(roundtrip.contains("resilience-roundtrip"));
    assert!(bundle.contains("resilience-bundle"));
}

#[test]
fn packaging_container_validations_are_native_with_legacy_wrappers() {
    let packaging = read_repo_file("src/validation_harness/container_packaging.rs");
    let build_packages = read_repo_file("scripts/packaging/build_packages.sh");
    let native_runner = read_repo_file("scripts/run_native_validation_bin.sh");
    let release_gate = read_repo_file("src/validation_harness/release_gate.rs");
    let smoke = read_repo_file("scripts/packaging/package_install_smoke.sh");
    let protocol = read_repo_file("scripts/packaging/container_protocol_validation.sh");
    let operator = read_repo_file("scripts/packaging/container_operator_path_validation.sh");
    let runtime = read_repo_file("scripts/packaging/container_runtime_validation.sh");
    let summary = read_repo_file("scripts/packaging/container_validation_summary.sh");

    assert!(packaging.contains("run_container_protocol_validation"));
    assert!(packaging.contains("run_container_operator_path_validation"));
    assert!(packaging.contains("run_container_runtime_validation"));
    assert!(packaging.contains("/dev/tcp/${host}/${port}"));
    assert!(!packaging.contains("curl -fsS \"$url\""));
    assert!(packaging.contains("if ! dpkg -i"));
    assert!(packaging.contains("apt-get install -y \\\"${{GEWY_PACKAGE_FILE}}\\\""));
    assert!(!packaging.contains("install_curl"));
    assert!(packaging.contains("run_container_validation_summary"));
    assert!(packaging.contains("GEWY_DEB_PROTOCOL_IMAGE"));
    assert!(packaging.contains("GEWY_RPM_PROTOCOL_IMAGE"));
    assert!(packaging.contains("GEWY_DEB_OPERATOR_IMAGE"));
    assert!(packaging.contains("GEWY_RPM_OPERATOR_IMAGE"));
    assert!(packaging.contains("GEWY_DEB_RUNTIME_IMAGE"));
    assert!(packaging.contains("GEWY_RPM_RUNTIME_IMAGE"));
    assert!(packaging.contains("GEWY_DEB_SMOKE_IMAGE"));
    assert!(packaging.contains("GEWY_RPM_SMOKE_IMAGE"));
    assert!(packaging.contains("timeout_seconds"));
    assert!(packaging.contains("GEWY_CONTAINER_VALIDATION_TIMEOUT_SECONDS"));
    assert!(packaging.contains("validate_positive_u16_timeout(&timeout_seconds)?"));
    assert!(packaging.contains("status.code() == Some(124)"));
    assert!(packaging.contains("cleanup.remove()"));
    assert!(
        !Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("scripts/packaging/container_validation_common.sh")
            .exists(),
        "the unused shell implementation must not shadow the native Docker runner"
    );
    assert!(packaging.contains("docker"));
    assert!(packaging.contains("docker_create_package_container"));
    assert!(packaging.contains("docker_copy_package"));
    assert!(packaging.contains("DockerContainerCleanup"));
    assert!(packaging.contains("[\"start\", \"-a\", &container_name]"));
    assert!(packaging.contains("test -f \\\"${{GEWY_PACKAGE_FILE}}\\\""));
    assert!(packaging.contains("chmod a-w \\\"${{GEWY_PACKAGE_FILE}}\\\""));
    assert!(!packaging.contains(":/packages:ro"));
    assert!(packaging.contains("run_package_install_smoke"));
    assert!(packaging.contains("fn run_packaged_validation("));
    assert!(packaging.contains("prepare_container_evidence"));
    assert!(packaging.contains("write_package_stage_evidence"));
    assert!(packaging.contains("write_container_summary"));
    assert!(packaging.contains("artifact_sha256"));
    assert!(packaging.contains("evidence-index.json"));
    assert!(packaging.contains("dpkg-deb -c"));
    assert!(packaging.contains("rpm -qpl"));
    assert!(packaging.contains("wait_for_http_body"));
    assert!(packaging.contains("gewyvern_socket_send"));
    assert!(!build_packages.contains("--bin gewyvern_validate"));
    assert!(native_runner.contains("cargo build --quiet --bin \"${BIN_NAME}\""));
    assert!(native_runner.contains("[[ -z \"${GEWYVERN_NATIVE_BIN_DIR:-}\" ]]"));
    assert!(native_runner.contains("refresh the managed debug binary"));
    assert!(native_runner.contains("[[ \"${1:-}\" == \"--\" ]]"));
    assert!(native_runner.contains("shift"));
    assert!(build_packages.contains("-p gewyvern"));
    assert!(build_packages.contains("-p gewyc"));
    assert!(build_packages.contains("command -v ld.lld"));
    assert!(build_packages.contains("-C link-arg=-fuse-ld=lld"));
    assert!(build_packages.contains("build-manifest.txt"));
    assert!(build_packages.contains("record_manifest"));
    assert!(build_packages.contains("package_cache_artifact_valid"));
    assert!(build_packages.contains("count != 1"));
    assert!(build_packages.contains("realpath \"${OUT_DIR}\""));
    assert!(build_packages.contains("[[ -f \"${candidate}\" && ! -L \"${candidate}\" ]]"));
    assert!(packaging.contains("package_from_manifest"));
    assert!(packaging.contains("package build manifest contains duplicate"));
    assert!(!packaging.contains("find_latest_package"));
    assert!(packaging.contains("fn has_command(name: &str) -> bool"));
    assert!(packaging.contains("env::split_paths(&path)"));
    assert!(!packaging.contains(".arg(format!(\"command -v {name} >/dev/null 2>&1\"))"));
    assert!(packaging.contains("container-runtime-validation"));
    assert!(release_gate.contains("run_package_install_smoke(mode)?"));
    assert!(release_gate.contains("run_container_runtime_validation(mode)?"));
    assert!(release_gate.contains("run_container_validation_summary(mode)?"));
    assert!(release_gate.contains("write_release_container_evidence"));
    assert!(release_gate.contains("default_out_dir(\"release-container-check\")"));
    assert!(release_gate.contains("run_remote_linux_host_validation"));
    assert!(release_gate.contains("run_debugger_cross_validation(None)?"));
    assert!(release_gate.contains("run_leserpent_schema_freeze_validation(None)?"));
    assert!(release_gate.contains("checks.push(\"leserpent_schema_freeze\".to_string())"));
    assert!(release_gate.contains("&out_dir.join(\"leserpent-schema-freeze\")"));
    assert!(release_gate.contains("print_remote_release_gate_summary"));
    assert!(release_gate.contains("validate_leserpent_control_plane_aot_evidence"));
    assert!(release_gate.contains("control-plane NativeAOT evidence: validated"));
    assert!(release_gate.contains("remote_leserpent_control_plane_aot"));
    assert!(release_gate.contains("leserpent-control-plane-aot-linux-x64"));
    assert!(release_gate.contains("strictly revalidated Linux x64 NativeAOT control-plane"));
    assert!(release_gate.contains("read_bounded_unique_key_value_file"));
    assert!(release_gate.contains("read_bounded_phase_timings"));
    assert!(release_gate.contains("read_bounded_json_file"));
    assert!(release_gate.contains("read_bounded_nonempty_lines"));
    assert!(!release_gate.contains("fn parse_key_value_file"));
    assert!(!release_gate.contains("fn parse_json_file"));
    assert!(!release_gate.contains("fn read_trimmed_lines"));
    assert!(release_gate.contains("remote slowest phases"));
    assert!(release_gate.contains("remote eBPF summary"));
    assert!(release_gate.contains("validation-posture:"));
    assert!(release_gate.contains("release-gate-signal:"));
    assert!(release_gate.contains("remote Linux proof is partial"));
    assert!(release_gate.contains("remote budget warning:"));
    assert!(release_gate.contains("remote recent eBPF trend"));
    assert!(release_gate.contains("remote recent eBPF:"));
    assert!(release_gate.contains("remote history integrity:"));
    assert!(release_gate.contains("remote-ebpf-history-rejected.jsonl"));
    assert!(release_gate.contains("remote dir:"));
    assert!(release_gate.contains("covered packaged checks"));
    assert!(release_gate.contains("packaged release scope"));
    assert!(release_gate.contains("remote_linux_host_validation"));
    assert!(release_gate.contains("remote_ebpf_smoke"));
    assert!(release_gate.contains("remote_ebpf_smoke_skipped"));
    assert!(packaging.contains("package candidate is not a regular file"));
    assert!(!packaging.contains("filter_map(Result::ok)"));
    assert!(release_gate.contains("debugger_cross_validation"));
    assert!(smoke.contains("gewyvern_validate"));
    assert!(smoke.contains("package-install-smoke"));
    assert!(protocol.contains("gewyvern_validate"));
    assert!(protocol.contains("container-protocol-validation"));
    assert!(operator.contains("gewyvern_validate"));
    assert!(operator.contains("container-operator-path-validation"));
    assert!(runtime.contains("gewyvern_validate"));
    assert!(runtime.contains("container-runtime-validation"));
    assert!(summary.contains("gewyvern_validate"));
    assert!(summary.contains("container-validation-summary"));
    assert!(!summary.contains("run_mode_script"));
}

#[test]
fn remote_linux_host_validation_is_native_and_ssh_backed() {
    let remote = read_repo_file("src/validation_harness/remote_host.rs");
    let evidence_codec = read_repo_file("src/validation_harness/evidence_codec.rs");
    let binary = read_repo_file("src/bin/gewyvern_validate.rs");
    let docs = read_repo_file("docs/script-entrypoints.md");
    let release_gate = read_repo_file("src/validation_harness/release_gate.rs");
    let native_aot_restore = remote
        .split_once("dotnet restore apps/leserpent/src/Leserpent/Leserpent.csproj")
        .expect("remote NativeAOT restore command")
        .1
        .split_once("dotnet publish apps/leserpent/src/Leserpent/Leserpent.csproj")
        .expect("remote NativeAOT publish command")
        .0;
    let native_aot_publish = remote
        .split_once("dotnet publish apps/leserpent/src/Leserpent/Leserpent.csproj")
        .expect("remote NativeAOT publish command")
        .1
        .split_once("for required in Leserpent")
        .expect("remote NativeAOT artifact checks")
        .0;

    assert!(remote.contains("RemoteLinuxHostOptions"));
    assert!(remote.contains("RemoteLinuxTargetKind"));
    assert!(remote.contains("remote-linux-vm-validation"));
    assert!(remote.contains("validate_remote_target_kind"));
    assert!(remote.contains("systemd-detect-virt --vm"));
    assert!(remote.contains("systemd-detect-virt --container"));
    assert!(remote.contains("container-$CONTAINER_VIRTUALIZATION"));
    assert!(remote.contains("remote container targets are unsupported"));
    assert!(remote.contains("\"target_kind\": options.target_kind.as_str()"));
    assert!(remote.contains("\"release_eligible\": release_eligible"));
    assert!(remote.contains("release_eligible && breadth_ready"));
    assert!(remote.contains("let mut remote_workspace_touched = false"));
    assert!(remote.contains("if remote_workspace_touched"));
    assert!(
        remote.find("validate_remote_target_kind(options.target_kind, &preflight)")
            < remote.find("fs::write(out_dir.join(\"remote-preflight.txt\"), preflight.render())")
    );
    assert!(remote.contains("run_remote_linux_host_validation"));
    assert!(remote.contains("rsync"));
    assert!(remote.contains("ssh"));
    assert!(remote.contains("build_packages.sh --format all"));
    assert!(remote.contains("remote-preflight.txt"));
    assert!(remote.contains("remote-artifacts.txt"));
    assert!(remote.contains("remote-package-build-timings.txt"));
    assert!(remote.contains("remote-ebpf.txt"));
    assert!(remote.contains("build-manifest.txt"));
    assert!(remote.contains("collect_remote_preflight"));
    assert!(remote.contains("rustc_version"));
    assert!(remote.contains("cargo_version"));
    assert!(remote.contains("dpkg_deb_version"));
    assert!(remote.contains("rpmbuild_version"));
    assert!(remote.contains("parse_preflight_tool_version"));
    assert!(remote.contains("parse_bounded_unique_key_values"));
    assert!(evidence_codec.contains("contains duplicate key"));
    assert!(evidence_codec.contains("contains unexpected key"));
    assert!(evidence_codec.contains("read_bounded_unique_key_value_file"));
    assert!(evidence_codec.contains("read_bounded_phase_timings"));
    assert!(evidence_codec.contains("read_bounded_json_file"));
    assert!(evidence_codec.contains("read_bounded_nonempty_lines"));
    assert!(binary.contains("remote eBPF status summary"));
    assert!(binary.contains("remote eBPF recent evidence"));
    assert!(remote.contains("collect_remote_artifact_manifest"));
    assert!(remote.contains("collect_remote_package_build_timings"));
    assert!(remote.contains("parse_remote_phase_timings"));
    assert!(remote.contains("must be finite and between 0"));
    assert!(!remote.contains("if let Ok(timings) = collect_remote_package_build_timings"));
    assert!(remote.contains("collect_remote_ebpf_evidence"));
    assert!(remote.contains("sync_remote_ebpf_evidence"));
    assert!(remote.contains("sync_remote_validation_evidence"));
    assert!(remote.contains("validate_leserpent_control_plane_aot_evidence"));
    assert!(remote.contains("Leserpent control-plane NativeAOT evidence inventory"));
    assert!(remote.contains("require_exact_json_keys"));
    assert!(remote.contains("valid_lower_hex"));
    assert!(remote.contains("REMOTE_LESERPENT_CONTROL_PLANE_AOT_SCRIPT"));
    assert!(remote.contains("remote_leserpent_control_plane_aot"));
    assert!(remote.contains("leserpent-control-plane-aot-linux-x64"));
    assert!(remote.contains("target/packages/leserpent-control-plane-aot-linux-x64"));
    assert!(remote.contains("EVIDENCE=\"$(pwd)/target/packages/"));
    assert!(remote.contains("'\"outcome\":\"degraded\"'"));
    assert!(remote.contains("-p:PublishProfile=native-aot"));
    assert!(remote.contains("--locked-mode"));
    assert!(native_aot_restore.contains("-p:RuntimeIdentifier=linux-x64"));
    assert!(native_aot_restore.contains("-p:PublishAot=true"));
    assert!(!native_aot_restore.contains("-r linux-x64"));
    assert!(native_aot_publish.contains("-p:PublishAot=true"));
    assert!(native_aot_publish.contains("-p:RuntimeIdentifier=linux-x64"));
    assert!(native_aot_publish.contains("--no-restore"));
    assert!(!native_aot_publish.contains("-r linux-x64"));
    assert!(remote.contains("Leserpent leserpent-compat-bridge leserpentd libe_sqlite3.so"));
    assert!(remote.contains("/v1/runtimes/registration-plan"));
    assert!(remote.contains("registrationPlanToken"));
    assert!(remote.contains("/recovery"));
    assert!(remote.contains("LESERPENT_STATE_PATH"));
    assert!(remote.contains("LESERPENT_DATABASE_PATH"));
    assert!(remote.contains("native-aot-proof-secret"));
    assert!(remote.contains("grep -a -q"));
    assert!(remote.contains("runtime-state.json"));
    assert!(remote.contains("orchestra.db"));
    assert!(remote.contains("SQLite format 3\\0"));
    assert!(remote.contains("windows(PROOF_SECRET.len())"));
    assert!(remote.contains("release/gewyvern_validate"));
    assert!(remote.contains("cargo build --quiet --release --bin gewyvern_validate"));
    assert!(!remote.contains("if [ ! -x {validate_bin}"));
    assert!(!remote.contains("CALLER_UID=\"$(id -u)\""));
    assert!(!remote.contains("GEWY_EVIDENCE_UID=$CALLER_UID"));
    assert!(remote.contains("GEWY_EVIDENCE_UID=\"$(stat -c %u -- \"$GEWY_WORKSPACE\")\""));
    assert!(remote.contains("GEWY_EVIDENCE_GID=\"$(stat -c %g -- \"$GEWY_WORKSPACE\")\""));
    assert!(remote.contains("trap restore_evidence_owner EXIT"));
    assert!(remote.contains(
        "chown -R \"$GEWY_EVIDENCE_UID:$GEWY_EVIDENCE_GID\" \"$GEWY_WORKSPACE/target/validation/remote-ebpf\""
    ));
    assert!(remote.contains("command -v ld.lld"));
    assert!(remote.contains("-C link-arg=-fuse-ld=lld"));
    assert!(!remote.contains(".arg(\"/tests/\")"));
    assert!(!remote.contains(".arg(\"tests/\")"));
    assert!(remote.contains(".arg(\"--delete-excluded\")"));
    assert!(remote.contains(".arg(\"apps/**/obj/\")"));
    assert!(remote.contains(".arg(\"apps/**/bin/\")"));
    assert!(remote.contains(".arg(\"**/__pycache__/\")"));
    assert!(remote.contains(".arg(\".DS_Store\")"));
    assert!(remote.contains("remote_source_cache_dir"));
    assert!(remote.contains(".cache/gewyvern/remote-source"));
    assert!(remote.contains("let validation_workspace = remote_source_cache.clone();"));
    assert!(remote.contains("materialize_remote_workspace"));
    assert!(remote.contains("remote_workspace_materialize"));
    assert!(remote.contains("ln -sfn {remote_source_cache} {remote_path}"));
    assert!(remote.contains("remote_workspace_materialized"));
    assert!(remote.contains("GEWY_REMOTE_EBPF_ADMIN_USER"));
    assert!(remote.contains("GEWY_REMOTE_EBPF_ADMIN_PASSWORD"));
    assert!(remote.contains("sshpass"));
    assert!(remote.contains("ssh_auth_target(host, &auth.user)"));
    assert!(remote.contains("fn ssh_auth_target(host: &str, user: &str) -> String"));
    assert!(!remote.contains(".arg(format!(\"{}@{}\", auth.user, host))"));
    assert!(remote.contains("ensure_ssh_control_master(&options.host, None)"));
    assert!(!remote.contains("ensure_ssh_control_master(&options.host, admin_auth.as_ref())"));
    assert!(remote.contains("fn collect_remote_preflight(\n    host: &str,"));
    assert!(!remote.contains("fn collect_remote_preflight(\n    auth:"));
    assert!(remote.contains("fn build_remote_ebpf_validator(\n    host: &str,"));
    assert!(remote.contains("fn remove_remote_workspace(\n    host: &str,"));
    assert!(remote.contains("remote_admin_ebpf_script"));
    assert!(remote.contains("remote_workspace_ownership_script"));
    assert!(remote.contains("remote_workspace_ownership_preflight"));
    assert!(remote.contains("remote_workspace_ownership_postflight"));
    assert!(remote.contains("remote_cargo_target_dir"));
    assert!(remote.contains(".cache/gewyvern/remote-target"));
    assert!(remote.contains(
        "CARGO_TARGET_DIR={target_dir} ./scripts/packaging/build_packages.sh --format all"
    ));
    assert!(remote.contains(
        "CARGO_TARGET_DIR={target_dir} cargo clippy --locked --quiet --workspace --all-targets -- -D warnings"
    ));
    assert!(remote.contains("required.extend([\"cargo\", \"cargo-clippy\""));
    assert!(
        remote.contains(
            "CARGO_TARGET_DIR={target_dir} cargo check --quiet --workspace --all-targets"
        )
    );
    assert!(remote.contains("remote_linux_target_check"));
    assert!(remote.contains(
        "CARGO_TARGET_DIR={target_dir} cargo build --quiet --release --bin gewyvern_validate"
    ));
    assert!(remote.contains("remote_preflight"));
    assert!(remote.contains("remote_artifacts_present"));
    assert!(remote.contains("remote_ebpf_smoke"));
    assert!(remote.contains("remote_ebpf_validator_build"));
    assert!(remote.contains("remote_ebpf_attach"));
    assert!(remote.contains(
        "linux-attach-smoke --out-dir target/validation/remote-ebpf/linux-attach-smoke >&2"
    ));
    assert!(remote.contains(
        "linux-kprobe-smoke --out-dir target/validation/remote-ebpf/linux-kprobe-smoke >&2"
    ));
    assert!(remote.contains("remote_ebpf_evidence_synced"));
    assert!(remote.contains("remote_ebpf_smoke_skipped"));
    assert!(remote.contains("uname -s"));
    assert!(remote.contains("uname -m"));
    assert!(remote.contains("\"realpath\""));
    assert!(remote.contains("\"sha256sum\""));
    assert!(remote.contains("\"awk\""));
    assert!(remote.contains("\"ip\""));
    assert!(remote.contains("\"sudo\""));
    assert!(remote.contains("sudo_available"));
    assert!(remote.contains("ebpf_helper_available"));
    assert!(remote.contains("default_route_device"));
    assert!(remote.contains("privileged_helper_{}"));
    assert!(remote.contains("all_smokes_passed_admin_ssh"));
    assert!(remote.contains("remote package smoke: ok"));
    assert!(remote.contains("remote_package_smoke_timings"));
    assert!(remote.contains("collect_remote_package_smoke_timings"));
    assert!(remote.contains("target/packages/package-smoke-timings.txt"));
    assert!(remote.contains("target/packages/.package-smoke/deb/$(basename \"$DEB\" .deb)"));
    assert!(remote.contains("target/packages/.package-smoke/rpm/$(basename \"$RPM\" .rpm)"));
    assert!(remote.contains("DEB_STAMP=\"$DEB_ROOT/.deb-sha256\""));
    assert!(remote.contains("RPM_STAMP=\"$RPM_ROOT/.rpm-sha256\""));
    assert!(remote.contains("record_timing deb_unpack_cache_refresh"));
    assert!(remote.contains("record_timing deb_verify"));
    assert!(remote.contains("record_timing rpm_unpack_cache_refresh"));
    assert!(remote.contains("record_timing rpm_verify"));
    assert!(remote.contains("remote runtime smoke: ok"));
    assert!(remote.contains("remote_runtime_smoke_timings"));
    assert!(remote.contains("collect_remote_runtime_smoke_timings"));
    assert!(remote.contains("target/packages/runtime-smoke-timings.txt"));
    assert!(remote.contains("record_timing tcp_boot_health"));
    assert!(remote.contains("record_timing tcp_summary"));
    assert!(remote.contains("record_timing tcp_health_after_bad"));
    assert!(remote.contains("record_timing tcp_analysis"));
    assert!(remote.contains("record_timing udp_boot_health"));
    assert!(remote.contains("record_timing udp_summary"));
    assert!(remote.contains("record_timing udp_analysis"));
    assert!(remote.contains("record_timing total"));
    assert!(remote.contains("package_from_manifest()"));
    assert!(remote.contains("must contain exactly one $key entry"));
    assert!(remote.contains("escapes package root"));
    assert!(remote.contains("regular non-symlink file"));
    assert!(remote.contains("DEB=$(package_from_manifest deb deb)"));
    assert!(remote.contains("RPM=$(package_from_manifest rpm rpm)"));
    assert!(!remote.contains("/^deb=/{{print $2; exit}}"));
    assert!(!remote.contains("/^rpm=/{{print $2; exit}}"));
    assert!(remote.contains("target/packages/.runtime-smoke/$(basename \"$DEB\" .deb)"));
    assert!(remote.contains("RUNTIME_STAMP=\"$RUNTIME_ROOT/.deb-sha256\""));
    assert!(remote.contains("EXPECTED_DEB_SHA=$(sha256sum \"$DEB\" | awk '{print $1}')"));
    assert!(remote.contains("[ \"$CURRENT_DEB_SHA\" != \"$EXPECTED_DEB_SHA\" ]"));
    assert!(remote.contains("rpm2cpio"));
    assert!(remote.contains("x86_64/amd64"));
    assert!(remote.contains("gewyvern-lab"));
    assert!(remote.contains(".gewyvern-remote-runs"));
    assert!(!remote.contains("kyuubiki"));
    assert!(binary.contains("remote-linux-host-validation"));
    assert!(binary.contains("validate_leserpent_control_plane_aot_evidence"));
    assert!(binary.contains("leserpent_control_plane_aot_evidence_validated"));
    assert!(binary.contains("--keep-remote-dir"));
    assert!(binary.contains("--skip-build"));
    assert!(binary.contains("--target-kind"));
    assert!(binary.contains("remote_target_kind_mismatch"));
    assert!(binary.contains("remote_virtualization_unknown"));
    assert!(binary.contains("remote_container_unsupported"));
    assert!(binary.contains("compatibility_only"));
    assert!(release_gate.contains("target_kind: RemoteLinuxTargetKind::Physical"));
    assert!(binary.contains("Collect remote Linux/x86_64 preflight evidence"));
    assert!(binary.contains("print_remote_linux_host_validation_summary"));
    assert!(binary.contains("slowest-phases:"));
    assert!(binary.contains("REMOTE_LESERPENT_CONTROL_PLANE_AOT_BUDGET_SECONDS"));
    assert!(binary.contains("parse_evidence_key_value_file"));
    assert!(binary.contains("read_bounded_unique_key_value_file"));
    assert!(evidence_codec.contains("must be a regular non-symlink file"));
    assert!(binary.contains("parse_required_bool"));
    assert!(binary.contains("source-cache:"));
    assert!(binary.contains("target-cache:"));
    assert!(binary.contains("remote-ebpf:"));
    assert!(binary.contains("print_release_container_check_summary"));
    assert!(binary.contains("release-mode:"));
    assert!(binary.contains("covered-checks:"));
    assert!(binary.contains("print_failure_guidance"));
    assert!(binary.contains("classify_failure"));
    assert!(binary.contains("enum FailureClass"));
    assert!(binary.contains("failure-class:"));
    assert!(binary.contains("failure-code:"));
    assert!(binary.contains("docker_unreachable"));
    assert!(binary.contains("remote_workspace_retained"));
    assert!(binary.contains("remote_host_not_linux"));
    assert!(binary.contains("remote_host_wrong_arch"));
    assert!(binary.contains("remote_admin_credentials_incomplete"));
    assert!(binary.contains("linux_ebpf_privilege_required"));
    assert!(binary.contains("host_permission_denied"));
    assert!(binary.contains("is_linux_ebpf_privilege_failure"));
    assert!(binary.contains("is_host_permission_failure"));
    assert!(binary.contains("missing_sshpass"));
    assert!(binary.contains("missing_system_command"));
    assert!(binary.contains("missing_package_artifact"));
    assert!(binary.contains("validation_timeout"));
    assert!(binary.contains("invalid_cli_input"));
    assert!(binary.contains("GlobalCliOptions"));
    assert!(binary.contains("parse_global_cli_options"));
    assert!(binary.contains("print_failure_guidance_json"));
    assert!(binary.contains("\"failure_class\""));
    assert!(binary.contains("\"failure_code\""));
    assert!(binary.contains("\"next_steps\""));
    assert!(binary.contains("\"timing_watch\""));
    assert!(binary.contains("docker daemon is not reachable"));
    assert!(binary.contains("remote workspace retained at "));
    assert!(binary.contains("Operation not permitted"));
    assert!(binary.contains("next-step:"));
    assert!(docs.contains("remote-linux-host-validation"));
    assert!(docs.contains("--target-kind vm --host gewyvern-jammy"));
    assert!(docs.contains("target/validation/remote-linux-vm-validation"));
    assert!(docs.contains("release_eligible=false"));
    assert!(docs.contains("remote-preflight.txt"));
    assert!(docs.contains("remote-artifacts.txt"));
    assert!(docs.contains("remote-ebpf.txt"));
    assert!(docs.contains("target/validation/remote-linux-host-validation/remote-ebpf"));
    assert!(docs.contains("publishes the Leserpent control-plane"));
    assert!(docs.contains("NativeAOT bundle"));
    assert!(docs.contains("strictly revalidates the synchronized evidence"));
    assert!(docs.contains(
        "target/validation/remote-linux-host-validation/leserpent-control-plane-aot-linux-x64"
    ));
    assert!(docs.contains("remote source cache"));
    assert!(docs.contains("repoints its requested remote"));
    assert!(docs.contains("slowest observed phases"));
}

#[test]
fn practical_container_labs_require_tc_target_before_starting_docker() {
    let stack = read_repo_file("src/validation_harness/stack_suites.rs");
    for name in [
        "run_juice_shop_container_validation",
        "run_ftp_denied_container_validation",
        "run_ldap_bind_denied_container_validation",
    ] {
        let function = stack
            .split_once(&format!("pub fn {name}("))
            .unwrap()
            .1
            .split("\npub fn ")
            .next()
            .unwrap();
        let target = function.find("container_tc_device_from_env()?").unwrap();
        let docker = function.find("ensure_docker_reachable()?").unwrap();
        assert!(
            target < docker,
            "{name} must reject missing targets before Docker effects"
        );
        assert!(function.contains("run_linux_tc_smoke(&netdev,"));
        assert!(function.contains("tc_device={}"));
    }
    assert!(!stack.contains("detect_default_route_device"));
    assert!(
        read_repo_file("scripts/remote/run_on_linux_host.sh").contains("GEWY_CONTAINER_TC_DEVICE")
    );
    assert!(read_repo_file("docs/remote-docker.md").contains("GEWY_CONTAINER_TC_DEVICE"));
}

#[test]
fn ftp_denied_container_validation_is_native_and_linux_only() {
    let stack = read_repo_file("src/validation_harness/stack_suites.rs");
    let binary = read_repo_file("src/bin/gewyvern_validate.rs");

    assert!(stack.contains("run_ftp_denied_container_validation"));
    assert!(stack.contains("ftp-denied container validation requires a Linux host"));
    assert!(stack.contains("fauria/vsftpd:latest"));
    assert!(stack.contains("wait_for_ftp_banner"));
    assert!(stack.contains("curl_capture_ftp_denied_exchange"));
    assert!(stack.contains("ftp-target-vsftpd.log"));
    assert!(stack.contains("530 Login incorrect."));
    assert!(stack.contains("Access denied: 530"));
    assert!(stack.contains("FAIL LOGIN"));
    assert!(stack.contains("PASV_ADDRESS=127.0.0.1"));
    assert!(stack.contains("linux-attach-smoke"));
    assert!(stack.contains("linux-kprobe-smoke"));
    assert!(stack.contains("linux-tc-smoke"));
    assert!(binary.contains("ftp-denied-container-validation"));
    assert!(binary.contains("print_ftp_denied_container_validation_help"));
    assert!(binary.contains("Usage: gewyvern_validate ftp-denied-container-validation"));
}

#[test]
fn ldap_bind_denied_container_validation_is_native_and_linux_only() {
    let stack = read_repo_file("src/validation_harness/stack_suites.rs");
    let binary = read_repo_file("src/bin/gewyvern_validate.rs");

    assert!(stack.contains("run_ldap_bind_denied_container_validation"));
    assert!(stack.contains("ldap-bind-denied container validation requires a Linux host"));
    assert!(stack.contains("osixia/openldap:1.5.0"));
    assert!(stack.contains("wait_for_ldap_bind_ready"));
    assert!(stack.contains("ldap_capture_bind_denied_exchange"));
    assert!(stack.contains("Invalid credentials (49)"));
    assert!(stack.contains("err=49"));
    assert!(stack.contains("BIND dn="));
    assert!(stack.contains("linux-attach-smoke"));
    assert!(stack.contains("linux-kprobe-smoke"));
    assert!(stack.contains("linux-tc-smoke"));
    assert!(binary.contains("ldap-bind-denied-container-validation"));
    assert!(binary.contains("print_ldap_bind_denied_container_validation_help"));
    assert!(binary.contains("Usage: gewyvern_validate ldap-bind-denied-container-validation"));
}

#[test]
fn stack_command_probes_avoid_shell_wrappers() {
    let stack = read_repo_file("src/validation_harness/stack_suites.rs");

    assert!(stack.contains("fn has_command(name: &str) -> bool"));
    assert!(stack.contains("env::split_paths(&path)"));
    assert!(!stack.contains(".arg(format!(\"command -v {name} >/dev/null 2>&1\"))"));
}

#[test]
fn docs_prefer_native_validation_entrypoints() {
    let entrypoints = read_repo_file("docs/script-entrypoints.md");
    let cli_recipes = read_repo_file("docs/cli-recipes.md");
    let release_checklist = read_repo_file("docs/release-checklist.md");
    let runtime_surface = read_repo_file("docs/book/how-to-validate-runtime-surface.md");

    for doc in [&entrypoints, &runtime_surface] {
        assert!(doc.contains("cargo run --quiet --bin gewyvern_validate -- registry"));
        assert!(doc.contains("cargo run --quiet --bin gewyvern_validate -- field-smoke"));
        assert!(doc.contains("cargo run --quiet --bin gewyvern_validate -- high-frequency"));
        assert!(doc.contains("cargo run --quiet --bin gewyvern_validate -- debugger-cross"));
        assert!(doc.contains("cargo run --quiet --bin gewyvern_validate -- runtime-lifecycle"));
        assert!(doc.contains("cargo run --quiet --bin gewyvern_validate -- runtime-operator"));
        assert!(doc.contains("cargo run --quiet --bin gewyvern_validate -- socket-roundtrip"));
        assert!(doc.contains("cargo run --quiet --bin gewyvern_validate -- training-roundtrip"));
        assert!(
            doc.contains("cargo run --quiet --bin gewyvern_validate -- external-engine-roundtrip")
        );
        assert!(doc.contains("legacy"));
    }

    assert!(
        entrypoints.contains("cargo run --quiet --bin gewyvern_validate -- --json release-gate")
    );
    assert!(entrypoints.contains("--skip-debugger-cross"));
    assert!(entrypoints.contains(
        "cargo run --quiet --bin gewyvern_validate -- --json remote-linux-host-validation"
    ));
    assert!(entrypoints.contains("slowest_phase_entries"));
    assert!(entrypoints.contains("total_seconds"));
    assert!(entrypoints.contains("budget_warnings"));
    assert!(entrypoints.contains("ship_signal = \"timing_watch\""));
    assert!(entrypoints.contains("workspace_sync"));
    assert!(entrypoints.contains("remote-ebpf-history.jsonl"));
    assert!(entrypoints.contains("remote-ebpf-latest.json"));
    assert!(entrypoints.contains("remote-ebpf-recent.txt"));
    assert!(entrypoints.contains("remote-ebpf-status-summary.json"));
    assert!(entrypoints.contains("remote-ebpf-history-rejected.jsonl"));
    assert!(entrypoints.contains("remote_ebpf_history_integrity"));
    assert!(entrypoints.contains("remote-package-build-timings.txt"));
    assert!(entrypoints.contains("remote-package-smoke-timings.txt"));
    assert!(entrypoints.contains("remote-runtime-smoke-timings.txt"));
    assert!(entrypoints.contains("recent_ebpf_trend"));
    assert!(entrypoints.contains("remote_ebpf_matrix"));
    assert!(entrypoints.contains("coverage_incomplete"));
    assert!(entrypoints.contains("recent_ebpf_lines"));
    assert!(entrypoints.contains("package_smoke_timings"));
    assert!(entrypoints.contains("runtime_smoke_timings"));
    assert!(entrypoints.contains("extra.stages"));
    assert!(entrypoints.contains("stages.leserpent_schema_freeze"));
    assert!(entrypoints.contains("target/validation/release-gate-artifacts.json"));
    assert!(entrypoints.contains("target/validation/release-gate-artifacts.txt"));
    assert!(entrypoints.contains("--json-out <path>"));
    assert!(entrypoints.contains("Current JSON failure codes"));
    assert!(entrypoints.contains("remote_admin_credentials_incomplete"));
    assert!(entrypoints.contains("missing_package_artifact"));
    assert!(
        release_checklist
            .contains("cargo run --quiet --bin gewyvern_validate -- --json release-gate")
    );
    assert!(release_checklist.contains("--skip-debugger-cross"));
    assert!(release_checklist.contains("extra.remote.ebpf.status"));
    assert!(release_checklist.contains("extra.remote.total_seconds"));
    assert!(release_checklist.contains("extra.remote.budget_warnings"));
    assert!(release_checklist.contains("extra.ship_signal = \"timing_watch\""));
    assert!(release_checklist.contains("extra.remote.recent_ebpf_trend"));
    assert!(release_checklist.contains("target/validation/release-gate-artifacts.json"));
    assert!(release_checklist.contains("target/validation/release-gate-artifacts.txt"));
    assert!(release_checklist.contains("extra.stages.leserpent_schema_freeze = true"));
    assert!(cli_recipes.contains("## Validation JSON Recipes"));
    assert!(
        cli_recipes.contains("cargo run --quiet --bin gewyvern_validate -- --json release-gate")
    );
    assert!(cli_recipes.contains("--skip-debugger-cross"));
    assert!(cli_recipes.contains(
        "cargo run --quiet --bin gewyvern_validate -- --json remote-linux-host-validation"
    ));
    assert!(cli_recipes.contains("--json-out /tmp/gewyvern-release-gate.json"));
    assert!(cli_recipes.contains("jq '.extra.stages'"));
    assert!(cli_recipes.contains("jq '.extra.total_seconds'"));
    assert!(cli_recipes.contains("jq '.extra.package_build_timings'"));
    assert!(cli_recipes.contains("jq '.extra.package_smoke_timings'"));
    assert!(cli_recipes.contains("jq '.extra.runtime_smoke_timings'"));
    assert!(cli_recipes.contains("jq '.extra.ebpf.default_route_device'"));
    assert!(cli_recipes.contains("jq '.extra.budget_warnings // []'"));
    assert!(
        cli_recipes.contains("jq '.extra.recent_ebpf_trend, .extra.remote_ebpf_status_counts'")
    );
    assert!(cli_recipes.contains("remote-ebpf-history.jsonl"));
    assert!(cli_recipes.contains("remote-ebpf-latest.json"));
    assert!(cli_recipes.contains("remote-ebpf-recent.txt"));
    assert!(cli_recipes.contains("remote-ebpf-status-summary.json"));
    assert!(cli_recipes.contains("schema_version"));
    assert!(cli_recipes.contains("failure_code"));
    assert!(cli_recipes.contains("validation_timeout"));
    assert!(cli_recipes.contains("remote_host_wrong_arch"));
    assert!(entrypoints.contains("The evidence shelf now also writes `evidence-index.json`"));
    assert!(read_repo_file("docs/performance-baselines.md").contains("workspace_sync <= 8s"));
    assert!(
        read_repo_file("docs/fixtures/gewyvern_validate_list.json")
            .contains("\"schema_version\": 1")
    );
    assert!(
        read_repo_file("docs/fixtures/gewyvern_validate_release_gate_minimal.json")
            .contains("\"command\": \"release-gate\"")
    );
    assert!(
        read_repo_file("docs/fixtures/gewyvern_validate_invalid_cli_input.json")
            .contains("\"failure_code\": \"invalid_cli_input\"")
    );
}
