"""Unprivileged hyper-h2 adapter for fixed, Rust-owned credit transcripts."""
from collections import deque
import json
import os

from h2.config import H2Configuration
from h2.connection import H2Connection
from h2.events import (DataReceived, PingAckReceived, PingReceived, RemoteSettingsChanged,
                       RequestReceived, ResponseReceived, SettingsAcknowledged, StreamEnded,
                       WindowUpdated)
from h2.exceptions import FlowControlError
from h2.settings import SettingCodes


def payload(body):
    if isinstance(body, str):
        return body.encode("ascii")
    pattern, n = body["pattern"].encode("ascii"), body["octets"]
    return (pattern * ((n + len(pattern) - 1) // len(pattern)))[:n]


def run_credit(sock, client_side):
    conn = H2Connection(config=H2Configuration(client_side=client_side))
    conn.initiate_connection()
    pending = deque()
    initial = SettingCodes.INITIAL_WINDOW_SIZE

    def take(cls):
        while not pending:
            sock.sendall(conn.data_to_send())
            for e in events(conn, sock):
                if isinstance(e, SettingsAcknowledged):
                    continue
                if isinstance(e, RemoteSettingsChanged) and initial not in e.changed_settings:
                    continue
                pending.append(e)
        e = pending.popleft()
        assert isinstance(e, cls), f"expected {cls.__name__}, got {e!r}"
        return e

    def balance(sid):
        return [conn.outbound_flow_control_window, conn.streams[sid].outbound_flow_control_window,
                conn.local_flow_control_window(sid)]

    attempts, frames, ended, acks = [], [], [], []
    opened, sizes, grants, windows = [], [], [], {}
    for step in json.loads(os.environ["GEWY_TEST_H2_CREDIT_STEPS"]):
        op, arg = step["op"], step.get("arg")
        if op == "settings":
            conn.update_settings({initial: arg})
        elif op == "wait_settings":
            change = take(RemoteSettingsChanged).changed_settings[initial]
            assert change.new_value == arg and (not sizes or change.original_value == sizes[-1])
            sizes.append(change.new_value)
        elif op == "open":
            sid, method = arg
            conn.send_headers(sid, [(":method", method), (":scheme", "http"),
                              (":authority", "localhost"), (":path", "/")], end_stream=(method == "GET"))
            opened.append(sid)
        elif op == "request":
            sid, method = arg
            e = take(RequestReceived)
            assert e.stream_id == sid and dict(e.headers)[b":method"] == method.encode("ascii")
            assert (e.stream_ended is not None) == (method == "GET")
            opened.append(e.stream_id)
        elif op == "headers":
            sid, length = arg
            headers = [(":status", "200")]
            if length is not None:
                headers.append(("content-length", str(length)))
            conn.send_headers(sid, headers)
        elif op == "response":
            e = take(ResponseReceived)
            assert e.stream_id == arg and (b":status", b"200") in e.headers
        elif op == "sample":
            assert arg not in windows
            windows[arg] = dict(connection=conn.outbound_flow_control_window,
                                streams=[conn.streams[s].outbound_flow_control_window for s in opened],
                                usable=[conn.local_flow_control_window(s) for s in opened])
        elif op == "send":
            sid, n, pad, end = arg
            before = balance(sid)
            try:
                conn.send_data(sid, payload(n), pad_length=pad, end_stream=end)
            except FlowControlError:
                assert balance(sid) == before, "refused DATA consumed credit"
                result = "refused"
            else:
                result = "sent"
            attempts.append([result, sid, before, conn.outbound_flow_control_window])
        elif op == "receive":
            sid, n = arg
            e = take(DataReceived)
            assert e.stream_id == sid and e.data == payload(n)
            frames.append([e.stream_id, len(e.data), e.flow_controlled_length, e.stream_ended is not None])
        elif op == "grant":
            sid, delta = arg
            conn.increment_flow_control_window(delta, stream_id=sid or None)
        elif op == "wait_grant":
            e = take(WindowUpdated)
            assert [e.stream_id, e.delta] == arg
            grants.append([e.stream_id, e.delta])
        elif op == "ping":
            conn.ping(arg.encode("ascii"))
        elif op in ("wait_ack", "wait_ping"):
            e = take(PingAckReceived if op == "wait_ack" else PingReceived)
            assert e.ping_data == arg.encode("ascii")
            if op == "wait_ack":
                acks.append(e.ping_data.decode("ascii"))
        elif op == "end":
            sid = take(StreamEnded).stream_id
            assert sid == arg
            ended.append(sid)
        else:
            raise ValueError(f"unknown credit step: {op}")
    assert not pending, f"unconsumed events: {pending!r}"
    sock.sendall(conn.data_to_send())
    print(json.dumps(dict(data=frames, ended=ended, acks=acks, attempts=attempts, sizes=sizes,
                          grants=grants, windows=windows,
                          final_connection=conn.outbound_flow_control_window)), flush=True)


def server(sock):
    run_credit(sock, False)


def client(sock):
    run_credit(sock, True)
