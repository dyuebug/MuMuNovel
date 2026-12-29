"""Serve one deterministic localhost HTTPS endpoint using public test fixtures.

The fixture key is for tests only. No certificate generation dependency is needed
at test execution time; the server uses only Python's standard library.
"""

from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
import ssl


class Handler(BaseHTTPRequestHandler):
    def handle_one_request(self):
        try:
            super().handle_one_request()
        except ConnectionResetError:
            # Windows 客户端拒绝测试证书时可能在首行送达前断开。
            if hasattr(self, "raw_requestline"):
                raise
            self.close_connection = True

    def do_GET(self):
        body = b'{"tls":true}'
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *_args):
        pass


fixtures = Path(__file__).resolve().parent / "fixtures" / "provider-tls"
server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
context.load_cert_chain(fixtures / "server.pem", fixtures / "server-key.pem")
server.socket = context.wrap_socket(server.socket, server_side=True)
print(server.server_address[1], flush=True)
server.serve_forever()
