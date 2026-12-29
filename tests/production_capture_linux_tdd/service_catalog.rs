//! Changing a private registry must not change the interpretation of a live run.
use super::*;

#[test]
#[ignore = "requires root, isolated Linux/cgroup v2 and GEWY_SERVICE_CATALOG_OUT=new-directory"]
fn continuous_cli_pins_catalog_until_restart() {
    assert_eq!(unsafe { libc::geteuid() }, 0);
    let out = PathBuf::from(std::env::var_os("GEWY_SERVICE_CATALOG_OUT").expect("new directory"));
    fs::create_dir(&out).unwrap();
    let path = Path::new("/sys/fs/cgroup").join(format!(
        "gewyvern-production-test-catalog-{}",
        std::process::id()
    ));
    fs::create_dir(&path).unwrap();
    let scope = Scope(path);
    let peers = peers();
    let mut product = CaptureProduct::workspace();
    let source = product.registry.join("dns/udp");
    product.registry = out.join("registry");
    let pkg = product.registry.join("dns/udp");
    fs::create_dir_all(&pkg).unwrap();
    fs::copy(source.join("main.gewy"), pkg.join("main.gewy")).unwrap();
    let manifest = fs::read_to_string(source.join("gewy.pkg")).unwrap();
    let revise = |alias: &str| {
        fs::write(
            pkg.join("new"),
            format!("{manifest}\nregister.aliases={alias}\n"),
        )
        .unwrap();
        fs::rename(pkg.join("new"), pkg.join("gewy.pkg")).unwrap();
    };
    revise("beforechange");
    let mut previous = None;
    for alias in ["beforechange", "afterchange"] {
        let dir = out.join(alias);
        let api = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap();
        let mut collector = product.start_entry(
            &scope,
            peers.port,
            &dir,
            "dns",
            "udp",
            &[
                "--serve",
                "--capture-window-ms",
                "200",
                "--api-socket",
                &api.to_string(),
            ],
        );
        ready(&mut collector, &dir);
        let initial = snapshot(&dir);
        assert_ne!(previous.as_ref(), Some(&initial.run_id));
        for round in 1..=2 {
            let mut traffic = worker(&scope, &peers, 16, 0, &dir);
            assert!(wait(&mut traffic, 10).success());
            let current = service_pressure::settled(&dir, round * 64);
            assert_eq!(current.run_id, initial.run_id);
            assert!(!current.incomplete);
            let family = loopback_api(api, "/v1/protocols/dns");
            let target = loopback_api(api, "/v1/latest/targets/scan:dns:udp/protocol-surface.json");
            assert_eq!(family["aliases"], json!([alias]));
            assert_eq!(target["protocol_aliases"], family["aliases"]);
            if round == 1 && previous.is_none() {
                revise("afterchange");
            }
        }
        let catalog = loopback_api(api, "/v1/protocols");
        assert_eq!(catalog["count"], 1);
        signal(&collector, libc::SIGTERM);
        assert!(wait(&mut collector, 15).success());
        let terminal = snapshot(&dir);
        assert_eq!(terminal.run_id, initial.run_id);
        assert_eq!(terminal.state, CaptureState::Stopped);
        assert!(terminal.final_accounted && terminal.reconciles() && !terminal.incomplete);
        assert_eq!(terminal.retained, 128);
        assert_eq!(export(&dir).capture.as_ref(), Some(&terminal));
        let latest = dir.join("state/latest/api/v1/latest/protocols.json");
        assert_eq!(
            serde_json::from_slice::<Value>(&fs::read(latest).unwrap()).unwrap(),
            catalog
        );
        detached(&scope);
        previous = Some(terminal.run_id);
    }
    fs::write(
        out.join("summary.json"),
        serde_json::to_vec(&json!({
            "mode":"capture-catalog-restart","same_registry":true,"changed_between_windows":true,
            "running_and_archive_agree":true,"new_run_id":true,"observations_per_run":128,
            "detached":true,"ok":true
        }))
        .unwrap(),
    )
    .unwrap();
}
