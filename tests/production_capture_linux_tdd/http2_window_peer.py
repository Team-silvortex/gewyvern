"""Unprivileged hyper-h2 peers: exhaust a stream, grant connection credit alone, then resume."""
import json
import socket
import sys

from h2.config import H2Configuration
from h2.connection import H2Connection
from h2.events import DataReceived, PingAckReceived, PingReceived, RequestReceived, StreamEnded, WindowUpdated
from h2.settings import SettingCodes

# DATA containing a complete WINDOW_UPDATE lookalike must not produce credit.
FIRST = bytes.fromhex("0000040800000000010000ffff") + b"abc"
TAIL = b"private-h2-resumed"
UPLOAD = b"private-h2-upload"
PING = b"connonly"


def receive(h2, sock):
    data = sock.recv(16384)
    assert data, "peer closed before flow-control proof completed"
    return h2.receive_data(data)


def server(sock, padded):
    h2 = H2Connection(config=H2Configuration(client_side=False))
    h2.initiate_connection()
    sock.sendall(h2.data_to_send())
    updates = []
    barrier = False
    upload = []
    while True:
        for event in receive(h2, sock):
            if isinstance(event, RequestReceived):
                assert event.stream_id == 1 and h2.local_flow_control_window(1) == (22 if padded else 16)
                h2.increment_flow_control_window(211)
                h2.increment_flow_control_window(17, stream_id=1)
                h2.send_headers(1, [(":status", "200")])
                h2.send_data(1, FIRST, pad_length=5 if padded else None)
                assert h2.local_flow_control_window(1) == 0
            elif isinstance(event, WindowUpdated):
                updates.append([event.stream_id, event.delta])
            elif isinstance(event, DataReceived):
                assert event.data == (UPLOAD if padded else b"")
                upload.append(event.flow_controlled_length)
            elif isinstance(event, PingReceived):
                assert event.ping_data == PING and updates == [[0, 1000]]
                assert h2.local_flow_control_window(1) == 0
                barrier = True
            elif isinstance(event, StreamEnded):
                assert barrier and updates == [[0, 1000], [1, 7], [1, 20 if padded else 11]]
                assert upload == ([21] if padded else [0])
                if padded:
                    h2.send_data(1, b"", pad_length=7)
                assert h2.local_flow_control_window(1) == len(TAIL) + int(padded)
                h2.send_data(1, TAIL, end_stream=True, pad_length=0 if padded else None)
                assert h2.local_flow_control_window(1) == 0
                sock.sendall(h2.data_to_send())
                return
        sock.sendall(h2.data_to_send())


def client(sock, padded):
    h2 = H2Connection()
    h2.initiate_connection()
    h2.update_settings({SettingCodes.INITIAL_WINDOW_SIZE: 22 if padded else 16})
    h2.send_headers(1, [(":method", "POST"), (":scheme", "http"), (":authority", "localhost"),
                        (":path", "/window")], end_stream=False)
    sock.sendall(h2.data_to_send())
    received, updates = bytearray(), []
    sizes = []
    barrier = False
    while True:
        for event in receive(h2, sock):
            if isinstance(event, WindowUpdated):
                updates.append([event.stream_id, event.delta])
            elif isinstance(event, DataReceived):
                received.extend(event.data)
                sizes.append([len(event.data), event.flow_controlled_length])
                if not barrier:
                    assert received == FIRST and updates == [[0, 211], [1, 17]]
                    h2.increment_flow_control_window(1000)
                    h2.ping(PING)
            elif isinstance(event, PingAckReceived):
                assert event.ping_data == PING and received == FIRST and not barrier
                barrier = True
                h2.increment_flow_control_window(7, stream_id=1)
                h2.increment_flow_control_window(20 if padded else 11, stream_id=1)
                if padded:
                    h2.send_data(1, UPLOAD, end_stream=True, pad_length=3)
                else:
                    h2.end_stream(1)
            elif isinstance(event, StreamEnded):
                assert barrier and event.stream_id == 1 and received == FIRST + TAIL
                result = dict(server_updates=updates, verified_body_bytes=len(received),
                              connection_only_barrier=True)
                if padded:
                    result["data_lengths"] = sizes
                print(json.dumps(result))
                return
        sock.sendall(h2.data_to_send())


if sys.argv[1] == "window-server":
    with socket.socket() as listener:
        listener.bind(("127.0.0.1", 0))
        listener.listen(1)
        print(listener.getsockname()[1], flush=True)
        sock, _ = listener.accept()
        with sock:
            sock.settimeout(5)
            server(sock, sys.argv[-1] == "window-padded")
else:
    assert sys.stdin.buffer.readline() == b"go\n"
    with socket.create_connection(("127.0.0.1", int(sys.argv[2])), timeout=5) as sock:
        client(sock, sys.argv[-1] == "window-padded")
