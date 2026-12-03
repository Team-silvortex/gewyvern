"""Mark exactly the first response DATA write; TCP still delivers both in order."""
import json

from h2.config import H2Configuration
from h2.connection import H2Connection
from h2.events import DataReceived, PingAckReceived, PingReceived, RequestReceived, ResponseReceived, StreamEnded

UPLOAD, FIRST, LAST = b"private-h2-up", b"private-h2-first", b"private-h2-b"
DONE = b"received"


def parts(path):
    assert path in ("/", "/gap", "/healthy")
    suffix = b"/ok" if path == "/healthy" else b""
    return UPLOAD + suffix, FIRST + suffix, LAST + suffix


def serve(sock, gates=None, *, identify=False):
    sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
    conn = H2Connection(config=H2Configuration(client_side=False))
    conn.initiate_connection()
    sock.sendall(conn.data_to_send())
    upload, lengths = [], []
    while True:
        for e in events(conn, sock):
            if isinstance(e, RequestReceived):
                assert e.stream_id == 1 and e.stream_ended is None
                path = dict(e.headers)[b":path"].decode("ascii")
                body, first, last = parts(path)
                marked = path != "/healthy"
                conn.send_headers(1, [(":status", "200"), ("content-length", str(len(first) + len(last)))])
            elif isinstance(e, DataReceived):
                assert e.stream_id == 1 and e.data == body
                upload.append(e.flow_controlled_length)
            elif isinstance(e, StreamEnded):
                assert e.stream_id == 1 and upload == [len(body)] and not lengths
                if gates:
                    gates.both_uploaded.wait(timeout=5)
                    if not marked:
                        assert gates.marked_sent.wait(5)
                sock.sendall(conn.data_to_send())
                for chunk, tos, end in [(first, 0x28 if marked else 0, False), (last, 0, True)]:
                    conn.send_data(1, chunk, end_stream=end)
                    wire = conn.data_to_send()
                    assert len(wire) == 9 + len(chunk)
                    sock.setsockopt(socket.IPPROTO_IP, socket.IP_TOS, tos)
                    sock.sendall(wire)
                    lengths.append(len(wire))
                if gates and marked:
                    gates.marked_sent.set()
            elif isinstance(e, PingReceived):
                assert e.ping_data == DONE and len(lengths) == 2
                if gates and marked:
                    assert gates.healthy_acked.wait(5)
                sock.sendall(conn.data_to_send())
                if gates and not marked:
                    gates.healthy_acked.set()
                result = dict(upload=upload, data_wire_octets=lengths)
                if identify:
                    result["path"] = path
                return result
        sock.sendall(conn.data_to_send())


def request(sock, path):
    body, first, last = parts(path)
    conn = H2Connection()
    conn.initiate_connection()
    conn.send_headers(1, [(":method", "POST"), (":scheme", "http"),
                          (":authority", "localhost"), (":path", path)])
    sock.sendall(conn.data_to_send())
    data, ended = [], []
    while True:
        for e in events(conn, sock):
            if isinstance(e, ResponseReceived):
                assert e.stream_id == 1 and (b":status", b"200") in e.headers
                conn.send_data(1, body, end_stream=True)
            elif isinstance(e, DataReceived):
                assert e.stream_id == 1 and e.data == (first, last)[len(data)]
                data.append([e.flow_controlled_length, e.stream_ended is not None])
            elif isinstance(e, StreamEnded):
                assert e.stream_id == 1 and not ended and len(data) == 2
                ended.append(1)
                conn.ping(DONE)
            elif isinstance(e, PingAckReceived):
                assert e.ping_data == DONE and ended == [1]
                return dict(data=data, ended=ended, post_end_ping_ack=True)
        sock.sendall(conn.data_to_send())


def server(sock):
    print(json.dumps(serve(sock)), flush=True)


def client(sock):
    print(json.dumps(request(sock, "/")))
