"""A maximum-padded empty DATA is one byte short of connection, not stream, credit."""
import json

from h2.config import H2Configuration
from h2.connection import H2Connection
from h2.events import (DataReceived, PingAckReceived, PingReceived, RequestReceived,
                       ResponseReceived, StreamEnded, WindowUpdated)
from h2.settings import SettingCodes

BLOCK = (b"private-h2-drain|" * 1024)[:16384]
DRAIN = (BLOCK, BLOCK, BLOCK, BLOCK[:16128])
STREAM, CONNECTION, DONE = b"stream17", b"connplus", b"finished"


def balance(conn):
    return [conn.outbound_flow_control_window, conn.streams[1].outbound_flow_control_window,
            conn.local_flow_control_window(1)]


def finish(conn):
    conn.send_data(1, b"", pad_length=255, end_stream=True)


def refused_finish(conn):
    before = balance(conn)
    try:
        finish(conn)
    except FlowControlError:
        assert balance(conn) == before
        return before
    raise AssertionError("sent 256 flow-controlled bytes with insufficient connection credit")


def server(sock):
    conn = H2Connection(config=H2Configuration(client_side=False))
    conn.initiate_connection()
    sock.sendall(conn.data_to_send())
    refused, granted = [], None
    while True:
        for e in events(conn, sock):
            if isinstance(e, RequestReceived):
                assert e.stream_id == 1 and balance(conn) == [65535, 70000, 65535]
                conn.send_headers(1, [(":status", "200"), ("content-length", "65280")])
                for chunk in DRAIN:
                    conn.send_data(1, chunk)
                refused.append(refused_finish(conn))
                conn.ping(STREAM)
            elif isinstance(e, WindowUpdated):
                if e.stream_id == 1:
                    assert e.delta == 17 and len(refused) == 1
                    refused.append(refused_finish(conn))
                    conn.ping(CONNECTION)
                else:
                    assert (e.stream_id, e.delta) == (0, 1) and len(refused) == 2 and granted is None
                    granted = balance(conn)
                    finish(conn)
            elif isinstance(e, PingReceived):
                assert e.ping_data == DONE and granted is not None
                sock.sendall(conn.data_to_send())
                print(json.dumps(dict(refused=refused, granted=granted,
                                      final_connection=conn.outbound_flow_control_window)), flush=True)
                return
        sock.sendall(conn.data_to_send())


def client(sock):
    conn = H2Connection()
    conn.initiate_connection()
    conn.update_settings({SettingCodes.INITIAL_WINDOW_SIZE: 70000})
    open_get(conn, 1)
    sock.sendall(conn.data_to_send())
    frames, ended, barriers = [], [], []
    saw_headers = False
    while True:
        for e in events(conn, sock):
            if isinstance(e, ResponseReceived):
                assert e.stream_id == 1 and (b":status", b"200") in e.headers
                saw_headers = True
            elif isinstance(e, DataReceived):
                assert saw_headers and e.stream_id == 1 and e.data == (DRAIN + (b"",))[len(frames)]
                if len(frames) == len(DRAIN):
                    assert barriers == [STREAM, CONNECTION]
                frames.append([len(e.data), e.flow_controlled_length, e.stream_ended is not None])
            elif isinstance(e, PingReceived):
                assert e.ping_data == (STREAM, CONNECTION)[len(barriers)] and len(frames) == len(DRAIN)
                barriers.append(e.ping_data)
                if e.ping_data == STREAM:
                    conn.increment_flow_control_window(17, stream_id=1)
                else:
                    conn.increment_flow_control_window(1)
            elif isinstance(e, StreamEnded):
                assert e.stream_id == 1 and len(frames) == 5 and not ended
                ended.append(e.stream_id)
                conn.ping(DONE)
            elif isinstance(e, PingAckReceived):
                assert e.ping_data == DONE and ended == [1]
                print(json.dumps(dict(data=frames, ended=ended, post_end_ping_ack=True)))
                return
        sock.sendall(conn.data_to_send())
