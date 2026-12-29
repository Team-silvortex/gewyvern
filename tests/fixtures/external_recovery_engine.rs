use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::time::Duration;

fn main() {
    // The capture harness clears the child's environment and gives each CLI a
    // private working directory. Only that harness uses the release barrier.
    let (root, mode) = if let Some(dir) = std::env::var_os("GEWY_RECOVERY_PROBE_ROOT") {
        let root = PathBuf::from(dir);
        let mode = fs::read_to_string(root.join("mode")).unwrap();
        (root, mode)
    } else {
        let state = PathBuf::from(std::env::var_os("GEWY_STATE_HOME").unwrap());
        let root = state.parent().unwrap().to_owned();
        assert_eq!(root, std::env::current_dir().unwrap());
        (root, "capture-gate".to_owned())
    };
    let command = std::env::args().nth(1).unwrap();
    writeln!(
        OpenOptions::new()
            .create(true)
            .append(true)
            .open(root.join("calls"))
            .unwrap(),
        "{command}"
    )
    .unwrap();
    if command == "protocol-capabilities" {
        if mode == "capability-failure" {
            std::process::exit(9);
        }
        println!(
            r#"{{"protocol_family":"etragon-resident-protocol","protocol_version":1,"merge_capabilities":{{"safe_automation_hints":["augmentations_and_guidance_context"],"operator_review_hints":[]}},"handoff_capabilities":{{"readiness_levels":["mergeable"]}},"context_capabilities":{{"published_contexts":["evidence_chain_enrichment"]}},"compatibility":{{"forward_compatibility_rules":[]}}}}"#
        );
        return;
    }
    assert_eq!(command, "analyze-json");
    let mut input = String::new();
    std::io::stdin().read_to_string(&mut input).unwrap();
    assert!(input.starts_with('{'));
    if mode == "capture-gate" && !root.join("resume").exists() {
        fs::write(root.join("blocked"), b"").unwrap();
        let start = std::time::Instant::now();
        while !root.join("resume").exists() {
            assert!(
                start.elapsed() < Duration::from_secs(4),
                "gate not released"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        fs::write(root.join("resumed"), b"").unwrap();
    }
    match mode.as_str() {
        "exit" => std::process::exit(9),
        "malformed" => println!("not-json"),
        "timeout" => std::thread::sleep(Duration::from_secs(60)),
        "overflow" => {
            let _ = std::io::stdout().write_all(&vec![b'x'; 2 * 1024 * 1024]);
        }
        "healthy" | "capability-failure" | "capture-gate" => println!(
            r#"{{"augmentations":[{{"kind":"probe","name":"recovery_probe","summary":"external engine recovered","confidence":"advisory"}}],"evidence_chain_enrichment":{{"summary":"recovery probe context","handoff_readiness":"mergeable","gewyvern_merge_hint":"augmentations_and_guidance_context"}}}}"#
        ),
        _ => panic!("unexpected probe mode"),
    }
}
