"""Two real hyper-h2 streams on one socket. No timers decide when credit is granted."""
import json

from h2.config import H2Configuration
from h2.connection import H2Connection
from h2.events import DataReceived, PingAckReceived, PingReceived, RequestReceived, StreamEnded, WindowUpdated
from h2.settings import SettingCodes

A, B, C, D = b"private-h2-first", b"side", b"private-h2-side", b"resumed!!"
CHECK, DONE = b"sideonly", b"all-done"


def server(sock):
    conn = H2Connection(config=H2Configuration(client_side=False))
    conn.initiate_connection()
    sock.sendall(conn.data_to_send())
    opened, grants, windows = [], [], []
    while True:
        for e in events(conn, sock):
            if isinstance(e, RequestReceived):
                opened.append(e.stream_id)
                conn.send_headers(e.stream_id, [(":status", "200")])
                if opened == [1, 3]:
                    conn.send_data(1, A)
                    windows.append([conn.local_flow_control_window(i) for i in opened])
                    assert windows[-1] == [0, 16]
                    conn.send_data(3, B, pad_length=1)
            elif isinstance(e, WindowUpdated):
                grants.append([e.stream_id, e.delta])
                if e.stream_id == 1:
                    assert grants == [[0, 37], [3, 5], [1, 9]]
                    assert conn.local_flow_control_window(1) == len(D)
                    conn.send_data(1, D, end_stream=True)
            elif isinstance(e, PingReceived):
                if e.ping_data == CHECK:
                    assert grants == [[0, 37], [3, 5]]
                    windows.append([conn.local_flow_control_window(i) for i in opened])
                    assert windows[-1] == [0, len(C)]
                    conn.send_data(3, C, end_stream=True)
                    assert conn.local_flow_control_window(1) == 0
                else:
                    assert e.ping_data == DONE and grants[-1] == [1, 9]
                    sock.sendall(conn.data_to_send())
                    print(json.dumps(dict(windows=windows, grants=grants)), flush=True)
                    return
        sock.sendall(conn.data_to_send())


def client(sock):
    conn = H2Connection()
    conn.initiate_connection()
    conn.update_settings({SettingCodes.INITIAL_WINDOW_SIZE: 16})
    for stream in [1, 3]:
        conn.send_headers(stream, [(":method", "GET"), (":scheme", "http"),
                          (":authority", "localhost"), (":path", "/")], end_stream=True)
    sock.sendall(conn.data_to_send())
    expected = [(1, A), (3, B), (3, C), (1, D)]
    seen, ended = [], []
    checked = False
    while True:
        for e in events(conn, sock):
            if isinstance(e, DataReceived):
                assert (e.stream_id, e.data) == expected[len(seen)]
                seen.append([e.stream_id, len(e.data), e.flow_controlled_length])
                if len(seen) == 2:
                    conn.increment_flow_control_window(37)
                    conn.increment_flow_control_window(5, stream_id=3)
                    conn.ping(CHECK)
            elif isinstance(e, PingAckReceived):
                if e.ping_data == CHECK:
                    checked = True
                else:
                    assert e.ping_data == DONE and ended == [3, 1]
                    print(json.dumps(dict(data=seen, ended=ended)))
                    return
            elif isinstance(e, StreamEnded):
                ended.append(e.stream_id)
                if e.stream_id == 3:
                    assert checked and len(seen) == 3
                    conn.increment_flow_control_window(9, stream_id=1)
                else:
                    assert ended == [3, 1] and len(seen) == 4
                    conn.ping(DONE)
        sock.sendall(conn.data_to_send())


