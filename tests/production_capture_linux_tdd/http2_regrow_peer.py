"""Recover using SETTINGS alone. Open stream 5 only after the peer has applied size 23."""
import json

from h2.config import H2Configuration
from h2.connection import H2Connection
from h2.events import DataReceived, PingAckReceived, PingReceived, RemoteSettingsChanged, RequestReceived, StreamEnded, WindowUpdated
from h2.settings import SettingCodes

INITIAL = SettingCodes.INITIAL_WINDOW_SIZE
OPEN_FIVE, AT_ZERO, DONE = b"openfive", b"now-zero", b"all-done"
TRANSFER = [(1, b"private-h2-initial-value"), (3, b"sibling"), (5, b"hi"),
            (1, b"x"), (3, b"3" * 18), (5, b"5" * 23)]


def server(sock):
    conn = H2Connection(config=H2Configuration(client_side=False))
    conn.initiate_connection()
    sock.sendall(conn.data_to_send())
    opened, sizes, refused, samples = [], [], [], {}

    def sample(phase):
        raw = [conn.streams[sid].outbound_flow_control_window for sid in opened]
        assert raw == [conn.local_flow_control_window(sid) for sid in opened]
        samples[phase] = [conn.outbound_flow_control_window, *raw]

    while True:
        for e in events(conn, sock):
            if isinstance(e, WindowUpdated):
                raise AssertionError("unexpected WINDOW_UPDATE from client")
            if isinstance(e, RequestReceived):
                opened.append(e.stream_id)
                conn.send_headers(e.stream_id, [(":status", "200")])
                if e.stream_id == 3:
                    assert opened == [1, 3] and sizes[-1] == 32
                    conn.send_data(*TRANSFER[0])
                    sample("before_shrink")
                elif e.stream_id == 5:
                    assert opened == [1, 3, 5] and sizes[-1] == 23
                    sample("open_5")
                    conn.send_data(*TRANSFER[2])
                    sample("spent_5")
            elif isinstance(e, RemoteSettingsChanged) and INITIAL in e.changed_settings:
                change = e.changed_settings[INITIAL]
                if sizes:
                    assert change.original_value == sizes[-1]
                size = change.new_value
                sizes.append(size)
                if size in (10, 23, 24, 25):
                    sample(str(size))
                    if size != 25:
                        refused.append(refused_one_octet(conn, 1))
                    if size == 10:
                        conn.send_data(*TRANSFER[1])
                        sample("spent_3")
                    elif size == 23:
                        conn.ping(OPEN_FIVE)
                    elif size == 24:
                        conn.ping(AT_ZERO)
                    else:
                        for sid, body in TRANSFER[3:]:
                            conn.send_data(sid, body, end_stream=True)
            elif isinstance(e, PingReceived):
                assert e.ping_data == DONE and opened == [1, 3, 5] and sizes[-1] == 25
                print(json.dumps(dict(sizes=sizes, windows=samples, refused_at=refused,
                                      final_connection=conn.outbound_flow_control_window)), flush=True)
                sock.sendall(conn.data_to_send())
                return
        sock.sendall(conn.data_to_send())


def client(sock):
    conn = H2Connection()
    conn.initiate_connection()
    conn.update_settings({INITIAL: 32})
    for sid in (1, 3):
        open_get(conn, sid)
    sock.sendall(conn.data_to_send())
    seen, ended, barriers = [], [], []
    while True:
        for e in events(conn, sock):
            if isinstance(e, WindowUpdated):
                raise AssertionError("unexpected WINDOW_UPDATE from server")
            if isinstance(e, DataReceived):
                assert (e.stream_id, e.data) == TRANSFER[len(seen)]
                seen.append([e.stream_id, e.flow_controlled_length])
                if len(seen) <= 3:
                    conn.update_settings({INITIAL: (10, 23, 24)[len(seen) - 1]})
                else:
                    assert barriers == [OPEN_FIVE, AT_ZERO]
            elif isinstance(e, PingReceived):
                if e.ping_data == OPEN_FIVE:
                    assert not barriers and len(seen) == 2
                    open_get(conn, 5)
                else:
                    assert e.ping_data == AT_ZERO and barriers == [OPEN_FIVE] and len(seen) == 3
                    conn.update_settings({INITIAL: 25})
                barriers.append(e.ping_data)
            elif isinstance(e, StreamEnded):
                ended.append(e.stream_id)
                if ended == [1, 3, 5]:
                    conn.ping(DONE)
            elif isinstance(e, PingAckReceived):
                assert e.ping_data == DONE and ended == [1, 3, 5]
                print(json.dumps(dict(data=seen, ended=ended)))
                return
        sock.sendall(conn.data_to_send())
