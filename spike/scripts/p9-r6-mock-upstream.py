"""P9-R6 Windows CI mock upstream HTTP CONNECT proxy (test-only, loopback).

Usage: p9-r6-mock-upstream.py <listen_port> <fixture_port> <state_file> <log_file> <expected_basic_or_dash>

- Every accepted CONNECT is logged as:
    CONNECT <target> auth_present=<bool> auth_ok=<bool> allowed=<bool>
- allowed requires state_file content == "ok" and expected Basic auth matching.
- Allowed tunnels always dial 127.0.0.1:<fixture_port> regardless of the target
  host name (lets tests use fake non-loopback domains like kordwin-login.test).
- Denied tunnels receive HTTP 502 so WebView2 shows a load error (error page).
"""
import base64
import select
import socket
import sys
import threading
from pathlib import Path

listen_port = int(sys.argv[1])
fixture_port = int(sys.argv[2])
state_file = Path(sys.argv[3])
log_file = Path(sys.argv[4])
expected = sys.argv[5]
expected_header = "" if expected == "-" else "Basic " + base64.b64encode(expected.encode()).decode()
lock = threading.Lock()


def log(line: str) -> None:
    with lock:
        with log_file.open("a", encoding="utf-8") as f:
            f.write(line + "\n")


def handle(conn: socket.socket) -> None:
    try:
        conn.settimeout(8)
        data = b""
        while b"\r\n\r\n" not in data and len(data) < 16384:
            chunk = conn.recv(4096)
            if not chunk:
                return
            data += chunk
        head = data.split(b"\r\n\r\n", 1)[0].decode("iso-8859-1", "replace")
        lines = head.split("\r\n")
        if not lines:
            return
        parts = lines[0].split()
        if len(parts) < 2 or parts[0].upper() != "CONNECT":
            conn.sendall(b"HTTP/1.1 405 Method Not Allowed\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
            return
        target = parts[1]
        headers = {}
        for line in lines[1:]:
            if ":" in line:
                k, v = line.split(":", 1)
                headers[k.strip().lower()] = v.strip()
        auth = headers.get("proxy-authorization", "")
        auth_present = bool(auth)
        auth_ok = bool(expected_header) and auth == expected_header
        if not expected_header:
            auth_ok = True
        state = state_file.read_text(encoding="utf-8").strip() if state_file.exists() else "ok"
        allowed = auth_ok and state == "ok"
        log(f"CONNECT {target} auth_present={auth_present} auth_ok={auth_ok} allowed={allowed}")
        if not allowed:
            conn.sendall(b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n")
            return
        upstream = socket.create_connection(("127.0.0.1", fixture_port), timeout=5)
        conn.sendall(b"HTTP/1.1 200 Connection Established\r\n\r\n")
        conn.setblocking(False)
        upstream.setblocking(False)
        sockets = [conn, upstream]
        while True:
            r, _, _ = select.select(sockets, [], [], 10)
            if not r:
                break
            for s in r:
                other = upstream if s is conn else conn
                try:
                    buf = s.recv(65536)
                except BlockingIOError:
                    continue
                if not buf:
                    return
                other.sendall(buf)
    except Exception as exc:  # noqa: BLE001 - test server best effort
        log(f"ERROR {type(exc).__name__}")
    finally:
        try:
            conn.close()
        except Exception:
            pass


def main() -> None:
    srv = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    srv.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    srv.bind(("127.0.0.1", listen_port))
    srv.listen(64)
    while True:
        conn, _ = srv.accept()
        threading.Thread(target=handle, args=(conn,), daemon=True).start()


if __name__ == "__main__":
    main()
