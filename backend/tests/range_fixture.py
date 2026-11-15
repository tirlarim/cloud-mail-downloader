#!/usr/bin/env python3
"""Deterministic Range fixture. Never contacts the internet. Python is a test dependency only."""

import argparse
import hashlib
import http.server
import json
import re
import socket
import threading
import time

BLOCK = bytes(range(256)) * 1024


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--size", type=int, default=40 * 1024 * 1024)
    parser.add_argument("--port", type=int, default=0)
    parser.add_argument("--log")
    parser.add_argument("--delay", type=float, default=0.004)
    args = parser.parse_args()
    digest = hashlib.sha1()
    mailru = hashlib.sha1(b"mrCloud")
    for offset in range(0, args.size, len(BLOCK)):
        digest.update(BLOCK[: min(len(BLOCK), args.size - offset)])
        mailru.update(BLOCK[: min(len(BLOCK), args.size - offset)])
    mailru.update(str(args.size).encode())
    lock = threading.Lock()
    broken = set()

    class Handler(http.server.BaseHTTPRequestHandler):
        protocol_version = "HTTP/1.1"

        def handle(self):
            try:
                super().handle()
            except (ConnectionResetError, BrokenPipeError):
                pass  # Expected when a test pauses or kills the download process.

        def log_message(self, *unused):
            pass

        def do_GET(self):
            if self.path == "/metadata":
                data = json.dumps({"size": args.size, "sha1": digest.hexdigest()}).encode()
                self.send_response(200)
                self.send_header("Content-Length", str(len(data)))
                self.end_headers()
                self.wfile.write(data)
                return
            mode = self.path.split("?")[0].split("/")[-1]
            raw_range = self.headers.get("Range", "")
            if args.log:
                with lock, open(args.log, "a") as output:
                    output.write(json.dumps({"path": self.path, "range": raw_range}) + "\n")
            if mode == "expired":
                self.send_response(403)
                self.send_header("Content-Length", "0")
                self.end_headers()
                return
            match = re.fullmatch(r"bytes=(\d+)-(\d+)", raw_range)
            if raw_range and not match:
                self.send_response(400)
                self.send_header("Content-Length", "0")
                self.end_headers()
                return
            start, end = (int(match[1]), int(match[2])) if match else (0, args.size - 1)
            if start > end or end >= args.size:
                self.send_response(416)
                self.send_header("Content-Length", "0")
                self.end_headers()
                return
            self.send_response(206 if match else 200)
            self.send_header("Content-Length", str(end - start + 1))
            self.send_header("Accept-Ranges", "bytes")
            if match:
                self.send_header("Content-Range", f"bytes {start}-{end}/{args.size}")
            self.end_headers()
            should_break = False
            if mode == "disconnect":
                with lock:
                    if mode not in broken:
                        broken.add(mode)
                        should_break = True
            sent = 0
            try:
                for offset in range(start, end + 1, 65536):
                    length = min(65536, end - offset + 1)
                    block_offset = offset % len(BLOCK)
                    data = (BLOCK + BLOCK)[block_offset : block_offset + length]
                    if mode == "corrupt" and offset == start:
                        data = bytes([data[0] ^ 1]) + data[1:]
                    self.wfile.write(data)
                    self.wfile.flush()
                    sent += length
                    if should_break and sent >= 1024 * 1024:
                        self.connection.shutdown(socket.SHUT_RDWR)
                        self.connection.close()
                        return
                    time.sleep(args.delay)
            except (BrokenPipeError, ConnectionResetError, OSError):
                pass

    server = http.server.ThreadingHTTPServer(("127.0.0.1", args.port), Handler)
    server.daemon_threads = True
    print(
        json.dumps(
            {
                "url": f"http://127.0.0.1:{server.server_port}",
                "size": args.size,
                "sha1": digest.hexdigest(),
                "mailru": mailru.hexdigest().upper(),
            }
        ),
        flush=True,
    )
    server.serve_forever()


if __name__ == "__main__":
    main()
