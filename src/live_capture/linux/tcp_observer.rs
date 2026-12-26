use super::*;
use serde::Serialize;
use std::marker::PhantomData;
use std::os::fd::BorrowedFd;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Default, Serialize)]
#[repr(C)]
struct Counts {
    unanchored_payload_packets: u64,
    missing_cookie: u64,
    admission_failures: u64,
    invalid_packets: u64,
}
const _: () = assert!(size_of::<Counts>() == 32);

struct Object<'a>(&'a Api, NonNull<c_void>);
impl Drop for Object<'_> {
    fn drop(&mut self) {
        unsafe { (self.0.close)(self.1.as_ptr()) }
    }
}
impl<'a> Object<'a> {
    fn load(api: &'a Api, path: &Path) -> Result<Self, CaptureError> {
        let name = CString::new(path.as_os_str().as_bytes())
            .map_err(|e| CaptureError::new("capture_path_invalid", e.to_string()))?;
        let object = Self(
            api,
            api.pointer(
                unsafe { (api.open)(name.as_ptr(), std::ptr::null()) },
                "capture_object_open_failed",
            )?,
        );
        if unsafe { (api.load)(object.1.as_ptr()) } != 0 {
            return Err(CaptureError::new(
                "capture_object_load_failed",
                std::io::Error::last_os_error().to_string(),
            ));
        }
        Ok(object)
    }

    fn checked_map<K, V>(
        &self,
        name: &std::ffi::CStr,
        kind: MapKind,
    ) -> Result<CheckedMap<'_, K, V>, CaptureError> {
        let fd = unsafe { (self.0.map_fd)(self.1.as_ptr(), name.as_ptr()) };
        if fd < 0 {
            return Err(CaptureError::new(
                "capture_maps_missing",
                name.to_string_lossy(),
            ));
        }
        let mut info = MapInfoPrefix::default();
        let mut len = size_of::<MapInfoPrefix>() as u32;
        // SAFETY: the kernel writes at most len bytes to the initialized UAPI prefix.
        if unsafe { (self.0.obj_info)(fd, (&raw mut info).cast(), &mut len) } != 0 {
            return Err(CaptureError::new(
                "capture_map_info_failed",
                format!(
                    "{}: {}",
                    name.to_string_lossy(),
                    std::io::Error::last_os_error()
                ),
            ));
        }
        info.check::<K, V>(len, kind, name)?;
        // SAFETY: libbpf owns the fd until the borrowed Object is dropped.
        Ok(CheckedMap {
            fd: unsafe { BorrowedFd::borrow_raw(fd) },
            types: PhantomData,
        })
    }
}

enum MapKind {
    Flows,
    Counts,
}
const MAX_FLOWS: usize = 64;
// Stable leading fields of Linux struct bpf_map_info; no trailing fields requested.
#[repr(C)]
#[derive(Default)]
struct MapInfoPrefix {
    kind: u32,
    id: u32,
    key_size: u32,
    value_size: u32,
    max_entries: u32,
}
impl MapInfoPrefix {
    fn check<K, V>(
        &self,
        len: u32,
        kind: MapKind,
        name: &std::ffi::CStr,
    ) -> Result<(), CaptureError> {
        let (ty, entries) = match kind {
            MapKind::Flows => (1, MAX_FLOWS as u32), // BPF_MAP_TYPE_HASH
            MapKind::Counts => (2, 1),               // BPF_MAP_TYPE_ARRAY
        };
        if len as usize != size_of::<Self>()
            || self.kind != ty
            || self.max_entries != entries
            || self.key_size as usize != size_of::<K>()
            || self.value_size as usize != size_of::<V>()
        {
            return Err(CaptureError::new(
                "capture_map_layout_invalid",
                format!(
                    "{}: expected type/key/value/entries {ty}/{}/{}/{entries}, got {}/{}/{}/{} (info bytes {len})",
                    name.to_string_lossy(),
                    size_of::<K>(),
                    size_of::<V>(),
                    self.kind,
                    self.key_size,
                    self.value_size,
                    self.max_entries
                ),
            ));
        }
        Ok(())
    }
}

struct CheckedMap<'a, K, V> {
    fd: BorrowedFd<'a>,
    types: PhantomData<fn(K) -> V>,
}

// SAFETY: K/V must still have the protocol's integer-only field layout.
unsafe fn lookup<K, V: Default>(
    api: &Api,
    map: &CheckedMap<'_, K, V>,
    key: &K,
) -> Result<V, CaptureError> {
    let mut v = V::default();
    // The two call sites pair the embedded object's map with its repr(C) value.
    if unsafe {
        (api.lookup)(
            map.fd.as_raw_fd(),
            std::ptr::from_ref(key).cast(),
            std::ptr::from_mut(&mut v).cast(),
        )
    } != 0
    {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(v)
}

pub(super) const STREAM_HEADERS: &[(&str, &str)] = &[(
    "scoped_stream.inc.c",
    include_str!("../../../ebpf/production/scoped_stream.inc.c"),
)];

pub(super) struct EventStream<'a, T> {
    pub conflicting: bool,
    pub partial: bool,
    pub fault: u32,
    pub port: u32,
    pub segments: u32,
    pub count: u32,
    pub items: &'a [T],
}
impl<T: Copy> EventStream<'_, T> {
    pub fn render(
        &self,
        cookie: u64,
        decode: impl FnMut(T) -> Option<serde_json::Value>,
    ) -> (serde_json::Value, bool) {
        use serde_json::json;
        let mut outcome = match self.fault {
            _ if self.conflicting => "conflicting",
            0 if self.partial => "partial_frame",
            0 => "framed",
            1 => "sequence_discontinuity",
            2 => "malformed_frame",
            3 => "unsupported_type",
            4 => "limit_reached",
            5 => "segment_budget_exhausted",
            _ => "read_failure",
        };
        let mut events = Vec::new();
        if outcome == "framed" {
            if let Some(decoded) = self
                .items
                .get(..self.count as usize)
                .and_then(|v| v.iter().copied().map(decode).collect::<Option<Vec<_>>>())
            {
                events = decoded;
            } else {
                outcome = "invalid_map_record";
            }
        }
        (
            json!({"socket_cookie":cookie.to_string(),"local_port":self.port,"outcome":outcome,
        "events":events,"server_payload_segments":self.segments}),
            outcome != "framed",
        )
    }
}

pub(super) struct Spec {
    pub kind: &'static str,
    pub code: &'static str,
    pub headers: &'static [(&'static str, &'static str)],
    pub port_define: &'static str,
    pub program: &'static std::ffi::CStr,
    pub rows: &'static std::ffi::CStr,
}

// One monotonic observation window for every socket, independent of map
// enumeration and JSON serialization time. Relative intervals only.
pub(super) type CaptureWindow = Option<(u64, u64)>;
type PairRenderer<Row> =
    fn(u64, Option<Row>, Option<Row>, CaptureWindow) -> (serde_json::Value, bool);

pub(super) struct ClientEgress<Render> {
    pub program: &'static std::ffi::CStr,
    pub rows: &'static std::ffi::CStr,
    pub render_pair: Render,
}

// SAFETY: Row must have the exact integer-only layout of spec.rows. The
// embedded object's counts map and u64 row keys must match this reader.
pub(super) unsafe fn observe<Row: Default>(
    spec: Spec,
    target: (&Path, u16, u32),
    stop: &AtomicBool,
    ready: impl FnOnce(),
    render: impl Fn(u64, Row) -> (serde_json::Value, bool),
) -> Result<(serde_json::Value, bool), CaptureError> {
    // SAFETY: Only the caller's ingress map is read in this mode.
    unsafe {
        observe_scoped(
            spec,
            target,
            stop,
            ready,
            render,
            None::<ClientEgress<PairRenderer<Row>>>,
        )
    }
}

// SAFETY: Both specified maps must be keyed by u64 with exactly the Row layout.
pub(super) unsafe fn observe_scoped<Row: Default>(
    spec: Spec,
    target: (&Path, u16, u32),
    stop: &AtomicBool,
    ready: impl FnOnce(),
    render: impl Fn(u64, Row) -> (serde_json::Value, bool),
    egress: Option<
        ClientEgress<
            impl FnMut(u64, Option<Row>, Option<Row>, CaptureWindow) -> (serde_json::Value, bool),
        >,
    >,
) -> Result<(serde_json::Value, bool), CaptureError> {
    let (path, port, seconds) = target;
    if port == 0 || !(1..=300).contains(&seconds) {
        return Err(CaptureError::new(
            "capture_options_invalid",
            "nonzero TCP port and 1..300 seconds required",
        ));
    }
    let (scope, canonical) = open_scope(path)?;
    let (scratch, object_path) = compile_source(
        spec.code,
        &["-mcpu=v3".into(), format!("-D{}={port}", spec.port_define)],
        spec.headers,
    )?;
    let api = Api::new()?;
    let object = Object::load(&api, &object_path)?;
    let prefixes = object.checked_map::<u64, Row>(spec.rows, MapKind::Flows)?;
    let counters = object.checked_map::<u32, Counts>(c"counts", MapKind::Counts)?;
    let attach = |program: &std::ffi::CStr, direction| {
        let prog = api.pointer(
            unsafe { (api.find_program)(object.1.as_ptr(), program.as_ptr()) },
            "capture_program_missing",
        )?;
        link(
            unsafe { (api.program_fd)(prog.as_ptr()) },
            scope.as_raw_fd(),
            direction,
        )
    };
    let client_map = egress
        .as_ref()
        .map(|e| object.checked_map::<u64, Row>(e.rows, MapKind::Flows))
        .transpose()?;
    let attached_ns = egress.as_ref().and_then(|_| clock().ok());
    let ingress = attach(spec.program, 0)?;
    let outbound = egress.as_ref().map(|e| attach(e.program, 1)).transpose()?;
    drop(scratch);
    ready();
    let start = Instant::now();
    let scope_id = scope.metadata()?;
    while !stop.load(Ordering::Relaxed) && start.elapsed() < Duration::from_secs(seconds.into()) {
        if !fs::metadata(&canonical)
            .is_ok_and(|m| m.dev() == scope_id.dev() && m.ino() == scope_id.ino())
        {
            return Err(CaptureError::new(
                "capture_scope_removed",
                "target cgroup removed or replaced",
            ));
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    drop((outbound, ingress));
    let window = attached_ns.and_then(|start| Some((start, clock().ok()?)));
    let counts = unsafe { lookup(&api, &counters, &0u32) }?;
    let mut incomplete = counts.unanchored_payload_packets != 0
        || counts.admission_failures != 0
        || counts.invalid_packets != 0
        || counts.missing_cookie != 0;
    let mut server = unsafe { read_rows(&api, &prefixes) }?;
    let mut rows = BTreeMap::new();
    let scope_name = if let (Some(mut extra), Some(fd)) = (egress, client_map) {
        let mut client = unsafe { read_rows(&api, &fd) }?;
        while let Some((key, row)) = server.pop_first() {
            let (value, partial) = (extra.render_pair)(key, Some(row), client.remove(&key), window);
            incomplete |= partial;
            rows.insert(key, value);
        }
        for (key, row) in client {
            let (value, partial) = (extra.render_pair)(key, None, Some(row), window);
            incomplete |= partial;
            rows.insert(key, value);
        }
        "ipv4_loopback_client_bidirectional"
    } else {
        for (key, row) in server {
            let (value, partial) = render(key, row);
            incomplete |= partial;
            rows.insert(key, value);
        }
        "ipv4_loopback_client_ingress"
    };
    let report = report(
        spec.kind,
        scope_name,
        &canonical,
        port,
        counts,
        incomplete,
        rows.into_values().collect(),
    );
    Ok((report, incomplete))
}

fn report(
    kind: &str,
    scope: &str,
    cgroup: &Path,
    port: u16,
    counts: Counts,
    incomplete: bool,
    rows: Vec<serde_json::Value>,
) -> serde_json::Value {
    serde_json::json!({"schema_version":1,"kind":kind,
        "scope":scope,"cgroup":cgroup,"remote_tcp_port":port,
        "incomplete":incomplete,"counters":counts,"connections":rows})
}

#[cfg(test)]
pub(super) fn synthetic_report(
    kind: &str,
    scope: &str,
    (row, incomplete): (serde_json::Value, bool),
) -> serde_json::Value {
    report(
        kind,
        scope,
        Path::new("/synthetic/client"),
        8080,
        Counts::default(),
        incomplete,
        vec![row],
    )
}

// SAFETY: fd must identify a stable u64 -> Row map of at most 64 entries.
unsafe fn read_rows<Row: Default>(
    api: &Api,
    map: &CheckedMap<'_, u64, Row>,
) -> Result<BTreeMap<u64, Row>, CaptureError> {
    let mut rows = BTreeMap::new();
    let mut last: Option<u64> = None;
    loop {
        let mut key = 0u64;
        let prev = last
            .as_ref()
            .map_or(std::ptr::null(), |v| std::ptr::from_ref(v).cast());
        let rc = unsafe { (api.next_key)(map.fd.as_raw_fd(), prev, (&raw mut key).cast()) };
        if rc != 0 {
            let err = std::io::Error::last_os_error();
            if err.raw_os_error() == Some(libc::ENOENT) {
                break;
            }
            return Err(err.into());
        }
        if rows.len() >= MAX_FLOWS || rows.contains_key(&key) {
            return Err(CaptureError::new(
                "capture_map_unstable",
                "unexpected TCP observer map enumeration",
            ));
        }
        rows.insert(key, unsafe { lookup(api, map, &key) }?);
        last = Some(key);
    }
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires Linux BPF load privileges and clang; never attaches"]
    fn kernel_map_fd_rejects_incompatible_reader() {
        let (_scratch, path) = compile_source(
            include_str!("../../../ebpf/production/http_status.bpf.c"),
            &["-mcpu=v3".into(), "-DHTTP_PORT=8080".into()],
            &[],
        )
        .unwrap();
        let api = Api::new().unwrap();
        let object = Object::load(&api, &path).unwrap();
        object
            .checked_map::<u32, Counts>(c"counts", MapKind::Counts)
            .unwrap();
        for err in [
            object
                .checked_map::<u64, Counts>(c"counts", MapKind::Counts)
                .err(),
            object
                .checked_map::<u32, u32>(c"counts", MapKind::Counts)
                .err(),
            object
                .checked_map::<u32, Counts>(c"counts", MapKind::Flows)
                .err(),
        ] {
            assert_eq!(err.unwrap().code, "capture_map_layout_invalid");
        }
    }

    #[test]
    fn kernel_map_metadata_must_match_before_reading() {
        let len = size_of::<MapInfoPrefix>() as u32;
        let info = || MapInfoPrefix {
            kind: 1,
            id: 31,
            key_size: 8,
            value_size: 16,
            max_entries: 64,
        };
        assert!(
            info()
                .check::<u64, [u64; 2]>(len, MapKind::Flows, c"flows")
                .is_ok()
        );
        for (n, bad) in [
            (len - 4, info()),
            (len, MapInfoPrefix { kind: 5, ..info() }),
            (
                len,
                MapInfoPrefix {
                    key_size: 4,
                    ..info()
                },
            ),
            (
                len,
                MapInfoPrefix {
                    value_size: 24,
                    ..info()
                },
            ),
            (
                len,
                MapInfoPrefix {
                    value_size: 8,
                    ..info()
                },
            ),
            (
                len,
                MapInfoPrefix {
                    max_entries: 65,
                    ..info()
                },
            ),
        ] {
            assert_eq!(
                bad.check::<u64, [u64; 2]>(n, MapKind::Flows, c"client_flows")
                    .unwrap_err()
                    .code,
                "capture_map_layout_invalid"
            );
        }
        let counts = MapInfoPrefix {
            kind: 2,
            key_size: 4,
            value_size: 32,
            max_entries: 1,
            ..info()
        };
        assert!(
            counts
                .check::<u32, Counts>(len, MapKind::Counts, c"counts")
                .is_ok()
        );
        assert!(
            info()
                .check::<u32, Counts>(len, MapKind::Counts, c"counts")
                .is_err()
        );
    }
}
