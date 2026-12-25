"""Owned Settings-pair fixture: no production responses or request logging."""
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path


class FixtureHandler(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_GET(self):
        # Settings uses local preferences; the background home feed can
        # report unavailable. Never proxy, redirect or reflect a request.
        payload = b'{"error":"fixture offline"}'
        self.send_response(503)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(payload)))
        self.end_headers()
        self.wfile.write(payload)


class FixtureServer(ThreadingHTTPServer):
    def handle_error(self, *_):
        # A cancelled background request is expected; never print request data.
        pass


if __name__ == "__main__":
    with FixtureServer(("127.0.0.1", 0), FixtureHandler) as server:
        with Path("settings-pair-port.tmp").open("x", encoding="ascii") as ready:
            ready.write(str(server.server_port))
        Path("settings-pair-port.tmp").replace("settings-pair-port")
        server.serve_forever()
