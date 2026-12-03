"""Test peer only: check push parentage, reject one promise, consume the other."""
import json
import socket
import sys

from h2.connection import H2Connection
from h2.events import ConnectionTerminated, DataReceived, PushedStreamReceived, ResponseReceived, StreamEnded
from h2.events import SettingsAcknowledged
from h2.settings import SettingCodes


def negotiate(conn, sock):
    confirmed = []
    # Settle the preface separately so it cannot be mistaken for a change.
    for change in [None, {SettingCodes.ENABLE_PUSH: 0}, {SettingCodes.MAX_CONCURRENT_STREAMS: 8},
                   {SettingCodes.ENABLE_PUSH: 1}]:
        if change is not None:
            conn.update_settings(change)
        sock.sendall(conn.data_to_send())
        while True:
            data = sock.recv(16384)
            assert data, "closed before SETTINGS ACK"
            events = conn.receive_data(data)
            sock.sendall(conn.data_to_send())
            acks = [e for e in events if isinstance(e, SettingsAcknowledged)]
            if acks:
                assert len(acks) == 1
                if change:
                    for key, value in change.items():
                        assert acks[0].changed_settings[key].new_value == value
                confirmed.append(conn.local_settings.enable_push)
                break
    return confirmed


def run(port):
    assert sys.stdin.buffer.readline() == b"go\n"
    conn = H2Connection()
    with socket.create_connection(("127.0.0.1", port), timeout=5) as sock:
        conn.initiate_connection()
        extra = {}
        if sys.argv[2] == "push-settings":
            extra["confirmed_push"] = negotiate(conn, sock)
        conn.send_headers(1, [(":method", "GET"), (":scheme", "http"),
                              (":authority", f"127.0.0.1:{port}"), (":path", "/parent")], end_stream=True)
        sock.sendall(conn.data_to_send())
        promises, ended, responded = [], set(), set()
        bodies = {1: bytearray(), 4: bytearray()}
        pinged = False
        while True:
            data = sock.recv(16384)
            assert data, "connection closed before GOAWAY"
            for event in conn.receive_data(data):
                if isinstance(event, PushedStreamReceived):
                    parent, child = event.parent_stream_id, event.pushed_stream_id
                    assert parent == 1
                    fields = dict(event.headers)
                    promises.append([parent, child])
                    if child == 2:
                        assert fields[b":path"] == b"/declined"
                        conn.reset_stream(child, error_code=8)
                    else:
                        assert child == 4 and fields[b":path"] == b"/accepted"
                        assert fields[b"x-fixture"] == b"private-h2-" + b"X" * 24000
                elif isinstance(event, ResponseReceived):
                    assert event.stream_id in bodies and dict(event.headers)[b":status"] == b"200"
                    responded.add(event.stream_id)
                elif isinstance(event, DataReceived):
                    bodies[event.stream_id].extend(event.data)
                    conn.acknowledge_received_data(event.flow_controlled_length, event.stream_id)
                elif isinstance(event, StreamEnded):
                    assert event.stream_id in bodies
                    ended.add(event.stream_id)
                elif isinstance(event, ConnectionTerminated):
                    assert pinged and event.error_code == 0 and event.last_stream_id == 1
                    print(json.dumps(dict(promises=promises, cancelled=2, ended=sorted(ended), **extra)))
                    return
            if ended == {1, 4} and not pinged:
                assert responded == ended and promises == [[1, 2], [1, 4]]
                assert bodies == {1: b"private-h2-parent", 4: b"private-h2-child\0\xff"}
                conn.ping(b"verified")
                pinged = True
            sock.sendall(conn.data_to_send())


run(int(sys.argv[1]))
