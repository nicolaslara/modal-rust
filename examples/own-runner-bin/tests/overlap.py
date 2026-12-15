"""Run two callers through each adapter with the real example runner."""
import base64
import json
import os
from pathlib import Path
import runpy
import subprocess
import sys
import threading
from concurrent.futures import ThreadPoolExecutor

os.environ.update(
    MODAL_RUST_RUN_CONFIG_JSON_B64=base64.b64encode(b'{"package":"own-runner-bin"}').decode(),
    MODAL_RUST_SERVE="1",
    MODAL_RUST_SNAPSHOT_PRIME="0",
)
ROOT = Path(__file__).resolve().parents[3]


class ObservedLock:
    """Let the test resume A as soon as B attempts to enter the exchange."""

    def __init__(self, lock):
        self.lock = lock
        self.contended = threading.Event()

    def __enter__(self):
        if not self.lock.acquire(False):
            self.contended.set()
            assert self.lock.acquire(timeout=5)

    def __exit__(self, *exc):
        self.lock.release()


def check(mode):
    handler = runpy.run_path(str(ROOT / "crates/modal-rust/src" / mode / "wrapper.py"))["handler"]
    adapter = handler.__globals__
    lock = ObservedLock(adapter["_REQUEST_LOCK"])
    adapter.update(_REQUEST_LOCK=lock, _RUNNER=sys.argv[1], _build=lambda env: None)

    def invoke(source):
        payload = json.dumps({"lines": ["INFO source=" + source]})
        reply = json.loads(handler("extract_metrics", payload))
        assert reply["ok"], (mode, reply["error"])
        return reply["value"]["busiest_source"]

    def fallback(name, payload, *env):
        assert lock.lock.locked()
        return subprocess.check_output(
            [sys.argv[1], "--entrypoint", name, "--input-json", payload], text=True, timeout=5
        )

    adapter["_run_one_shot"] = fallback
    try:
        assert invoke("control") == "control"
        for crash in (False, True, False):
            proc = adapter["_SERVE"]
            read = proc.stdout.readline
            flushed = threading.Event()
            lock.contended.clear()

            def paused_read():
                # The first request is on the wire. Let the second caller try
                # to write before the first caller can consume its reply.
                flushed.set()
                assert lock.contended.wait(5)
                proc.stdout.readline = read
                if crash:
                    proc.kill()
                    proc.wait(5)
                    return ""
                return read()

            proc.stdout.readline = paused_read
            with ThreadPoolExecutor(2) as pool:
                a = pool.submit(invoke, "A")
                assert flushed.wait(5)
                b = pool.submit(invoke, "B")
                assert (a.result(10), b.result(10)) == ("A", "B")
            assert (adapter["_SERVE"] is not proc) == crash
    finally:
        child = adapter["_SERVE"]
        if child is not None:
            child.stdin.close()
            child.wait(5)


# Cargo places every binary of the same name at one path during a workspace
# test. Check ownership before deciding which adapter failed.
metadata = json.loads(subprocess.check_output(
    [os.environ.get("CARGO", "cargo"), "metadata", "--no-deps", "--format-version", "1"],
    cwd=ROOT,
))
owners = [
    package["name"]
    for package in metadata["packages"]
    for target in package["targets"]
    if target["name"] == "modal_runner" and "bin" in target["kind"]
]
assert owners == ["own-runner-bin"], owners

for mode in ("remote", "deploy"):
    check(mode)
