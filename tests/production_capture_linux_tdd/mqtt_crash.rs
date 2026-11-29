use super::*;
use std::os::unix::fs::MetadataExt;

fn identity(data: &Path) -> Option<(u64, u64)> {
    match fs::metadata(data.join("mosquitto.db")) {
        Ok(m) => Some((m.dev(), m.ino())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => panic!("stat checkpoint: {e}"),
    }
}

fn chain(root: &Path, phases: &[(&str, bool)]) {
    let dir = configure(root);
    let data = dir.join("database");
    database(&data);
    let mut previous = None;
    let mut records = vec![];
    for &(phase, save) in phases {
        let before = checkpoint(&data);
        assert_eq!(before, previous, "{phase}: wrong database on restart");
        let original = identity(&data);
        let mut at_kill = None;
        let mut inspect = || {
            if save {
                // A successful signal send is not a checkpoint. Wait for the published replacement.
                until(|| identity(&data).is_some_and(|id| Some(id) != original));
            } else {
                assert_eq!(
                    identity(&data),
                    original,
                    "{phase}: unexpected database replacement"
                );
            }
            at_kill = checkpoint(&data);
            if save {
                assert!(at_kill.is_some());
            } else {
                assert_eq!(at_kill, before);
            }
        };
        let stop = private_peer::Stop::Kill {
            prepare: None,
            send_usr1: save,
            before_kill: &mut inspect,
        };
        let code = broker(&dir, &data, phase, stop);
        assert_eq!(code, 137, "{phase}: not a SIGKILL exit");
        let after = checkpoint(&data);
        assert_eq!(after, at_kill, "{phase}: checkpoint changed across SIGKILL");
        records.push(json!({"phase":phase, "forced_save":save, "exit":code,
            "before":before, "at_kill":at_kill, "after":after}));
        previous = after;
    }
    fs::write(
        dir.join("crashes.json"),
        serde_json::to_vec_pretty(&records).unwrap(),
    )
    .unwrap();
}

#[test]
#[ignore = "Linux root/BPF, pinned Mosquitto, GEWY_MQ_OUT=fresh absolute directory"]
fn production_cli_mqtt_crash() {
    let root = out();
    assert!(root.is_absolute());
    fs::create_dir(&root).unwrap();
    chain(
        &root.join("checkpointed"),
        &[
            ("persist-seed", true),
            ("persist-first", true),
            ("persist-retry", true),
            // PUBCOMP and a ping barrier advanced the live broker, but not the database.
            ("persist-release", false),
            ("persist-release-replay", true),
            ("persist-drained", false),
        ],
    );
    // Identical acknowledged seed, but kill before even the first save.
    chain(
        &root.join("no-checkpoint"),
        &[("persist-seed", false), ("persist-empty", false)],
    );
}
