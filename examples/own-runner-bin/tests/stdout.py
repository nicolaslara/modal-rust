"""Check the real Rust runner and both adapters without a Modal connection."""
import base64
import json
import os
from pathlib import Path
import runpy
import subprocess
import sys
import unittest
from unittest.mock import Mock, patch

RUNNER = sys.argv.pop()
ROOT = Path(__file__).resolve().parents[3]
os.environ.update(
    MODAL_RUST_RUN_CONFIG_JSON_B64=base64.b64encode(b'{"package":"own-runner-bin"}').decode(),
    MODAL_RUST_SERVE="1",
    MODAL_RUST_SNAPSHOT_PRIME="0",
)


class RunnerOutput(unittest.TestCase):
    def wrapper(self, mode):
        handler = runpy.run_path(str(ROOT / "crates/modal-rust/src" / mode / "wrapper.py"))["handler"]
        adapter = handler.__globals__
        adapter.update(
            _RUNNER=RUNNER,
            _build=lambda env: None,
            _run_one_shot=Mock(side_effect=AssertionError("unexpected replay")),
        )

        def stop():
            child = adapter["_SERVE"]
            if child is not None:
                child.kill()
                child.wait(5)
                child.stdin.close()
                child.stdout.close()

        self.addCleanup(stop)
        return handler, adapter

    def test_handler_output_cannot_shift_replies(self):
        for mode in ("remote", "deploy"):
            with self.subTest(mode=mode):
                handler, adapter = self.wrapper(mode)
                child = None
                for name in "ABC":
                    reply = handler("echo", json.dumps({"name": name}))
                    self.assertEqual(json.loads(reply), {"ok": True, "value": name})
                    if child is None:
                        child = adapter["_SERVE"]
                        self.assertIsNotNone(child)
                    self.assertIs(adapter["_SERVE"], child)

    def test_one_shot_routes_logs_to_stderr(self):
        proc = subprocess.run(
            [RUNNER, "--entrypoint", "echo", "--input-json", '{"name":"A"}'],
            capture_output=True, text=True, timeout=5, check=True,
        )
        self.assertEqual(json.loads(proc.stdout), {"ok": True, "value": "A"})
        for log in ["processing A", '"fake"', "child log"]:
            self.assertIn(log, proc.stderr)

    def test_bad_frame_retires_child_without_replay(self):
        for mode in ("remote", "deploy"):
            handler, adapter = self.wrapper(mode)
            for bad in [
                "log\n",
                "\n",
                "42\n",
                '{"ok":true}\n',
                '{"ok":false,"error":{}}\n',
                '{"ok":true,"value":"truncated"}',
                UnicodeDecodeError("utf8", b"\xff", 0, 1, "invalid"),
                RuntimeError("interrupted"),
            ]:
                with self.subTest(mode=mode, bad=bad):
                    handler("echo", '{"name":"warm"}')
                    child = adapter["_SERVE"]
                    # Leave the actual reply unread, as a stray log line would.
                    with patch.object(child.stdout, "readline", side_effect=[bad]):
                        expected = "interrupted" if isinstance(bad, RuntimeError) else "invalid.*reply"
                        with self.assertRaisesRegex(RuntimeError, expected):
                            handler("echo", '{"name":"discard"}')
                    self.assertIsNone(adapter["_SERVE"])
                    self.assertIsNotNone(child.poll())
                    reply = handler("echo", '{"name":"next"}')
                    self.assertEqual(json.loads(reply)["value"], "next")
                    adapter["_run_one_shot"].assert_not_called()


if __name__ == "__main__":
    unittest.main()
