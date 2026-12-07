//! Unprivileged wire control for the same two Node peers as the Linux CLI test.
use serde_json::Value;
use std::{
    io::{self, BufRead, BufReader, Read, Write},
    net::{Shutdown, TcpListener, TcpStream},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

const PEER: &str = include_str!("production_capture_linux_tdd/http2_peer.cjs");
const WIRE_LIMIT: usize = 128 * 1024;

struct Peer(Child);
impl Drop for Peer {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn check_server_frames(bytes: &[u8], long: bool) {
    let mut wire = bytes;
    let mut fields = 0;
    let mut data = 0;
    let mut continued = false;
    let mut ended = false;
    let mut continuations = 0;
    while !wire.is_empty() {
        let (header, rest) = wire.split_at(9);
        let len = u32::from_be_bytes([0, header[0], header[1], header[2]]) as usize;
        let (kind, flags) = (header[3], header[4]);
        let stream = u32::from_be_bytes(header[5..].try_into().unwrap()) & 0x7fff_ffff;
        wire = &rest[len..];
        if continued {
            assert_eq!((stream, kind), (3, 9), "interleaved trailer block");
            continuations += 1;
            continued = flags & 4 == 0;
            ended = !continued;
        } else if stream == 3 {
            match kind {
                1 => {
                    fields += 1;
                    assert!(!ended);
                    if fields == 1 {
                        assert_eq!(flags & 5, 4, "initial fields cannot end this response");
                    } else {
                        assert_eq!((fields, data, flags & 1), (2, 17, 1));
                        continued = flags & 4 == 0;
                        assert_eq!(continued, long);
                        ended = !continued;
                    }
                }
                0 => {
                    assert_eq!(
                        (fields, flags & 9),
                        (1, 0),
                        "unexpected END_STREAM or padding"
                    );
                    data += len;
                }
                9 => panic!("CONTINUATION without an open field block"),
                _ => {}
            }
        }
    }
    assert_eq!((fields, data, ended, continued), (2, 17, true, false));
    assert_eq!(continuations > 0, long);
}

fn run(scenario: &str, long: bool) {
    let mut server = Peer(
        Command::new("node")
            .args(["-e", PEER, "server", scenario])
            .stdout(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let mut port = String::new();
    BufReader::new(server.0.stdout.take().unwrap())
        .read_line(&mut port)
        .unwrap();
    let port = port.trim().parse::<u16>().unwrap();
    let relay = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let mut client = Peer(
        Command::new("node")
            .args([
                "-e",
                PEER,
                "client",
                &relay.local_addr().unwrap().port().to_string(),
                scenario,
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    client.0.stdin.take().unwrap().write_all(b"go\n").unwrap();

    // Only bridge our fixture sockets. Preserve half-closes; never persist payload.
    relay.set_nonblocking(true).unwrap();
    let deadline = Instant::now() + Duration::from_secs(15);
    let mut downstream = loop {
        match relay.accept() {
            Ok((socket, _)) => break socket,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                assert!(
                    client.0.try_wait().unwrap().is_none(),
                    "client exited before connecting"
                );
                assert!(Instant::now() < deadline, "client did not connect");
                thread::sleep(Duration::from_millis(10));
            }
            Err(e) => panic!("accept fixture client: {e}"),
        }
    };
    downstream.set_nonblocking(false).unwrap();
    let mut upstream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    for socket in [&downstream, &upstream] {
        socket
            .set_read_timeout(Some(Duration::from_secs(20)))
            .unwrap();
        socket
            .set_write_timeout(Some(Duration::from_secs(20)))
            .unwrap();
    }
    let mut request = downstream.try_clone().unwrap();
    let mut send = upstream.try_clone().unwrap();
    let forward = thread::spawn(move || {
        io::copy(&mut request, &mut send).unwrap();
        send.shutdown(Shutdown::Write).unwrap();
    });
    let mut bytes = Vec::new();
    let mut chunk = [0; 8192];
    loop {
        let n = upstream.read(&mut chunk).unwrap();
        if n == 0 {
            break;
        }
        assert!(bytes.len() + n <= WIRE_LIMIT);
        bytes.extend_from_slice(&chunk[..n]);
        downstream.write_all(&chunk[..n]).unwrap();
    }
    downstream.shutdown(Shutdown::Write).unwrap();
    forward.join().unwrap();
    assert!(client.0.wait().unwrap().success());
    assert!(server.0.wait().unwrap().success());
    let oracle: Value = serde_json::from_reader(client.0.stdout.take().unwrap()).unwrap();
    assert_eq!(oracle["reset_code"], 8);
    assert_eq!(oracle["ended"], 3);
    assert_eq!(oracle["trailer_bytes"], if long { 24017 } else { 18 });
    check_server_frames(&bytes, long);
}

#[test]
#[ignore = "Node node:http2 and IPv4 loopback; no BPF privileges"]
fn real_response_trailers_end_on_headers_not_data() {
    run("short-trailers", false);
    run("continued-trailers", true);
}
