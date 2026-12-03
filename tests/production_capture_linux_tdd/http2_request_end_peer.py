"""Finish the request while the same stream has no response credit."""
import json

from h2.config import H2Configuration
from h2.connection import H2Connection
from h2.events import (DataReceived, PingAckReceived, PingReceived, RequestReceived,
                       ResponseReceived, StreamEnded, WindowUpdated)
from h2.settings import SettingCodes

UPLOAD = (b"private-h2-first", b"final")
DOWNLOAD = (b"private-h2-chunk", b"resumed")
BLOCKED, DONE = b"blocked!", b"received"


def server(sock):
    conn = H2Connection(config=H2Configuration(client_side=False))
    conn.initiate_connection()
    sock.sendall(conn.data_to_send())
    received, refused, connection = [], [], []
    grant = None
    while True:
        for e in events(conn, sock):
            if isinstance(e, RequestReceived):
                assert e.stream_id == 1 and e.stream_ended is None
                assert conn.local_flow_control_window(1) == len(DOWNLOAD[0])
                conn.send_headers(1, [(":status", "200")])
                conn.send_data(1, DOWNLOAD[0])
                refused.append(refused_one_octet(conn, 1))
                connection.append(conn.outbound_flow_control_window)
            elif isinstance(e, DataReceived):
                assert e.stream_id == 1 and e.data == UPLOAD[len(received)]
                received.append(e.flow_controlled_length)
            elif isinstance(e, StreamEnded):
                assert e.stream_id == 1 and received == [16, 5] and refused == [0]
                refused.append(refused_one_octet(conn, 1))
                connection.append(conn.outbound_flow_control_window)
                conn.ping(BLOCKED)
            elif isinstance(e, WindowUpdated):
                assert refused == [0, 0] and grant is None
                assert (e.stream_id, e.delta) == (1, len(DOWNLOAD[1]))
                grant = conn.local_flow_control_window(1)
                conn.send_data(1, DOWNLOAD[1], end_stream=True)
            elif isinstance(e, PingReceived):
                assert e.ping_data == DONE and grant == len(DOWNLOAD[1])
                sock.sendall(conn.data_to_send())
                print(json.dumps(dict(upload=received, refused=refused, connection=connection,
                                      grant=grant, final_connection=conn.outbound_flow_control_window)),
                      flush=True)
                return
        sock.sendall(conn.data_to_send())


def client(sock):
    conn = H2Connection()
    conn.initiate_connection()
    conn.update_settings({SettingCodes.INITIAL_WINDOW_SIZE: len(DOWNLOAD[0])})
    conn.send_headers(1, [(":method", "POST"), (":scheme", "http"),
                      (":authority", "localhost"), (":path", "/")], end_stream=False)
    sock.sendall(conn.data_to_send())
    received = []
    granted = saw_response = False
    while True:
        for e in events(conn, sock):
            if isinstance(e, ResponseReceived):
                assert e.stream_id == 1 and (b":status", b"200") in e.headers
                saw_response = True
            elif isinstance(e, DataReceived):
                assert saw_response and e.stream_id == 1 and e.data == DOWNLOAD[len(received)]
                received.append(e.flow_controlled_length)
                if len(received) == 1:
                    conn.send_data(1, UPLOAD[0])
                    conn.send_data(1, UPLOAD[1], end_stream=True)
                else:
                    assert granted
            elif isinstance(e, PingReceived):
                # The server sends this only after refusing a write in half-closed (remote).
                assert e.ping_data == BLOCKED and received == [16] and not granted
                conn.increment_flow_control_window(len(DOWNLOAD[1]), stream_id=1)
                granted = True
            elif isinstance(e, StreamEnded):
                assert e.stream_id == 1 and granted and received == [16, 7]
                conn.ping(DONE)
            elif isinstance(e, PingAckReceived):
                assert e.ping_data == DONE
                print(json.dumps(dict(download=received, final_connection=conn.outbound_flow_control_window)))
                return
        sock.sendall(conn.data_to_send())
