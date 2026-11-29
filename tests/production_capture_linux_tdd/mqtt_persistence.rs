use super::*;
use crate::boundaries::hash;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt, chown};
#[path = "mqtt_crash.rs"]
mod crash;
#[path = "mqtt_checkpoint_cut.rs"]
mod cut;

pub(super) const PHASES: [&str; 6] = [
    "persist-seed",
    "persist-first",
    "persist-retry",
    "persist-release",
    "persist-drained",
    "persist-empty",
];
pub(super) fn is_phase(case: &str) -> bool {
    PHASES.contains(&case) || case == "persist-release-replay" || cut::PHASES.contains(&case)
}

#[test]
#[ignore = "internal coordinator in offline persistent broker netns"]
fn isolated() {
    let phase = std::env::var("GEWY_MQ_PHASE").unwrap();
    assert!(is_phase(&phase));
    run_cases(&[&phase]);
}

fn checkpoint(data: &Path) -> Option<Value> {
    let bytes = match fs::read(data.join("mosquitto.db")) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
        Err(e) => panic!("reading checkpoint: {e}"),
    };
    assert!(!bytes.is_empty());
    Some(json!({"bytes":bytes.len(),"sha256":hash(&bytes)}))
}

fn configure(dir: &Path) -> PathBuf {
    configure_with(dir, "")
}
fn configure_with(dir: &Path, extra: &str) -> PathBuf {
    assert!(dir.is_absolute());
    fs::create_dir(dir).unwrap();
    let dir = dir.canonicalize().unwrap();
    assert!(!dir.to_str().unwrap().contains(':'));
    let conf = dir.join("mosquitto.conf");
    fs::write(&conf, format!("listener 1883 127.0.0.1\nallow_anonymous true\npersistence true\npersistence_location /state/\nautosave_interval 0\n{extra}")).unwrap();
    fs::set_permissions(&conf, fs::Permissions::from_mode(0o444)).unwrap();
    dir
}
fn database(path: &Path) {
    fs::DirBuilder::new().mode(0o700).create(path).unwrap();
    chown(path, Some(1883), Some(1883)).unwrap();
}
fn broker(dir: &Path, data: &Path, phase: &str, stop: private_peer::Stop<'_>) -> i32 {
    let config_mount = format!("{}:/lab.conf:ro", dir.join("mosquitto.conf").display());
    let data_mount = format!("{}:/state:rw", data.display());
    let host = dir.join(format!("broker-{phase}"));
    fs::create_dir(&host).unwrap();
    private_peer::run_with_stop(
        &host,
        &[
            "--user=1883:1883",
            "--memory=64m",
            "--pids-limit=32",
            "--volume",
            &config_mount,
            "--volume",
            &data_mount,
            "--entrypoint",
            "/usr/sbin/mosquitto",
        ],
        &[IMAGE, "-c", "/lab.conf"],
        &[
            ("GEWY_MQ_PHASE", phase),
            ("GEWY_MQ_OUT", dir.to_str().unwrap()),
        ],
        "GEWY_MQ_NET",
        "mqtt::persistence::isolated",
        stop,
    )
}
#[test]
#[ignore = "Linux root/BPF, pinned Mosquitto, GEWY_MQ_OUT=fresh absolute directory"]
fn production_cli_mqtt_persistence() {
    let dir = configure(&out());
    let state = dir.join("database");
    let empty = dir.join("negative-control");
    for path in [&state, &empty] {
        database(path);
    }
    let mut previous = None;
    let mut evidence = vec![];
    for phase in PHASES {
        let data = if phase == "persist-empty" {
            &empty
        } else {
            &state
        };
        let before = checkpoint(data);
        if phase == "persist-empty" {
            assert!(before.is_none());
        } else {
            assert_eq!(before, previous);
        }
        let code = broker(&dir, data, phase, private_peer::Stop::Graceful);
        assert_eq!(code, 0, "{phase}: broker did not stop cleanly");
        let after = checkpoint(data).expect("clean shutdown did not save a checkpoint");
        evidence.push(json!({"phase":phase,"broker_exit":code,"before":before,"after":after}));
        previous = Some(after);
    }
    fs::write(
        dir.join("checkpoints.json"),
        serde_json::to_vec_pretty(&evidence).unwrap(),
    )
    .unwrap();
}
