#!/usr/bin/env python3
"""Local forwarder: stellar CLI -> 127.0.0.1:18000 -> soroban-testnet RPC.
Needed because the stellar CLI cannot use the VM egress proxy directly;
curl can, so each request is relayed through a curl subprocess."""
import subprocess
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

TARGET = "https://soroban-testnet.stellar.org"
UA = ("Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 "
      "(KHTML, like Gecko) Chrome/131.0 Safari/537.36")


class H(BaseHTTPRequestHandler):
    def do_POST(self):
        body = self.rfile.read(int(self.headers.get("Content-Length", 0)))
        data, status = b'{"jsonrpc":"2.0","id":null,"error":"forwarder upstream failed"}', 502
        for attempt in range(4):
            p = subprocess.run(
                ["curl", "-s", "--max-time", "60", "-X", "POST", TARGET,
                 "-H", "Content-Type: application/json", "-A", UA,
                 "--data-binary", "@-"],
                input=body, capture_output=True)
            if p.returncode == 0 and p.stdout.strip():
                data, status = p.stdout, 200
                break
            print("curl err", attempt, p.returncode, p.stderr[:200], flush=True)
            time.sleep(1 + attempt)
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def log_message(self, *a):
        pass


ThreadingHTTPServer(("127.0.0.1", 18000), H).serve_forever()
