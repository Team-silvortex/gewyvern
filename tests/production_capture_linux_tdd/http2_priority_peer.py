"""Test-only HTTP/2 client for legacy priority-bearing request HEADERS."""
import json
import socket
import sys

from h2.connection import H2Connection
from h2.events import ConnectionTerminated, DataReceived, ResponseReceived, StreamEnded, StreamReset
from hyperframe.frame import ContinuationFrame, Frame, HeadersFrame


def run(port, combined):
    assert sys.stdin.buffer.readline() == b"go\n"
    conn = H2Connection()
    with socket.create_connection(("127.0.0.1", port), timeout=5) as sock:
        conn.initiate_connection()
        sock.sendall(conn.data_to_send())
        base = [(":method", "GET"), (":scheme", "http"), (":authority", f"127.0.0.1:{port}")]
        conn.send_headers(1, base + [(":path", "/cancel")], end_stream=True)
        conn.send_headers(3, base + [(":path", "/ok"), ("x-fixture", "private-h2-priority-request")], end_stream=True,
                          priority_depends_on=1, priority_weight=256, priority_exclusive=True)
        requests = conn.data_to_send()
        remaining = memoryview(requests)
        priorities = []
        wire = bytearray()
        while remaining:
            frame, size = Frame.parse_frame_header(remaining[:9])
            frame.parse_body(remaining[9:9 + size])
            if isinstance(frame, HeadersFrame) and "PRIORITY" in frame.flags:
                priorities.append(dict(stream_id=frame.stream_id, parent=frame.depends_on,
                                       weight=frame.stream_weight + 1, exclusive=frame.exclusive))
                if combined:
                    # Preserve HPACK bytes and END_STREAM on HEADERS; change only framing.
                    trailer = ContinuationFrame(frame.stream_id)
                    frame.data, trailer.data = frame.data[:1], frame.data[1:]
                    assert trailer.data
                    frame.flags.remove("END_HEADERS")
                    frame.flags.add("PADDED")
                    frame.pad_length = 7
                    trailer.flags.add("END_HEADERS")
                    wire.extend(frame.serialize() + trailer.serialize())
                else:
                    wire.extend(remaining[:9 + size])
            else:
                wire.extend(remaining[:9 + size])
            remaining = remaining[9 + size:]
        assert priorities == [dict(stream_id=3, parent=1, weight=256, exclusive=True)]
        if not combined:
            assert wire == requests
        sock.sendall(wire)
        cancelled = ended = pinged = False
        fields, body = {}, bytearray()
        while True:
            data = sock.recv(16384)
            assert data, "connection closed before GOAWAY"
            for event in conn.receive_data(data):
                if isinstance(event, StreamReset):
                    assert event.stream_id == 1 and event.error_code == 8
                    cancelled = True
                elif isinstance(event, ResponseReceived):
                    assert event.stream_id == 3
                    fields = dict(event.headers)
                elif isinstance(event, DataReceived):
                    assert event.stream_id == 3
                    body.extend(event.data)
                    conn.acknowledge_received_data(event.flow_controlled_length, event.stream_id)
                elif isinstance(event, StreamEnded):
                    assert event.stream_id == 3
                    assert fields[b":status"] == b"200" and fields[b"x-fixture"] == b"private-h2-header"
                    assert body == b"private-h2-body\0\xff"
                    ended = True
                elif isinstance(event, ConnectionTerminated):
                    assert pinged and event.error_code == 0 and event.last_stream_id == 3
                    assert event.additional_data == b"private-h2-debug"
                    print(json.dumps(dict(priority_request=priorities[0], reframed=combined, reset=1, reset_code=8,
                                          ended=3, goaway_last=3, goaway_code=0)))
                    return
            if cancelled and ended and not pinged:
                conn.ping(b"verified")
                pinged = True
            sock.sendall(conn.data_to_send())


run(int(sys.argv[1]), sys.argv[2] == "priority-combined")
