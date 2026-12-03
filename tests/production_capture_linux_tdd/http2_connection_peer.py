"""Connection-credit oracle: local send refusals never become wire events."""
import json

from h2.config import H2Configuration
from h2.connection import H2Connection
from h2.events import DataReceived, PingAckReceived, PingReceived, RequestReceived, StreamEnded, WindowUpdated
from h2.exceptions import FlowControlError

MARKER = b"private-h2-connection-window"
BLOCK = (MARKER * (16384 // len(MARKER) + 1))[:16384]
DRAIN = [(1, BLOCK), (3, BLOCK), (1, BLOCK), (3, BLOCK[:-1])]
TAIL = [(1, b"first"), (3, b"finished")]
BLOCKED, DONE = b"zero-ack", b"all-done"


def snapshot(conn):
    return dict(connection=conn.outbound_flow_control_window,
                streams=[conn.streams[i].outbound_flow_control_window for i in (1, 3)],
                usable=[conn.local_flow_control_window(i) for i in (1, 3)])


def server(sock):
    conn = H2Connection(config=H2Configuration(client_side=False))
    conn.initiate_connection()
    sock.sendall(conn.data_to_send())
    opened, grants, windows, rejected = [], [], {}, []
    while True:
        for e in events(conn, sock):
            if isinstance(e, RequestReceived):
                opened.append(e.stream_id)
                conn.send_headers(e.stream_id, [(":status", "200")])
                if opened == [1, 3]:
                    assert conn.outbound_flow_control_window == 65535
                    for sid, payload in DRAIN:
                        conn.send_data(sid, payload)
                    windows["exhausted"] = snapshot(conn)
            elif isinstance(e, WindowUpdated):
                grants.append([e.stream_id, e.delta])
                if e.stream_id == 1:
                    assert grants == [[1, 19]]
                    windows["stream_only"] = snapshot(conn)
                    for sid in (1, 3):
                        try:
                            conn.send_data(sid, b"x")
                        except FlowControlError:
                            rejected.append(sid)
                        else:
                            raise AssertionError("positive DATA escaped a zero connection window")
                    assert snapshot(conn) == windows["stream_only"]
                    conn.ping(BLOCKED)
                else:
                    assert grants == [[1, 19], [0, 13]] and rejected == [1, 3]
                    windows["connection_grant"] = snapshot(conn)
                    for sid, payload in TAIL:
                        conn.send_data(sid, payload, end_stream=True)
                    assert conn.outbound_flow_control_window == 0
            elif isinstance(e, PingReceived):
                assert e.ping_data == DONE and len(grants) == 2
                print(json.dumps(dict(windows=windows, rejected=rejected, grants=grants)), flush=True)
                sock.sendall(conn.data_to_send())
                return
        sock.sendall(conn.data_to_send())


def client(sock):
    conn = H2Connection()
    conn.initiate_connection()
    for sid in (1, 3):
        conn.send_headers(sid, [(":method", "GET"), (":scheme", "http"),
                          (":authority", "localhost"), (":path", "/")], end_stream=True)
    sock.sendall(conn.data_to_send())
    expected = DRAIN + TAIL
    seen, ended = [], []
    released = False
    while True:
        for e in events(conn, sock):
            if isinstance(e, DataReceived):
                assert (e.stream_id, e.data) == expected[len(seen)]
                assert len(seen) < len(DRAIN) or released
                seen.append([e.stream_id, e.flow_controlled_length])
                if len(seen) == len(DRAIN):
                    # Do not acknowledge_received_data(): only these explicit grants may be sent.
                    conn.increment_flow_control_window(19, stream_id=1)
            elif isinstance(e, PingReceived):
                assert e.ping_data == BLOCKED and not released and len(seen) == len(DRAIN)
                released = True
                conn.increment_flow_control_window(13)
            elif isinstance(e, StreamEnded):
                ended.append(e.stream_id)
                if ended == [1, 3]:
                    conn.ping(DONE)
            elif isinstance(e, PingAckReceived):
                assert e.ping_data == DONE and released and ended == [1, 3]
                print(json.dumps(dict(data=seen, ended=ended)))
                return
        sock.sendall(conn.data_to_send())
