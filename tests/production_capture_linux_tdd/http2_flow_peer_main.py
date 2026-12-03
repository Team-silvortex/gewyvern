# Appended to each flow-control peer; the scenario supplies server() and client().
import socket
import sys

from h2.exceptions import FlowControlError


def open_get(conn, sid):
    conn.send_headers(sid, [(":method", "GET"), (":scheme", "http"),
                      (":authority", "localhost"), (":path", "/")], end_stream=True)


def refused_one_octet(conn, sid):
    try:
        conn.send_data(sid, b"x")
    except FlowControlError:
        return conn.local_flow_control_window(sid)
    raise AssertionError(f"stream {sid} sent positive-length DATA without credit")


def events(conn, sock):
    chunk = sock.recv(16384)
    assert chunk, "connection closed before the final acknowledgement"
    return conn.receive_data(chunk)


if "-pair-" in sys.argv[1]:
    run_pair(sys.argv)
elif sys.argv[1].endswith("-server"):
    with socket.socket() as listener:
        listener.bind(("127.0.0.1", 0))
        listener.listen(1)
        print(listener.getsockname()[1], flush=True)
        sock, _ = listener.accept()
        with sock:
            sock.settimeout(5)
            server(sock)
else:
    assert sys.stdin.buffer.readline() == b"go\n"
    with socket.create_connection(("127.0.0.1", int(sys.argv[2])), timeout=5) as sock:
        client(sock)
