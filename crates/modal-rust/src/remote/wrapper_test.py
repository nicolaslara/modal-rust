import base64
import importlib.util
import json
import os
import pathlib
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest import mock


ROOT = pathlib.Path(__file__).with_name("wrapper.py")
CONFIG_ENV = "MODAL_RUST_RUN_CONFIG_JSON_B64"


def encoded_config(config):
    payload = json.dumps(config, separators=(",", ":")).encode("utf-8")
    return base64.b64encode(payload).decode("ascii")


def load_wrapper(config=None):
    if config is None:
        config = {
            "package": "example-add",
            "cache": True,
            "remote_src": "/src",
            "cache_mount": "/cache",
            "cache_archive_name": "cache.tar.zst",
        }
    os.environ[CONFIG_ENV] = encoded_config(config)
    name = f"modal_rust_run_wrapper_test_{id(config)}"
    spec = importlib.util.spec_from_file_location(name, ROOT)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


class WrapperTests(unittest.TestCase):
    def test_file_compiles(self):
        subprocess.run([sys.executable, "-m", "py_compile", str(ROOT)], check=True)

    def test_loads_config_from_env(self):
        module = load_wrapper(
            {
                "package": "example-add",
                "cache": False,
                "remote_src": "/mounted-src",
                "cache_mount": "/cache",
                "cache_archive_name": "cache.tar.zst",
            }
        )
        self.assertEqual(module.PACKAGE, "example-add")
        self.assertFalse(module.CACHE_ON)
        self.assertEqual(module.REMOTE_SRC, "/mounted-src")
        self.assertEqual(module._archive_paths("ctx"),
                         ("/cache/ctx/cache.tar.zst", "/cache/ctx/cache.tar.gz"))

    def test_missing_config_env_errors_at_import(self):
        os.environ.pop(CONFIG_ENV, None)
        name = "modal_rust_run_wrapper_missing_config_test"
        spec = importlib.util.spec_from_file_location(name, ROOT)
        module = importlib.util.module_from_spec(spec)
        with self.assertRaisesRegex(RuntimeError, "missing required run wrapper config env"):
            spec.loader.exec_module(module)

    def test_oversize_error_keeps_a_parseable_failure(self):
        module = load_wrapper()
        failure = json.dumps({"ok": False, "error": {
            "kind": "function_error", "message": "failed", "details": "x" * (2 * 1024 * 1024)}})
        module._dispatch = lambda *_: failure
        with self.assertRaises(module._RustHandlerError) as raised:
            module.handler("fetch", "{}")
        error = json.loads(raised.exception.args[0])["error"]
        self.assertIn("details omitted", error["message"])
        self.assertIsNone(error["details"])

    def test_only_handler_failures_raise_for_modal(self):
        module = load_wrapper()
        module._build = lambda env: None
        failure = json.dumps({"ok": False, "error": {
            "kind": "function_error", "message": "failed", "details": {"code": 42}}})
        for serve, path in [("0", "_run_one_shot"), ("1", "_run_serve")]:
            with self.subTest(serve=serve), mock.patch.dict(os.environ, {"MODAL_RUST_SERVE": serve}):
                with mock.patch.object(module, path, return_value=failure) as call:
                    with self.assertRaises(module._RustHandlerError) as raised:
                        module.handler("fetch", "{}")
                    self.assertEqual(repr(raised.exception), "modal-rust:function-error:v1:" + failure)
                    call.assert_called_once()
                for passthrough in [failure.replace("function_error", "decode_error"),
                                    '{"ok":true,"value":"function_error"}']:
                    with mock.patch.object(module, path, return_value=passthrough):
                        self.assertEqual(module.handler("fetch", "{}"), passthrough)

    def test_handler_builds_then_execs_runner_one_shot(self):
        # The legacy cold one-shot path (serve disabled) stays byte-identical: build
        # once, then exec a fresh `modal_runner --entrypoint .. --input-file ..`.
        module = load_wrapper()
        build_envs = []

        def fake_build(env):
            build_envs.append(env)

        class Proc:
            returncode = 0
            stderr = "[runner] ok\n"
            stdout = '{"ok":true,"value":null}\n'

        def fake_run(args, capture_output, text, env):
            self.assertEqual(
                args,
                [
                    module._RUNNER,
                    "--entrypoint",
                    "add",
                    "--input-file",
                    "/tmp/in.json",
                ],
            )
            self.assertTrue(capture_output)
            self.assertTrue(text)
            self.assertEqual(env["CARGO_HOME"], "/tmp/cargo")
            return Proc()

        module._build = fake_build
        with mock.patch.dict(os.environ, {"MODAL_RUST_SERVE": "0"}):
            with mock.patch.object(module.subprocess, "run", fake_run):
                out = module.handler("add", '{"a":40,"b":2}')

        self.assertEqual(out, '{"ok":true,"value":null}')
        self.assertEqual(len(build_envs), 1)
        with open("/tmp/in.json") as f:
            self.assertEqual(f.read(), '{"a":40,"b":2}')

    def test_handler_serve_path_spawns_one_child_and_reuses_it(self):
        # The DEFAULT warm path: ONE persistent `modal_runner --serve` child, framed
        # request in, one frozen envelope line out. A second call reuses the SAME child
        # (load-once) — proven by `Popen` being called exactly once across two handler
        # calls. The request frame carries the SAME entrypoint + per-call input JSON.
        module = load_wrapper()
        module._build = lambda env: None

        spawned = []

        class FakeChild:
            def __init__(self):
                self.stdin = mock.Mock()
                self.stdout = mock.Mock()
                # one envelope line per readline call
                self.stdout.readline = mock.Mock(
                    side_effect=[
                        '{"ok":true,"value":9}\n',
                        '{"ok":true,"value":7}\n',
                    ]
                )

            def poll(self):
                return None  # still alive

        def fake_popen(args, stdin, stdout, stderr, text, env):
            self.assertEqual(args, [module._RUNNER, "--serve"])
            child = FakeChild()
            spawned.append(child)
            return child

        with mock.patch.object(module.subprocess, "Popen", fake_popen):
            out1 = module.handler("Embedder.embed", '{"text":"hi"}')
            out2 = module.handler("Embedder.dim", "null")

        self.assertEqual(out1, '{"ok":true,"value":9}')
        self.assertEqual(out2, '{"ok":true,"value":7}')
        # The whole point: ONE child across BOTH calls (the singleton stays warm).
        self.assertEqual(len(spawned), 1)
        # The first framed request carried the right entrypoint + input.
        first_frame = spawned[0].stdin.write.call_args_list[0].args[0]
        self.assertEqual(
            json.loads(first_frame),
            {"entrypoint": "Embedder.embed", "input": '{"text":"hi"}'},
        )

    def test_handler_serve_falls_back_to_one_shot_on_empty_envelope(self):
        # A crashed serve child (empty stdout / closed pipe) must not lose the call:
        # the wrapper drops the child and falls back to a fresh one-shot exec.
        module = load_wrapper()
        module._build = lambda env: None

        class DeadChild:
            def __init__(self):
                self.stdin = mock.Mock()
                self.stdout = mock.Mock()
                self.stdout.readline = mock.Mock(return_value="")  # EOF

            def poll(self):
                return 101  # crashed

        class Proc:
            returncode = 0
            stderr = ""
            stdout = '{"ok":true,"value":1}\n'

        with mock.patch.object(module.subprocess, "Popen", lambda *a, **k: DeadChild()):
            with mock.patch.object(module.subprocess, "run", lambda *a, **k: Proc()):
                out = module.handler("Embedder.dim", "null")

        self.assertEqual(out, '{"ok":true,"value":1}')

    def test_handler_describe_sentinel_runs_one_shot_describe(self):
        # S2: the reserved describe sentinel builds (populating the runner cache) then
        # runs `modal_runner --describe` ONE-SHOT and returns its manifest verbatim —
        # never spawning the serve child, never exec'ing a real --entrypoint.
        module = load_wrapper()
        build_envs = []

        def fake_build(env):
            build_envs.append(env)

        manifest_line = '{"schema":"modal-rust/describe@1","entrypoints":[]}'

        class Proc:
            returncode = 0
            stderr = ""
            stdout = manifest_line + "\n"

        def fake_run(args, capture_output, text, env):
            self.assertEqual(args, [module._RUNNER, "--describe"])
            self.assertTrue(capture_output)
            self.assertTrue(text)
            return Proc()

        module._build = fake_build

        def boom_popen(*a, **k):
            raise AssertionError("describe must not spawn the serve child")

        with mock.patch.object(module.subprocess, "run", fake_run):
            with mock.patch.object(module.subprocess, "Popen", boom_popen):
                out = module.handler(module._DESCRIBE_SENTINEL, "")

        self.assertEqual(out, manifest_line)
        self.assertEqual(len(build_envs), 1, "describe still builds (populates runner cache)")

    def test_describe_sentinel_is_lowercase_not_a_modal_rust_literal(self):
        # The sentinel must stay lowercase so it never trips the MODAL_RUST_ env
        # drift-guard (it is a reserved entrypoint NAME, not an env var).
        module = load_wrapper()
        self.assertEqual(module._DESCRIBE_SENTINEL, "__modal_rust_describe__")
        self.assertNotIn("MODAL_RUST_", module._DESCRIBE_SENTINEL)

    def test_cache_target_default_on_mirrors_rust(self):
        # CROSS-LANGUAGE DRIFT GUARD: the Rust `discover_cache_target()` and this
        # wrapper's `_cache_target_on()` must agree — default ON, the falsy set
        # opts out. (The cache pair was the one env knob WITHOUT this guard, and
        # the default mismatch went unnoticed — see 2026-06-11.)
        module = load_wrapper()
        with mock.patch.dict(os.environ):
            os.environ.pop("MODAL_RUST_CACHE_TARGET", None)
            self.assertTrue(module._cache_target_on(), "default must be ON")
            for falsy in ("0", "false", "NO", "Off"):
                os.environ["MODAL_RUST_CACHE_TARGET"] = falsy
                self.assertFalse(module._cache_target_on(), falsy)
            os.environ["MODAL_RUST_CACHE_TARGET"] = "1"
            self.assertTrue(module._cache_target_on())

    def test_pack_cache_includes_target_by_default(self):
        # The user-visible promise: fresh containers reuse COMPILED deps. That is
        # only true if target/ actually rides the archive.
        module = load_wrapper()
        calls = []
        with mock.patch.dict(os.environ):
            os.environ.pop("MODAL_RUST_CACHE_TARGET", None)
            with mock.patch.object(module, "_pack_one", lambda a, f, dirs: calls.append(dirs)):
                module._pack_cache("ctx")
        self.assertEqual(calls, [["cargo", "target"]])



class BuildCacheTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = pathlib.Path(tmp.name)
        self.src = self.root / "src"
        self.src.mkdir()
        (self.src / "Cargo.lock").write_text("version = 3\n")
        (self.src / "runner.rs").write_text("fn main() {}")
        self.cache = self.root / "cache"
        self.cache.mkdir()
        self.config = dict(package="pkg-a", cache=True,
                           remote_src=str(self.src), cache_mount=str(self.cache))
        self.module = load_wrapper(self.config)
        self.env = {"MODAL_IMAGE_ID": "im-test", "RUSTFLAGS": "--cfg one"}

    def test_keys_scope_runner_and_archive_to_build_context(self):
        module = self.module
        with mock.patch.object(module, "_toolchain", return_value=["rustc A", "cargo A"]) as probe:
            keys = module._cache_keys(self.env)
            self.assertIsNotNone(keys)
            self.assertEqual(keys, module._cache_keys(dict(reversed(list(self.env.items())))))
            self.assertEqual(keys, module._cache_keys(dict(self.env, MODAL_TASK_ID="ta-b")))
            for k, v in [
                ("MODAL_IMAGE_ID", "im-another"), ("RUSTFLAGS", "--cfg two"),
                ("CARGO_BUILD_TARGET", "aarch64-unknown-linux-gnu"),
                ("CARGO_ENCODED_RUSTFLAGS", "-Clto"), ("CARGO_FEATURE_GPU", "1"),
                ("CARGO_PROFILE_RELEASE_OPT_LEVEL", "s"),
            ]:
                with self.subTest(k=k):
                    context, runner = module._cache_keys({**self.env, k: v})
                    self.assertNotEqual(context, keys[0])
                    self.assertNotEqual(runner, keys[1])
            with mock.patch.object(module, "PACKAGE", "pkg-b"):
                self.assertNotEqual(keys[1], module._cache_keys(self.env)[1])
            with mock.patch.object(module, "_build_command",
                                   return_value=module._build_command() + ["--features", "gpu"]):
                self.assertNotEqual(keys[1], module._cache_keys(self.env)[1])
            probe.return_value = ["rustc B", "cargo A"]
            self.assertNotEqual(keys[1], module._cache_keys(self.env)[1])

    def test_runner_key_covers_mounted_tree_and_file_boundaries(self):
        module = self.module
        with mock.patch.object(module, "_toolchain", return_value=[]):
            context, runner = module._cache_keys(self.env)
            for name in ("runner.rs", "Cargo.toml", "Cargo.lock", "rust-toolchain.toml"):
                (self.src / name).write_text("new input")
                next_context, next_runner = module._cache_keys(self.env)
                self.assertEqual(context, next_context)
                self.assertNotEqual(runner, next_runner)
                runner = next_runner
            # Both trees concatenate to the same bytes without path framing.
            (self.src / "a").write_text("bc")
            before = module._cache_keys(self.env)
            (self.src / "a").unlink()
            (self.src / "ab").write_text("c")
            self.assertNotEqual(before[1], module._cache_keys(self.env)[1])

    def test_unknown_inputs_bypass_persistent_cache(self):
        module = self.module
        self.assertIsNone(module._cache_keys({}))
        with mock.patch.object(module, "_toolchain", side_effect=OSError):
            self.assertIsNone(module._cache_keys(self.env))
        with mock.patch.object(module, "_toolchain", return_value=[]), \
                mock.patch("builtins.open", side_effect=PermissionError):
            self.assertIsNone(module._cache_keys(self.env))
        (self.src / "Cargo.lock").unlink()
        with mock.patch.object(module, "_try_cached_runner") as hit, \
                mock.patch.object(module, "_unpack_cache") as unpack, \
                mock.patch.object(module, "_pack_cache") as pack, \
                mock.patch.object(module, "_store_cached_runner") as store, \
                mock.patch.object(module.subprocess, "run", return_value=subprocess.CompletedProcess(
                    module._build_command(), 0, "", "")) as build:
            module._build(self.env)
            build.assert_called_once()
            for operation in (hit, unpack, pack, store):
                operation.assert_not_called()

    def test_fresh_container_rebuilds_after_rustflags_change(self):
        (self.src / "Cargo.toml").write_text(
            '[workspace]\n[package]\nname = "pkg-a"\nversion = "0.1.0"\n'
            'edition = "2021"\n[[bin]]\nname = "modal_runner"\npath = "runner.rs"\n'
        )
        (self.src / "runner.rs").write_text(
            'fn main() { println!("{}", if cfg!(one) { "one" } else { "two" }); }'
        )
        env = dict(os.environ, MODAL_IMAGE_ID="im-test", CARGO_NET_OFFLINE="true",
                   CARGO_HOME=str(self.root / "cargo"))
        env.pop("CARGO_ENCODED_RUSTFLAGS", None)
        subprocess.run(["cargo", "generate-lockfile", "--offline"], cwd=self.src, env=env, check=True)
        for i, flag in enumerate(("one", "one", "two")):
            module = load_wrapper(self.config)
            target = self.root / "target"
            module._RUNNER = str(target / "release" / "modal_runner")
            env.update(CARGO_TARGET_DIR=str(target), RUSTFLAGS=f"--check-cfg=cfg(one) --cfg {flag}")
            with mock.patch.object(module, "_pack_cache"), \
                    mock.patch.object(module, "_unpack_cache", return_value="COLD") as unpack:
                module._build(env)
                self.assertEqual(unpack.call_count, 0 if i == 1 else 1)
            self.assertEqual(subprocess.check_output([module._RUNNER], text=True).strip(), flag)
            shutil.rmtree(target)


if __name__ == "__main__":
    unittest.main()
