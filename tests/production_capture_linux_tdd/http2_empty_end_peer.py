"""One unpadded empty DATA ends a response with no remaining stream credit."""
import json

from h2.config import H2Configuration
from h2.connection import H2Connection
from h2.events import (DataReceived, PingAckReceived, PingReceived, RequestReceived,
                       ResponseReceived, StreamEnded, WindowUpdated)
from h2.settings import SettingCodes

BODY = b"private-h2-chunk"
DRAINED, FINISHED = b"consumed", b"finished"


def server(sock):
    conn = H2Connection(config=H2Configuration(client_side=False))
    conn.initiate_connection()
    sock.sendall(conn.data_to_send())
    refused = None
    credit = []
    while True:
        for e in events(conn, sock):
            if isinstance(e, RequestReceived):
                assert e.stream_id == 1 and conn.local_flow_control_window(1) == len(BODY)
                conn.send_headers(1, [(":status", "200")])
                conn.send_data(1, BODY)
            elif isinstance(e, PingReceived):
                if e.ping_data == DRAINED:
                    assert refused is None
                    refused = refused_one_octet(conn, 1)
                    assert refused == 0
                    credit.append(conn.outbound_flow_control_window)
                    conn.send_data(1, b"", end_stream=True)
                    credit.append(conn.outbound_flow_control_window)
                else:
                    assert e.ping_data == FINISHED and refused == 0
                    sock.sendall(conn.data_to_send())
                    print(json.dumps(dict(refused_at=refused, connection_credit=credit)), flush=True)
                    return
            elif isinstance(e, WindowUpdated):
                raise AssertionError("unexpected grant before empty DATA")
        sock.sendall(conn.data_to_send())


def client(sock):
    conn = H2Connection()
    conn.initiate_connection()
    conn.update_settings({SettingCodes.INITIAL_WINDOW_SIZE: len(BODY)})
    open_get(conn, 1)
    sock.sendall(conn.data_to_send())
    frames, ended = [], []
    saw_headers = False
    while True:
        for e in events(conn, sock):
            if isinstance(e, ResponseReceived):
                assert e.stream_id == 1 and (b":status", b"200") in e.headers
                saw_headers = True
            elif isinstance(e, DataReceived):
                assert saw_headers and e.stream_id == 1
                assert e.data == (BODY, b"")[len(frames)]
                frames.append([len(e.data), e.flow_controlled_length, e.stream_ended is not None])
                if len(frames) == 1:
                    conn.ping(DRAINED)
            elif isinstance(e, StreamEnded):
                assert e.stream_id == 1 and len(frames) == 2 and not ended
                ended.append(e.stream_id)
                conn.ping(FINISHED)
            elif isinstance(e, PingAckReceived) and e.ping_data == FINISHED:
                assert ended == [1]
                print(json.dumps(dict(data=frames, ended=ended, post_end_ping_ack=True)))
                return
        sock.sendall(conn.data_to_send())
