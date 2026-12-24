"""P9-R4 Windows CI login-helper fixture server (test-only, loopback).

Scenarios:
  /stale.html   -> sets only SAPISID (no SID/HSID): must never be saved
  /cancel.html  -> ordinary page, no auth cookies: user/test cancel path
  /success.html -> waits ~0.9s then sets fresh SAPISID + SID + HSID: complete auth
"""
import http.server
import sys
import time

PAGE = b"<!doctype html><html><head><meta charset='utf-8'><title>Kordwin Login Fixture</title></head><body>fixture</body></html>"


class Handler(http.server.BaseHTTPRequestHandler):
    def log_message(self, fmt, *args):
        pass

    def _send(self, cookies, delay=0.0):
        if delay:
            time.sleep(delay)
        self.send_response(200)
        self.send_header("Content-Type", "text/html; charset=utf-8")
        self.send_header("Cache-Control", "no-store")
        for c in cookies:
            self.send_header("Set-Cookie", c)
        self.send_header("Content-Length", str(len(PAGE)))
        self.end_headers()
        self.wfile.write(PAGE)

    def do_GET(self):
        path = self.path.split("?", 1)[0]
        if path == "/stale.html":
            self._send(["SAPISID=stale_only_value; Path=/; Max-Age=3600"])
        elif path == "/cancel.html":
            self._send([])
        elif path == "/success.html":
            self._send(
                [
                    "SAPISID=fresh_fixture_sapisid; Path=/; Max-Age=3600",
                    "SID=fresh_fixture_sid; Path=/; Max-Age=3600",
                    "HSID=fresh_fixture_hsid; Path=/; Max-Age=3600",
                ],
                delay=0.9,
            )
        else:
            self._send([])


if __name__ == "__main__":
    port = int(sys.argv[1])
    http.server.ThreadingHTTPServer(("127.0.0.1", port), Handler).serve_forever()
