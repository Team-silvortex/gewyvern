//! Reuse only archived broker frames. Sockets and segment counts below
//! are synthetic; the archives are not original capture reports or traces.
use super::*;

const CLI: &str = include_str!("../../docs/fixtures/gewyvern_mqtt_cli_linux_x86_64_20261127.json");
const PERSIST: &str =
    include_str!("../../docs/fixtures/gewyvern_mqtt_persistence_linux_x86_64_20261127.json");
const CRASH: &str =
    include_str!("../../docs/fixtures/gewyvern_mqtt_sigkill_linux_x86_64_20261127.json");
const CUT: &str =
    include_str!("../../docs/fixtures/gewyvern_mqtt_checkpoint_cut_linux_x86_64_20261202.json");

fn project(sockets: &[Value]) -> Report {
    let mut v = fixture(BACKEND);
    v["connections"] = Value::Array(
        sockets
            .iter()
            .enumerate()
            .map(|(i, events)| {
                json!({
                    "local_port":44000+i,"socket_cookie":(1+i).to_string(),"outcome":"framed",
                    "server_payload_segments":events.as_array().unwrap().len(),"events":events
                })
            })
            .collect(),
    );
    let r = read(&v);
    assert_eq!(r.assessment, Assessment::Observed);
    assert!(r.exchange_summary.is_none());
    assert_eq!(r.connections, sockets.len());
    for (i, events) in sockets.iter().enumerate() {
        let actual = r.observations[i]
            .events
            .iter()
            .map(|e| {
                assert_eq!(e.transaction_index, None);
                json!(e.frame)
            })
            .collect::<Vec<_>>();
        assert_eq!(actual, *events.as_array().unwrap());
    }
    r
}

#[test]
fn client_verified_resume_events_do_not_invent_delivery_or_cross_socket_links() {
    let a = fixture(CLI);
    assert!(diagnose(CLI).is_err());
    let sockets = a["resume_events_by_client_role"]
        .as_object()
        .unwrap()
        .values()
        .cloned()
        .collect::<Vec<_>>();
    let r = project(&sockets);
    assert_eq!(
        (r.connections, r.totals.frames, r.totals.session_present),
        (5, 17, 2)
    );
    assert_eq!(r.totals.publishes_by_qos, [1, 1, 2]);
    assert_eq!(
        (
            r.totals.puback,
            r.totals.pubrec,
            r.totals.pubrel,
            r.totals.pubcomp
        ),
        (2, 1, 1, 1)
    );
    assert_eq!(r.totals.dup_publishes, 1);
    for case in a["scenarios"].as_object().unwrap().values() {
        if case["exit_code_checked_by_test"] != 3 {
            continue;
        }
        let mut doc = fixture(GAPS);
        doc["counters"]["unanchored_payload_packets"] = case["unanchored_payload_packets"].clone();
        doc["connections"] = Value::Array(
            case["connections"]
                .as_array()
                .unwrap()
                .iter()
                .map(|pair| {
                    assert_eq!(pair[1], 0);
                    json!({"local_port":44001,"socket_cookie":"1","outcome":pair[0],
                "server_payload_segments":1,"events":[]})
                })
                .collect(),
        );
        let report = read(&doc);
        assert_eq!(report.assessment, Assessment::Gaps);
        assert_eq!(report.totals.frames, 0);
    }
}

#[test]
fn clean_restart_crash_and_interrupted_checkpoint_phases_preserve_the_exact_frames() {
    let mut total = 0;
    for (data, key, n) in [
        (PERSIST, "ordered_client_events_by_phase", 6),
        (CRASH, "events_by_phase", 7),
        (CUT, "ordered_client_events_by_phase", 5),
    ] {
        assert!(diagnose(data).is_err());
        let archive = fixture(data);
        let phases = archive[key].as_object().unwrap();
        assert_eq!(phases.len(), n);
        for (name, sockets) in phases {
            let r = project(sockets.as_array().unwrap());
            let t = r.totals;
            total += t.frames;
            match name.as_str() {
                "persist-first" => {
                    assert_eq!((t.session_present, t.dup_publishes, t.pubrel), (1, 0, 0))
                }
                "persist-retry" => {
                    assert_eq!((t.session_present, t.dup_publishes, t.pubrel), (1, 1, 1))
                }
                "persist-release" | "persist-release-replay" => {
                    assert_eq!(t.publishes_by_qos, [0, 0, 0]);
                    assert_eq!((t.session_present, t.pubrel), (1, 1));
                }
                "persist-empty" => assert_eq!(t.session_present, 0),
                "cut-advance" => assert_eq!((t.dup_publishes, t.pubrel, t.pubcomp), (1, 1, 1)),
                _ => {}
            }
        }
    }
    assert_eq!(total, 72);
}
