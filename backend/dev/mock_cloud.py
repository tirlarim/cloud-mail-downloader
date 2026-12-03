#!/usr/bin/env python3
"""Local mock of the Mail.ru Cloud API for previewing the interface.

Serves file metadata, a download dispatcher and throttled file data on a
loopback port, then runs the development backend against it. Nothing contacts
the internet. Add links such as https://cloud.mail.ru/public/mock/noisy in the
interface; see PROFILES for the speed patterns. On exit, the downloaded mock
files and the mock queue are deleted unless --keep is given.
"""

import argparse
import hashlib
import http.server
import json
import math
import os
import random
import re
import shutil
import signal
import sqlite3
import subprocess
import sys
import threading
import time
from pathlib import Path
from urllib.parse import parse_qs, urlparse

MiB = 1024 * 1024
BLOCK = bytes(range(256)) * 1024
CHUNK = 32 * 1024


def jitter(name, elapsed, step, spread):
    """Repeatable noise in [1 - spread, 1 + spread] that changes every step seconds."""
    rng = random.Random(f"{name}:{int(elapsed / step)}")
    return 1 + spread * (2 * rng.random() - 1)


# Each profile returns the file's total transfer rate in bytes per second.
PROFILES = {
    "steady": lambda n, t: 6 * MiB * jitter(n, t, 0.5, 0.05),
    "noisy": lambda n, t: 4 * MiB * jitter(n, t, 0.25, 0.6),
    "bursty": lambda n, t: (10 * MiB if t % 5 < 3 else MiB // 2) * jitter(n, t, 0.5, 0.1),
    "wave": lambda n, t: (6.5 + 5.5 * math.sin(t * 2 * math.pi / 20)) * MiB,
    "slow": lambda n, t: 400 * 1024 * jitter(n, t, 0.5, 0.2),
    "stall": lambda n, t: 0 if t % 15 > 11 else 5 * MiB * jitter(n, t, 0.5, 0.1),
}
DEFAULT_SIZE_MIB = 1024


def parse_weblink(weblink):
    """mock/<profile>[-<MiB>][-<label>] -> (profile, size in bytes, file name)."""
    match = re.fullmatch(r"mock/([a-z]+)((?:-[A-Za-z0-9_]+)*)", weblink or "")
    if not match or match[1] not in PROFILES:
        return None
    tokens = [token for token in match[2].split("-") if token]
    sizes = [int(token) for token in tokens if token.isdigit()]
    size = (sizes[0] if sizes else DEFAULT_SIZE_MIB) * MiB
    return match[1], size, f"{match[1]}{match[2]}.bin"


hashes = {}
hash_lock = threading.Lock()


def mailru_hash(size):
    with hash_lock:
        if size not in hashes:
            digest = hashlib.sha1(b"mrCloud")
            full, tail = divmod(size, len(BLOCK))
            for _ in range(full):
                digest.update(BLOCK)
            digest.update(BLOCK[:tail])
            digest.update(str(size).encode())
            hashes[size] = digest.hexdigest().upper()
        return hashes[size]


class Pacer:
    """Shares one file's rate between all of its connections."""

    def __init__(self, name, profile):
        self.name = name
        self.profile = profile
        self.lock = threading.Lock()
        self.started = time.monotonic()
        self.ready = self.started

    def take(self, size):
        while True:
            with self.lock:
                now = time.monotonic()
                rate = self.profile(self.name, now - self.started)
                if rate > 0:
                    self.ready = max(self.ready, now) + size / rate
                    delay = self.ready - now
                    break
            time.sleep(0.1)
        time.sleep(delay)


pacers = {}
pacer_lock = threading.Lock()


def pacer(name, profile):
    with pacer_lock:
        if name not in pacers:
            pacers[name] = Pacer(name, PROFILES[profile])
        return pacers[name]


def serve(port):
    class Handler(http.server.BaseHTTPRequestHandler):
        protocol_version = "HTTP/1.1"

        def handle(self):
            try:
                super().handle()
            except (ConnectionResetError, BrokenPipeError):
                pass  # The backend paused or removed the download.

        def log_message(self, *unused):
            pass

        def send_json(self, body):
            data = json.dumps({"status": 200, "body": body}).encode()
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)

        def send_empty(self, status):
            self.send_response(status)
            self.send_header("Content-Length", "0")
            self.end_headers()

        def do_GET(self):
            url = urlparse(self.path)
            if url.path == "/api/v2/folder":
                weblink = parse_qs(url.query).get("weblink", [""])[0]
                parsed = parse_weblink(weblink)
                if not parsed:
                    return self.send_empty(404)
                _, size, name = parsed
                return self.send_json(
                    {
                        "kind": "file",
                        "weblink": weblink,
                        "name": name,
                        "size": size,
                        "hash": mailru_hash(size),
                    }
                )
            if url.path == "/api/v2/dispatcher":
                return self.send_json(
                    {"weblink_get": [{"url": f"http://127.0.0.1:{port}/get"}]}
                )
            if url.path.startswith("/get/"):
                return self.send_file(url.path.removeprefix("/get/"))
            self.send_empty(404)

        def send_file(self, weblink):
            parsed = parse_weblink(weblink)
            if not parsed:
                return self.send_empty(404)
            profile, size, _ = parsed
            raw_range = self.headers.get("Range", "")
            match = re.fullmatch(r"bytes=(\d+)-(\d*)", raw_range)
            if raw_range and not match:
                return self.send_empty(400)
            start = int(match[1]) if match else 0
            end = int(match[2]) if match and match[2] else size - 1
            if start > end or end >= size:
                return self.send_empty(416)
            self.send_response(206 if match else 200)
            self.send_header("Content-Length", str(end - start + 1))
            self.send_header("Accept-Ranges", "bytes")
            if match:
                self.send_header("Content-Range", f"bytes {start}-{end}/{size}")
            self.end_headers()
            limit = pacer(weblink, profile)
            try:
                for offset in range(start, end + 1, CHUNK):
                    length = min(CHUNK, end - offset + 1)
                    limit.take(length)
                    block_offset = offset % len(BLOCK)
                    self.wfile.write((BLOCK + BLOCK)[block_offset : block_offset + length])
            except (BrokenPipeError, ConnectionResetError, OSError):
                pass

    server = http.server.ThreadingHTTPServer(("127.0.0.1", port), Handler)
    server.daemon_threads = True
    return server


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--port", type=int, default=3041, help="mock API port")
    parser.add_argument(
        "--api-only",
        action="store_true",
        help="serve the mock API without starting the backend",
    )
    parser.add_argument(
        "--keep",
        action="store_true",
        help="keep downloaded mock files and the mock queue on exit",
    )
    args = parser.parse_args()
    server = serve(args.port)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    root = f"http://127.0.0.1:{args.port}/api/v2"
    print(f"Mock Mail.ru API: {root}")
    print("Links (optional size in MiB and label, e.g. mock/noisy-256-a):")
    for profile in PROFILES:
        print(f"  https://cloud.mail.ru/public/mock/{profile}")
    sys.stdout.flush()
    if args.api_only:
        try:
            threading.Event().wait()
        except KeyboardInterrupt:
            return
    backend = Path(__file__).resolve().parent.parent
    data = backend / os.environ.get("CLOUDMAIL_DATA_DIR", "data-mock")
    env = {**os.environ, "CLOUDMAIL_MOCK_API": root, "CLOUDMAIL_DATA_DIR": str(data)}
    child = subprocess.Popen(["cargo", "run", "--locked"], cwd=backend, env=env)
    # Stop the backend gracefully on SIGTERM too, then clean up as after Ctrl+C.
    signal.signal(signal.SIGTERM, lambda *unused: child.terminate())
    try:
        status = child.wait()
    except KeyboardInterrupt:
        # The terminal sends Ctrl+C to the backend too; let it stop cleanly.
        status = child.wait()
    if not args.keep:
        clean_up(data, remove_queue="CLOUDMAIL_DATA_DIR" not in os.environ)
    sys.exit(status)


def clean_up(data, remove_queue):
    """Delete what mock downloads wrote; anything not created by the service stays."""
    queue = data / "jobs.sqlite"
    if queue.is_file():
        with sqlite3.connect(queue) as db:
            jobs = [json.loads(row[0]) for row in db.execute("SELECT data FROM jobs")]
        for job in jobs:
            if not job.get("publicId", "").startswith("mock/"):
                continue
            target = Path(job["savePath"])
            staging = Path(f"{target}.download")
            try:
                owner = json.loads((staging / "identity.json").read_text())["id"]
            except (OSError, ValueError, KeyError):
                owner = None
            if owner == job["id"] and staging.is_dir() and not staging.is_symlink():
                shutil.rmtree(staging)
                print(f"Removed {staging}")
            # The service publishes only verified files and never replaces one.
            if (
                job.get("status") == "completed"
                and target.is_file()
                and not target.is_symlink()
                and target.stat().st_size == job["totalBytes"]
            ):
                target.unlink()
                print(f"Removed {target}")
    if remove_queue and data.is_dir():
        shutil.rmtree(data)
        print(f"Removed {data}")


if __name__ == "__main__":
    main()
