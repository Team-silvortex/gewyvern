"""Abort our own accepted TCP socket only after the receiver confirms the cut point."""
import errno
import struct

BODY_SEEN, CUT_SEEN = b"bodyseen", b"cut-seen"
PREFIX = 9 + 3  # Full DATA header and only three bytes of its declared payload.


def read_exact(sock, length):
    data = bytearray()
    while len(data) < length:
        chunk = sock.recv(length - len(data))
        assert chunk, "unexpected EOF before reset"
        data.extend(chunk)
    return bytes(data)


def aborted_server(sock):
    conn = H2Connection(config=H2Configuration(client_side=False))
    conn.initiate_connection()
    sock.sendall(conn.data_to_send())
    upload, prefix = [], None
    while True:
        for e in events(conn, sock):
            if isinstance(e, RequestReceived):
                assert e.stream_id == 1 and e.stream_ended is None
                path = dict(e.headers)[b":path"].decode("ascii")
                assert path in ("/partial", "/between")
                conn.send_headers(1, [(":status", "200"), ("content-length", str(len(FIRST) + len(LAST)))])
            elif isinstance(e, DataReceived):
                assert e.stream_id == 1 and e.data == UPLOAD
                upload.append(e.flow_controlled_length)
            elif isinstance(e, StreamEnded):
                assert e.stream_id == 1 and upload == [len(UPLOAD)]
                conn.send_data(1, FIRST)
            elif isinstance(e, PingReceived):
                if e.ping_data == BODY_SEEN:
                    assert prefix is None
                    sock.sendall(conn.data_to_send())  # Flush the PING ACK before the cut.
                    prefix = 0
                    if path == "/partial":
                        conn.send_data(1, LAST, end_stream=True)
                        wire = conn.data_to_send()
                        assert len(wire) == 9 + len(LAST)
                        prefix = PREFIX
                        sock.sendall(wire[:prefix])
                else:
                    assert e.ping_data == CUT_SEEN and prefix is not None
                    sock.setsockopt(socket.SOL_SOCKET, socket.SO_LINGER, struct.pack("ii", 1, 0))
                    return dict(path=path, upload=upload, final_wire_prefix=prefix)
        sock.sendall(conn.data_to_send())


def aborted_client(sock, path):
    conn = H2Connection()
    conn.initiate_connection()
    conn.send_headers(1, [(":method", "POST"), (":scheme", "http"),
                          (":authority", "localhost"), (":path", path)])
    sock.sendall(conn.data_to_send())
    data = []
    while not data:
        for e in events(conn, sock):
            assert not isinstance(e, StreamEnded)
            if isinstance(e, ResponseReceived):
                assert e.stream_id == 1 and (b"content-length", str(len(FIRST) + len(LAST)).encode()) in e.headers
                conn.send_data(1, UPLOAD, end_stream=True)
            elif isinstance(e, DataReceived):
                assert e.stream_id == 1 and e.data == FIRST and e.stream_ended is None
                data.append([e.flow_controlled_length, False])
                conn.ping(BODY_SEEN)
        sock.sendall(conn.data_to_send())
    ack, = conn.receive_data(read_exact(sock, 17))
    assert isinstance(ack, PingAckReceived) and ack.ping_data == BODY_SEEN
    prefix = read_exact(sock, PREFIX) if path == "/partial" else b""
    if prefix:
        assert int.from_bytes(prefix[:3], "big") == len(LAST)
        assert prefix[3:9] == bytes([0, 1, 0, 0, 0, 1]) and prefix[9:] == LAST[:3]
        assert not conn.receive_data(prefix)
    conn.ping(CUT_SEEN)
    sock.sendall(conn.data_to_send())
    try:
        sock.recv(1)
    except ConnectionResetError as exc:
        assert exc.errno == errno.ECONNRESET
        return dict(data=data, ended=[], final_wire_prefix=len(prefix), transport="ECONNRESET")
    raise AssertionError("expected TCP reset, not data or graceful EOF")
