"""Two h2c sessions on one listener, either overlapping or reusing one TCP tuple."""
from concurrent.futures import ThreadPoolExecutor
from contextlib import ExitStack
import os
import threading


class Gates:
    def __init__(self):
        self.both_uploaded = threading.Barrier(2)
        self.marked_sent = threading.Event()
        self.healthy_acked = threading.Event()


def server_record(sock, handler=serve, **options):
    sock.settimeout(5)
    return dict(client_endpoint=sock.getpeername(), server_endpoint=sock.getsockname(),
                **handler(sock, **options))


def client_record(sock, path, handler=request):
    cookie = sock.getsockopt(socket.SOL_SOCKET, int(os.environ["GEWY_TEST_SO_COOKIE"]), 8)
    return dict(path=path, cookie=str(int.from_bytes(cookie, sys.byteorder)),
                client_endpoint=sock.getsockname(), server_endpoint=sock.getpeername(),
                **handler(sock, path))


def reused_server(listener, abort_first=None):
    records = []
    for i in range(2):
        with listener.accept()[0] as sock:
            if i == 0 and abort_first is not None:
                records.append(server_record(sock, abort_first))
                continue  # Close with the abortive linger set by the handler.
            records.append(server_record(sock, identify=True))
            # The client must see the server FIN before closing and rebinding its port.
            sock.shutdown(socket.SHUT_WR)
            assert sock.recv(1) == b""
    return records


def reused_client(port, paths, abort_first=None):
    records, source_port = [], 0
    for i, path in enumerate(paths):
        with socket.socket() as sock:
            sock.settimeout(5)
            sock.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
            sock.bind(("127.0.0.1", source_port))
            sock.connect(("127.0.0.1", port))
            source_port = sock.getsockname()[1]
            if i == 0 and abort_first is not None:
                records.append(client_record(sock, path, abort_first))
                continue  # The handler must already have observed ECONNRESET.
            records.append(client_record(sock, path))
            assert sock.recv(1) == b""
    return records


def run_pair(argv):
    reuse = "reuse" in argv[1].split("-")
    abort = "abort" in argv[1].split("-")
    with ExitStack() as stack:
        if argv[1].endswith("-server"):
            listener = stack.enter_context(socket.socket())
            listener.bind(("127.0.0.1", 0))
            listener.listen(2)
            listener.settimeout(5)
            print(listener.getsockname()[1], flush=True)
            if reuse or abort:
                print(json.dumps(reused_server(listener, aborted_server if abort else None)), flush=True)
                return
            sockets = [stack.enter_context(listener.accept()[0]) for _ in range(2)]
            gates = Gates()
            def work(i):
                return server_record(sockets[i], gates=gates, identify=True)
        else:
            assert sys.stdin.buffer.readline() == b"go\n"
            if abort:
                cut = "/partial" if argv[1].startswith("partial-") else "/between"
                print(json.dumps(reused_client(int(argv[2]), [cut, "/healthy"], aborted_client)), flush=True)
                return
            paths = ["/gap", "/healthy"] if argv[1].startswith("first-") else ["/healthy", "/gap"]
            if reuse:
                print(json.dumps(reused_client(int(argv[2]), paths)), flush=True)
                return
            sockets = [stack.enter_context(socket.create_connection(("127.0.0.1", int(argv[2])), timeout=5))
                       for _ in paths]
            def work(i):
                return client_record(sockets[i], paths[i])
        with ThreadPoolExecutor(max_workers=2) as pool:
            print(json.dumps(list(pool.map(work, range(2)))), flush=True)
