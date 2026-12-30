use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpListener};
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use leserpent_adapters::{EmptySecretStore, GewyvernTarget, GewyvernTargetCatalog};
use leserpent_domain::RuntimeId;
use leserpent_runtime::ControlRuntime;
use leserpentd::{CaptureAuthority, IpcServer, RemoteServer};
use rcgen::{CertifiedKey, generate_simple_self_signed};
use ring::digest::{SHA256, digest};
use serde_json::{Value, json};

pub const LEFT: &str = include_str!("../../../../docs/examples/dns-saved-a.json");
pub const RIGHT: &str = include_str!("../../../../docs/examples/dns-saved-b.json");
pub const IPC: &str = "test-issuer-ipc-000000000000000000000000";
pub const ADMIN: &str = "synthetic-target-only-3333333333333333333";
pub const TLS: &str = "test-issuer-tls-111111111111111111111111";

pub fn sha256(text: &str) -> String {
    digest(&SHA256, text.as_bytes())
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

struct Service {
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl Service {
    fn start(mut tick: impl FnMut() + Send + 'static) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        let worker = thread::spawn(move || {
            while !stopped.load(Ordering::Acquire) {
                tick();
                thread::sleep(Duration::from_millis(1));
            }
        });
        Self {
            stop,
            worker: Some(worker),
        }
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            let result = worker.join();
            if !thread::panicking() {
                result.unwrap();
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Case {
    Stable,
    ClockDelta(i64),
    Change,
    Restart,
    CounterDrift,
    Edited,
    Legacy,
    Denied,
    Large,
    Slow,
    Unresponsive,
}

pub struct Target {
    pub address: SocketAddr,
    count: Arc<AtomicUsize>,
    held: Arc<AtomicBool>,
    next_generation: Arc<Mutex<Option<String>>>,
    _service: Service,
}

impl Target {
    pub fn change_on_next_read(&self, generation: String) {
        let mut next = self.next_generation.lock().unwrap();
        assert!(next.replace(generation).is_none(), "change already armed");
    }

    pub fn release(&self) {
        self.held.store(false, Ordering::Release);
    }

    pub fn count(&self) -> usize {
        self.count.load(Ordering::SeqCst)
    }

    pub fn new(source: &str, case: Case) -> Self {
        Self::serve(source, case, false)
    }

    pub fn authenticated(source: &str, case: Case) -> Self {
        Self::serve(source, case, true)
    }

    fn serve(source: &str, case: Case, authenticated: bool) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        listener.set_nonblocking(true).unwrap();
        let mut document: Value = serde_json::from_str(source).unwrap();
        document["facts"][0]["private_value"] = json!("only-synthetic-target-may-see");
        if case == Case::Large {
            document["padding"] = json!("x".repeat(68 * 1024));
        }
        let mut export = serde_json::to_string(&document).unwrap();
        let hash = sha256(&export);
        if case == Case::Edited {
            export.push(' ');
        }
        let mut binding = json!({"schema_version":1, "generation":"a".repeat(32),
            "run_id": document["capture"]["run_id"], "export_sha256": hash});
        let next_generation = Arc::new(Mutex::new((case == Case::Change).then(|| "b".repeat(32))));
        let pending = next_generation.clone();
        let count = Arc::new(AtomicUsize::new(0));
        let calls = count.clone();
        let held = Arc::new(AtomicBool::new(matches!(
            case,
            Case::Slow | Case::Unresponsive
        )));
        let pause = held.clone();
        let service = Service::start(move || {
            let (mut socket, _) = match listener.accept() {
                Ok(socket) => socket,
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => return,
                Err(error) => panic!("{error}"),
            };
            socket.set_nonblocking(false).unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            let mut lines = BufReader::new(&socket).lines();
            let line = lines.next().unwrap().unwrap();
            let mut target_auth = false;
            for header in lines {
                let h = header.unwrap();
                if h.is_empty() {
                    break;
                }
                assert!(!h.contains("test-issuer-"));
                if let Some(credential) = h.strip_prefix("X-Gewyvern-Admin-Token: ") {
                    assert!(!target_auth && credential == ADMIN);
                    target_auth = true;
                }
            }
            assert_eq!(target_auth, authenticated);
            // Latch the outcome before count() can wake the disconnecting test.
            // A release after a timeout or peer exit must not revive this response.
            let silent = case == Case::Unresponsive && pause.load(Ordering::Acquire);
            let n = calls.fetch_add(1, Ordering::SeqCst);
            let deadline = std::time::Instant::now() + Duration::from_secs(4);
            while pause.load(Ordering::Acquire) && std::time::Instant::now() < deadline {
                thread::sleep(Duration::from_millis(5));
            }
            if silent {
                return;
            }
            if case == Case::Restart && n >= 3 {
                binding["run_id"] = json!("next-run");
                document["capture"]["run_id"] = json!("next-run");
            }
            if case == Case::CounterDrift && n >= 3 {
                document["capture"]["kernel"]["matched"] = json!("3");
                document["capture"]["received"] = json!("3");
                document["capture"]["retained"] = json!("3");
            }
            let body = match line.as_str() {
                "GET /v1/latest/export.json HTTP/1.1" => {
                    // Switch once between the two health/meta pairs, never on a poll.
                    if let Some(generation) = pending.lock().unwrap().take() {
                        binding["generation"] = Value::String(generation);
                    }
                    export.clone()
                }
                "GET /health HTTP/1.1" | "GET /v1/latest/meta HTTP/1.1" => {
                    let mut reply = json!({"kind":"single", "updated_unix_ms":1});
                    if case != Case::Legacy {
                        reply["capture_binding"] = binding.clone();
                    }
                    if line.contains("/health") {
                        reply["ok"] = json!(true);
                        reply["has_snapshot"] = json!(true);
                        reply["capture"] = document["capture"].clone();
                        if let Case::ClockDelta(delta) = case {
                            static ORIGIN: std::sync::OnceLock<std::time::Instant> =
                                std::sync::OnceLock::new();
                            let elapsed = ORIGIN.get_or_init(std::time::Instant::now).elapsed();
                            reply["capture_clock_ms"] =
                                json!(1797163300000i64 + delta + elapsed.as_millis() as i64);
                        }
                    } else {
                        reply["target_count"] = json!(1);
                        reply["has_export_json"] = json!(true);
                    }
                    reply.to_string()
                }
                _ => panic!("unexpected target request"),
            };
            let status = if case == Case::Denied {
                "403 Forbidden"
            } else {
                "200 OK"
            };
            write!(socket, "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
        });
        Self {
            address,
            count,
            held,
            next_generation,
            _service: service,
        }
    }
}

#[path = "../support/private_dir.rs"]
mod private_dir;
pub use private_dir::Temp;

impl Temp {
    pub fn empty() -> Self {
        Self::create(None)
    }
    pub fn new() -> Self {
        let dir = Self::create(Some("sock"));
        let path = &dir.0;
        let CertifiedKey { cert, signing_key } =
            generate_simple_self_signed(vec!["127.0.0.1".to_string()]).unwrap();
        fs::write(path.join("ca"), cert.pem()).unwrap();
        fs::write(path.join("key"), signing_key.serialize_pem()).unwrap();
        fs::set_permissions(path.join("key"), fs::Permissions::from_mode(0o600)).unwrap();
        dir
    }
}

pub struct Daemon {
    pub socket: PathBuf,
    pub url: String,
    pub ca: PathBuf,
    pub catalog: GewyvernTargetCatalog,
    _service: Service,
    _dir: Temp,
}

impl Daemon {
    pub fn new(targets: &[(&str, &Target)]) -> Self {
        let dir = Temp::new();
        let socket = dir.0.join("s");
        let ca = dir.0.join("ca");
        let mut runtime = ControlRuntime::default();
        let catalog = GewyvernTargetCatalog::default();
        for &(id, target) in targets {
            runtime
                .register_runtime(
                    RuntimeId::new(id).unwrap(),
                    id,
                    format!("http://{}/", target.address),
                )
                .unwrap();
            catalog
                .upsert(
                    id.into(),
                    GewyvernTarget::loopback(target.address, None).unwrap(),
                )
                .unwrap();
        }
        let capture = CaptureAuthority::new(catalog.clone(), Arc::new(EmptySecretStore)).unwrap();
        let ipc = IpcServer::bind(&socket, IPC)
            .unwrap()
            .with_capture_authority(capture.clone());
        let mut tls =
            RemoteServer::bind("127.0.0.1:0".parse().unwrap(), &ca, dir.0.join("key"), TLS)
                .unwrap()
                .with_capture_authority(capture);
        let url = format!("https://{}", tls.local_addr().unwrap());
        let service = Service::start(move || {
            ipc.poll_once(&mut runtime).unwrap();
            tls.poll_once(&mut runtime).unwrap();
        });
        Self {
            socket,
            url,
            ca,
            catalog,
            _service: service,
            _dir: dir,
        }
    }
}
