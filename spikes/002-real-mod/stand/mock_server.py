#!/usr/bin/env python3
"""Mock auth-server для спайка 002: принимает POST /api/server/telemetry,
пишет каждое тело одной строкой в telemetry.log (JSONL), отвечает 200.
GET /api/server/customization?players=... → пустой JSON {} (мод A опрашивает).
"""
import json
import sys
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

LOG_PATH = sys.argv[2] if len(sys.argv) > 2 else "telemetry.log"


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def _log(self, kind: str, body: str):
        line = json.dumps({"ts": time.time(), "kind": kind, "body": body})
        with open(LOG_PATH, "a") as f:
            f.write(line + "\n")

    def do_POST(self):
        length = int(self.headers.get("Content-Length", 0))
        body = self.rfile.read(length).decode("utf-8", "replace") if length else ""
        self._log(self.path, body)
        payload = b"{}"
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(payload)))
        self.end_headers()
        self.wfile.write(payload)

    def do_GET(self):
        self._log(self.path, "")
        payload = b"{}"
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(payload)))
        self.end_headers()
        self.wfile.write(payload)

    def log_message(self, fmt, *args):  # тишина в консоль
        pass


if __name__ == "__main__":
    port = int(sys.argv[1]) if len(sys.argv) > 1 else 18099
    server = ThreadingHTTPServer(("127.0.0.1", port), Handler)
    print(f"mock listening on 127.0.0.1:{port}, log={LOG_PATH}", flush=True)
    server.serve_forever()
