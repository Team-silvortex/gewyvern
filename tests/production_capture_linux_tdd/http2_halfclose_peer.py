"""One POST: the response finishes while the upload is flow-controlled."""
import json

from h2.config import H2Configuration
from h2.connection import H2Connection
from h2.events import (DataReceived, PingAckReceived, PingReceived, RemoteSettingsChanged,
                       RequestReceived, ResponseReceived, StreamEnded, WindowUpdated)
from h2.settings import SettingCodes

INITIAL = SettingCodes.INITIAL_WINDOW_SIZE
UPLOAD = (b"private-h2-initial-value", b"x")
DOWNLOAD = (b"private-h2-a", b"private-h2-b")
BLOCKED, DONE = b"afterend", b"uploaded"


def server(sock):
    conn = H2Connection(config=H2Configuration(client_side=False))
    conn.initiate_connection()
    conn.update_settings({INITIAL: 32})
    sock.sendall(conn.data_to_send())
    received, windows = [], {}
    granted = False
    while True:
        for e in events(conn, sock):
            if isinstance(e, RequestReceived):
                assert e.stream_id == 1 and e.stream_ended is None
                conn.send_headers(1, [(":status", "200")])
            elif isinstance(e, DataReceived):
                assert e.stream_id == 1 and e.data == UPLOAD[len(received)]
                received.append(e.flow_controlled_length)
                if len(received) == 1:
                    conn.update_settings({INITIAL: 10})
                    windows["own_shrink"] = conn.local_flow_control_window(1)
                    conn.send_data(1, DOWNLOAD[0])
                    windows["after_first"] = conn.local_flow_control_window(1)
                else:
                    assert granted
            elif isinstance(e, RemoteSettingsChanged):
                change = e.changed_settings.get(INITIAL)
                if change and change.new_value == 24:
                    assert change.original_value == 16 and received == [24]
                    windows["peer_grow"] = conn.local_flow_control_window(1)
                    conn.send_data(1, DOWNLOAD[1], end_stream=True)
                    windows["response_ended"] = conn.local_flow_control_window(1)
            elif isinstance(e, PingReceived):
                assert e.ping_data == BLOCKED and "response_ended" in windows and not granted
                conn.increment_flow_control_window(15, stream_id=1)
                granted = True
            elif isinstance(e, StreamEnded):
                assert e.stream_id == 1 and received == [24, 1] and granted
                conn.ping(DONE)
            elif isinstance(e, PingAckReceived):
                assert e.ping_data == DONE
                print(json.dumps(dict(upload=received, download_windows=windows,
                                      final_connection=conn.outbound_flow_control_window)), flush=True)
                return
            elif isinstance(e, WindowUpdated):
                raise AssertionError("unexpected client WINDOW_UPDATE")
        sock.sendall(conn.data_to_send())


def client(sock):
    conn = H2Connection()
    conn.initiate_connection()
    conn.update_settings({INITIAL: 16})
    conn.send_headers(1, [(":method", "POST"), (":scheme", "http"),
                      (":authority", "localhost"), (":path", "/")], end_stream=False)
    sock.sendall(conn.data_to_send())
    received, refused, windows = [], [], {}
    response_ended = False
    while True:
        for e in events(conn, sock):
            if isinstance(e, ResponseReceived):
                assert e.stream_id == 1 and conn.local_flow_control_window(1) == 32
                conn.send_data(1, UPLOAD[0])
                windows["after_first"] = conn.local_flow_control_window(1)
            elif isinstance(e, RemoteSettingsChanged):
                change = e.changed_settings.get(INITIAL)
                if change and change.new_value == 10:
                    assert change.original_value == 32
                    refused.append(refused_one_octet(conn, 1))
            elif isinstance(e, DataReceived):
                assert e.stream_id == 1 and e.data == DOWNLOAD[len(received)]
                received.append(e.flow_controlled_length)
                if len(received) == 1:
                    assert refused == [-14]
                    conn.update_settings({INITIAL: 24})
            elif isinstance(e, StreamEnded):
                assert e.stream_id == 1 and received == [12, 12] and not response_ended
                response_ended = True
                refused.append(refused_one_octet(conn, 1))
                conn.ping(BLOCKED)
            elif isinstance(e, WindowUpdated):
                assert response_ended and (e.stream_id, e.delta) == (1, 15)
                windows["after_grant"] = conn.local_flow_control_window(1)
                conn.send_data(1, UPLOAD[1], end_stream=True)
            elif isinstance(e, PingReceived):
                assert e.ping_data == DONE and "after_grant" in windows
                sock.sendall(conn.data_to_send())
                print(json.dumps(dict(download=received, upload_refused_at=refused,
                                      upload_windows=windows, final_connection=conn.outbound_flow_control_window)))
                return
        sock.sendall(conn.data_to_send())
