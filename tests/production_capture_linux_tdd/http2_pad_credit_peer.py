"""Empty response DATA still pays for the pad-length field and padding."""
import json

from h2.config import H2Configuration
from h2.connection import H2Connection
from h2.events import (DataReceived, PingAckReceived, PingReceived, RequestReceived,
                       ResponseReceived, StreamEnded, WindowUpdated)
from h2.settings import SettingCodes

SHORT, LAST, DONE = b"shortone", b"lastbyte", b"finished"


def send_empty(conn, pad):
    conn.send_data(1, b"", pad_length=pad, end_stream=(pad == 255))


def try_short(conn, pad):
    balance = conn.local_flow_control_window(1)
    try:
        send_empty(conn, pad)
    except FlowControlError:
        return [pad, balance, conn.outbound_flow_control_window]
    raise AssertionError(f"sent pad length {pad} with only {balance} bytes of credit")


def server(sock):
    conn = H2Connection(config=H2Configuration(client_side=False))
    conn.initiate_connection()
    sock.sendall(conn.data_to_send())
    refused, grants, sent = [], [], []
    while True:
        for e in events(conn, sock):
            if isinstance(e, RequestReceived):
                assert e.stream_id == 1 and conn.local_flow_control_window(1) == 0
                conn.send_headers(1, [(":status", "200"), ("content-length", "0")])
                refused.append(try_short(conn, 0))
                conn.ping(SHORT)
            elif isinstance(e, WindowUpdated):
                assert e.stream_id == 1
                grants.append(e.delta)
                balance = conn.local_flow_control_window(1)
                if grants == [1]:
                    send_empty(conn, 0)
                    sent.append([0, balance, conn.outbound_flow_control_window])
                elif grants == [1, 255]:
                    refused.append(try_short(conn, 255))
                    conn.ping(LAST)
                else:
                    assert grants == [1, 255, 1]
                    send_empty(conn, 255)
                    sent.append([255, balance, conn.outbound_flow_control_window])
            elif isinstance(e, PingReceived):
                assert e.ping_data == DONE and len(sent) == 2
                sock.sendall(conn.data_to_send())
                print(json.dumps(dict(refused=refused, sent=sent, grants=grants)), flush=True)
                return
        sock.sendall(conn.data_to_send())


def client(sock):
    conn = H2Connection()
    conn.initiate_connection()
    conn.update_settings({SettingCodes.INITIAL_WINDOW_SIZE: 0})
    open_get(conn, 1)
    sock.sendall(conn.data_to_send())
    frames, ended, barriers = [], [], []
    saw_headers = False
    while True:
        for e in events(conn, sock):
            if isinstance(e, ResponseReceived):
                assert e.stream_id == 1 and (b":status", b"200") in e.headers
                saw_headers = True
            elif isinstance(e, PingReceived):
                assert saw_headers and e.ping_data == (SHORT, LAST)[len(barriers)]
                assert len(frames) == len(barriers)
                barriers.append(e.ping_data)
                conn.increment_flow_control_window(1, stream_id=1)
            elif isinstance(e, DataReceived):
                assert e.stream_id == 1 and e.data == b"" and len(barriers) == len(frames) + 1
                frames.append([len(e.data), e.flow_controlled_length, e.stream_ended is not None])
                if len(frames) == 1:
                    conn.increment_flow_control_window(255, stream_id=1)
            elif isinstance(e, StreamEnded):
                assert e.stream_id == 1 and len(frames) == 2 and not ended
                ended.append(e.stream_id)
                conn.ping(DONE)
            elif isinstance(e, PingAckReceived) and e.ping_data == DONE:
                assert ended == [1]
                print(json.dumps(dict(data=frames, ended=ended, post_end_ping_ack=True)))
                return
        sock.sendall(conn.data_to_send())
