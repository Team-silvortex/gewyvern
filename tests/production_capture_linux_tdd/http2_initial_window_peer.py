"""Both streams are open before the reduction. Advance only on peer evidence."""
import json

from h2.config import H2Configuration
from h2.connection import H2Connection
from h2.events import DataReceived, PingAckReceived, PingReceived, RemoteSettingsChanged, RequestReceived, StreamEnded, WindowUpdated
from h2.settings import SettingCodes

INITIAL = SettingCodes.INITIAL_WINDOW_SIZE
FIRST = b"private-h2-initial-value"
TRANSFER = [(1, FIRST), (3, b"sibling"), (1, b"x"), (3, b"end")]
NEG, ZERO, DONE = b"negative", b"now-zero", b"all-done"


def windows(conn):
    return [conn.outbound_flow_control_window, conn.local_flow_control_window(1),
            conn.local_flow_control_window(3)]


def server(sock):
    conn = H2Connection(config=H2Configuration(client_side=False))
    conn.initiate_connection()
    sock.sendall(conn.data_to_send())
    opened, grants, rejected, samples = [], [], [], {}
    while True:
        for e in events(conn, sock):
            if isinstance(e, RequestReceived):
                opened.append(e.stream_id)
                conn.send_headers(e.stream_id, [(":status", "200")])
                if opened == [1, 3]:
                    assert windows(conn) == [65535, 32, 32]
                    conn.send_data(*TRANSFER[0])
                    samples["before"] = windows(conn)
            elif isinstance(e, RemoteSettingsChanged):
                change = e.changed_settings.get(INITIAL)
                if change and change.new_value == 10:
                    assert change.original_value == 32
                    samples["after"] = windows(conn)
                    rejected.append(refused_one_octet(conn, 1))
                    conn.send_data(*TRANSFER[1])
            elif isinstance(e, WindowUpdated):
                assert e.stream_id == 1
                grants.append(e.delta)
                samples[str(len(grants))] = windows(conn)
                if grants == [13] or grants == [13, 1]:
                    rejected.append(refused_one_octet(conn, 1))
                    conn.ping(NEG if len(grants) == 1 else ZERO)
                else:
                    assert grants == [13, 1, 1]
                    for sid, payload in TRANSFER[2:]:
                        conn.send_data(sid, payload, end_stream=True)
            elif isinstance(e, PingReceived):
                assert e.ping_data == DONE and grants == [13, 1, 1]
                print(json.dumps(dict(windows=samples, refused_at=rejected, grants=grants)), flush=True)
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
            if isinstance(e, DataReceived):
                assert (e.stream_id, e.data) == TRANSFER[len(seen)]
                seen.append([e.stream_id, e.flow_controlled_length])
                if len(seen) == 1:
                    conn.update_settings({INITIAL: 10})
                elif len(seen) == 2:
                    conn.increment_flow_control_window(13, stream_id=1)
                else:
                    assert barriers == [NEG, ZERO]
            elif isinstance(e, PingReceived):
                assert len(seen) == 2 and e.ping_data == (NEG, ZERO)[len(barriers)]
                barriers.append(e.ping_data)
                conn.increment_flow_control_window(1, stream_id=1)
            elif isinstance(e, StreamEnded):
                ended.append(e.stream_id)
                if ended == [1, 3]:
                    conn.ping(DONE)
            elif isinstance(e, PingAckReceived):
                assert e.ping_data == DONE and ended == [1, 3]
                print(json.dumps(dict(data=seen, ended=ended)))
                return
        sock.sendall(conn.data_to_send())
