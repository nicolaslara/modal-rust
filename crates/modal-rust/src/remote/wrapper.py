"""modal-rust FILE-mode run wrapper.

Baked to /root/modal_rust_run_wrapper.py. Builds the mounted Rust crate in the
function body (run boundary: cargo at execution time, never at image-build time),
execs the frozen modal_runner, and raises on handler errors so Modal can retry.
"""

import base64
import hashlib
import json
import os
import shutil
import subprocess
import sys
import threading

_CONFIG_ENV = "MODAL_RUST_RUN_CONFIG_JSON_B64"
_DEFAULT_REMOTE_SRC = "/src"
_DEFAULT_CACHE_MOUNT = "/cache"
_DEFAULT_CACHE_ARCHIVE_NAME = "cache.tar.zst"
_RUNNER = "/tmp/target/release/modal_runner"
_BUILT = False

# ONE persistent `modal_runner --serve` child per warm container (cls-design.md §2.1,
# Option 2a). Built lazily on the first call and reused for every later call so a Rust
# `OnceLock` singleton (an entered `Cls` struct) survives across calls — `#[enter]`
# runs ONCE per warm container. Module-global, exactly like `_BUILT`. This is
# ADDITIVE: the per-call `(entrypoint, input_json) -> envelope` contract is unchanged
# (serve just frames the same request + the SAME one-line envelope over a pipe), and
# the cold one-shot fallback (`_run_one_shot`) stays byte-identical to before.
_SERVE = None
_REQUEST_LOCK = threading.Lock()

# Lock files regenerate; excluding them avoids stale-lock churn in the archive.
_PACK_EXCLUDES = [
    "--exclude=cargo/registry/cache/.package-cache",
    "--exclude=cargo/.package-cache",
]


def _require_str(config, key, default=None):
    value = config.get(key, default)
    if not isinstance(value, str) or not value:
        raise RuntimeError(f"run wrapper config field {key!r} must be a non-empty string")
    return value


def _load_config():
    raw = os.environ.get(_CONFIG_ENV)
    if not raw:
        raise RuntimeError(f"missing required run wrapper config env {_CONFIG_ENV}")
    try:
        decoded = base64.b64decode(raw).decode("utf-8")
        config = json.loads(decoded)
    except Exception as e:
        raise RuntimeError(f"failed to decode run wrapper config env {_CONFIG_ENV}: {e!r}") from e
    if not isinstance(config, dict):
        raise RuntimeError("run wrapper config must decode to a JSON object")

    cache = config.get("cache", False)
    if not isinstance(cache, bool):
        raise RuntimeError("run wrapper config field 'cache' must be a bool")

    return {
        "package": _require_str(config, "package"),
        "cache": cache,
        "remote_src": _require_str(config, "remote_src", _DEFAULT_REMOTE_SRC),
        "cache_mount": _require_str(config, "cache_mount", _DEFAULT_CACHE_MOUNT),
        "cache_archive_name": _require_str(
            config, "cache_archive_name", _DEFAULT_CACHE_ARCHIVE_NAME
        ),
    }


def _archive_paths(context):
    archive_zstd = f"{_CONFIG['cache_mount']}/{context}/{_CONFIG['cache_archive_name']}"
    if archive_zstd.endswith(".zst"):
        archive_gzip = archive_zstd[: -len(".zst")] + ".gz"
    else:
        archive_gzip = archive_zstd + ".gz"
    return archive_zstd, archive_gzip


_CONFIG = _load_config()
PACKAGE = _CONFIG["package"]
CACHE_ON = _CONFIG["cache"]
REMOTE_SRC = _CONFIG["remote_src"]


def _cache_target_on():
    # Archive target/ too — DEFAULT ON: without it every fresh container recompiles
    # the whole dependency graph from source (the cargo/ registry only saves the
    # DOWNLOADs), which for a client-feature crate is ~150 crates of tonic — minutes
    # per run. The archive grows (zstd keeps it manageable) and pack/unpack costs
    # seconds; recompiling costs minutes. MODAL_RUST_CACHE_TARGET=0 opts out.
    return os.environ.get("MODAL_RUST_CACHE_TARGET", "1").strip().lower() not in (
        "0",
        "false",
        "no",
        "off",
    )


def _build_command():
    return ["cargo", "build", "--release", "-p", PACKAGE, "--bin", "modal_runner"]


def _toolchain(env):
    # Probe in the mount so rustup honors the project's rust-toolchain.toml.
    versions = []
    for tool in (env.get("RUSTC") or "rustc", "cargo"):
        version = subprocess.check_output(
            [tool, "-vV"], cwd=REMOTE_SRC, env=env, stderr=subprocess.DEVNULL, timeout=10
        ).decode()
        if not any(line.startswith("host: ") for line in version.splitlines()):
            raise ValueError("missing toolchain host")
        versions.append(version)
    return versions


def _walk_error(error):
    # os.walk silently skips inaccessible subtrees by default.
    raise error


def _cache_keys(env):
    # Share Cargo's incremental state across source edits within a build context.
    # Only an exact match on the mounted tree can skip cargo build itself.
    image = env.get("MODAL_IMAGE_ID")
    if not image or not os.path.isfile(os.path.join(REMOTE_SRC, "Cargo.lock")):
        return None
    try:
        flags = {k: v for k, v in env.items() if k.startswith((
            "RUST", "CARGO_BUILD_", "CARGO_ENCODED_RUSTFLAGS", "CARGO_PROFILE_",
            "CARGO_FEATURE_", "CARGO_TARGET_", "CC", "CXX", "CFLAGS", "AR",
            "LDFLAGS", "PKG_CONFIG", "PATH",
        ))}
        inputs = ["run-v2", image, _toolchain(env), _build_command(), flags, _cache_target_on()]
        context = hashlib.sha256(json.dumps(inputs, sort_keys=True).encode())
        runner = context.copy()
        for root, dirs, files in os.walk(REMOTE_SRC, onerror=_walk_error):
            dirs.sort()
            if any(os.path.islink(os.path.join(root, d)) for d in dirs):
                return None
            for name in sorted(files):
                path = os.path.join(root, name)
                if os.path.islink(path) or not os.path.isfile(path):
                    return None
                # Fixed-width digests separate filenames, file data and adjacent files.
                rel = os.path.relpath(path, REMOTE_SRC)
                runner.update(hashlib.sha256(os.fsencode(rel)).digest())
                content = hashlib.sha256()
                with open(path, "rb") as f:
                    for chunk in iter(lambda: f.read(1 << 20), b""):
                        content.update(chunk)
                runner.update(content.digest())
        return context.hexdigest(), runner.hexdigest()
    except (OSError, ValueError, subprocess.SubprocessError):
        # A failed probe or read must neither select a binary nor expose build flags.
        return None


def _runner_cache_path(key):
    return f"{_CONFIG['cache_mount']}/runner-{key}"


def _try_cached_runner(key):
    # Volumes may be mounted noexec, so always run a local copy.
    cached = _runner_cache_path(key)
    if not os.path.exists(cached):
        return False
    try:
        os.makedirs(os.path.dirname(_RUNNER), exist_ok=True)
        shutil.copyfile(cached, _RUNNER)
        os.chmod(_RUNNER, 0o755)
        return True
    except Exception as e:  # noqa: BLE001
        print(f"[cache] cached runner copy failed ({e!r}); falling back to build", file=sys.stderr)
        return False


def _store_cached_runner(key):
    # Atomic publish (tmp + rename) so a concurrent container never sees a torn
    # binary. Best-effort: a failed store only costs the NEXT cold container.
    cached = _runner_cache_path(key)
    try:
        tmp = cached + ".tmp"
        shutil.copyfile(_RUNNER, tmp)
        os.replace(tmp, cached)
        print(f"[cache] stored runner {cached}", file=sys.stderr)
    except Exception as e:  # noqa: BLE001
        print(f"[cache] runner store failed (ignored): {e!r}", file=sys.stderr)


def _unpack_cache(context):
    # Restore warm CARGO_HOME (and optionally target/) onto /tmp before cargo runs.
    # A missing/corrupt archive is treated as cold; it only costs time.
    archive = next((p for p in _archive_paths(context) if os.path.exists(p)), None)
    if archive is None:
        return "COLD (no archive)"
    flag = "--zstd" if archive.endswith(".zst") else "-z"
    try:
        subprocess.run(
            ["tar", flag, "-xf", archive, "-C", "/tmp"],
            check=True,
            stdout=sys.stderr,
            stderr=sys.stderr,
        )
        return "WARM"
    except Exception as e:
        print(f"[cache] unpack failed (treated as COLD): {e!r}", file=sys.stderr)
        return "COLD (unpack failed)"


def _pack_one(archive, flag, dirs):
    os.makedirs(os.path.dirname(archive), exist_ok=True)
    tmp = archive + ".tmp"
    try:
        subprocess.run(
            ["tar", flag, *_PACK_EXCLUDES, "-cf", tmp, "-C", "/tmp", *dirs],
            check=True,
            stdout=sys.stderr,
            stderr=sys.stderr,
        )
    except Exception:
        if os.path.exists(tmp):
            os.remove(tmp)
        raise
    os.replace(tmp, archive)
    print(f"[cache] packed {archive}", file=sys.stderr)


def _pack_cache(context):
    # Persist the enriched archive after the first cold build only. A failed pack
    # must never fail the call.
    archive_zstd, archive_gzip = _archive_paths(context)
    dirs = ["cargo"]
    if _cache_target_on():
        dirs.append("target")
    try:
        try:
            # Always PREFER zstd (the image now installs it): several times faster
            # than gzip in both directions on a target/-bearing archive. On success,
            # remove a stale gzip archive left by a pre-zstd image so the volume
            # doesn't carry two diverging copies.
            _pack_one(archive_zstd, "--zstd", dirs)
            if os.path.exists(archive_gzip):
                os.remove(archive_gzip)
        except Exception as e:
            print(
                f"[cache] zstd pack unavailable ({e!r}); falling back to gzip",
                file=sys.stderr,
            )
            _pack_one(archive_gzip, "-z", dirs)
    except Exception as e:
        print(f"[cache] pack failed (ignored): {e!r}", file=sys.stderr)


def _env():
    e = dict(os.environ)
    e["CARGO_HOME"] = "/tmp/cargo"
    e["CARGO_TARGET_DIR"] = "/tmp/target"
    e["RUST_BACKTRACE"] = "1"
    return e


def _build_dir():
    if os.access(REMOTE_SRC, os.W_OK):
        print(f"[run] mount {REMOTE_SRC} writable; building in place", file=sys.stderr)
        return REMOTE_SRC
    build_dir = "/tmp/build"
    print(f"[run] mount {REMOTE_SRC} read-only; cp -a -> {build_dir}", file=sys.stderr)
    if os.path.exists(build_dir):
        shutil.rmtree(build_dir)
    subprocess.run(["cp", "-a", REMOTE_SRC, build_dir], check=True)
    return build_dir


def _build(env):
    global _BUILT
    if _BUILT:
        print("[run] build cached (warm container); skipping cargo build", file=sys.stderr)
        return
    keys = _cache_keys(env) if CACHE_ON else None
    if keys:
        context, key = keys
        if _try_cached_runner(key):
            print(f"[cache] runner HIT runner-{key[:12]}… (no unpack, no build)", file=sys.stderr)
            _BUILT = True
            return
        unpack_state = _unpack_cache(context)
    else:
        unpack_state = "bypassed (unknown build inputs)" if CACHE_ON else "disabled"
    print(f"[cache] {unpack_state}", file=sys.stderr)
    build_dir = _build_dir()
    build = subprocess.run(
        _build_command(),
        cwd=build_dir,
        env=env,
        capture_output=True,
        text=True,
    )
    if build.stdout:
        print(build.stdout, file=sys.stderr)
    if build.stderr:
        print(build.stderr, file=sys.stderr)
    if build.returncode != 0:
        tail = (build.stderr or build.stdout or "")[-1500:]
        raise RuntimeError(
            f"cargo build failed with exit code {build.returncode}; stderr tail:\n{tail}"
        )
    _BUILT = True
    if not keys:
        return
    _store_cached_runner(key)
    # Re-packing the archive costs tens of seconds for a large target/ — only pay
    # it when this build actually ENRICHED the cache: cargo compiled something, or
    # there was no archive to begin with. A WARM unpack + all-Fresh build changes
    # nothing worth persisting.
    compiled = "Compiling " in (build.stderr or "") or "Compiling " in (build.stdout or "")
    if compiled or unpack_state != "WARM":
        _pack_cache(context)
    else:
        print("[cache] all Fresh on a WARM unpack; skipping re-pack", file=sys.stderr)


def _serve_enabled():
    # Default ON: routing every call through ONE persistent `modal_runner --serve`
    # child is what makes a `#[cls]` `#[enter]` run once per warm container, and it is
    # envelope-identical for plain `#[function]`s (the serve loop calls the SAME
    # handler + emits the SAME frozen envelope). An escape hatch forces the legacy
    # cold one-shot exec per call.
    return os.environ.get("MODAL_RUST_SERVE", "1").strip().lower() not in (
        "0",
        "false",
        "no",
        "off",
    )


def _serve_child(env):
    # Spawn (once) the long-lived `modal_runner --serve` child and reuse it. A dead
    # child (crashed process) is transparently respawned on the next call.
    global _SERVE
    if _SERVE is not None and _SERVE.poll() is None:
        return _SERVE
    print("[run] spawning persistent modal_runner --serve child", file=sys.stderr)
    _SERVE = subprocess.Popen(
        [_RUNNER, "--serve"],
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=sys.stderr,
        text=True,
        env=env,
    )
    return _SERVE


def _valid_reply(line):
    if not line.endswith("\n"):
        return False
    reply = json.loads(line)
    if not isinstance(reply, dict):
        return False
    if reply.get("ok") is True:
        return "value" in reply
    error = reply.get("error")
    return (
        reply.get("ok") is False
        and isinstance(error, dict)
        and isinstance(error.get("kind"), str)
        and isinstance(error.get("message"), str)
    )


def _run_serve(entrypoint, input_json, env):
    global _SERVE
    proc = _serve_child(env)
    frame = json.dumps({"entrypoint": entrypoint, "input": input_json})
    try:
        proc.stdin.write(frame + "\n")
        proc.stdin.flush()
        line = proc.stdout.readline()
        if line:
            if not _valid_reply(line):
                raise ValueError("invalid envelope")
            return line.strip()
    except OSError as exc:
        _SERVE = None
        print(f"[run] serve pipe failed ({exc!r}), one-shot fallback", file=sys.stderr)
    except BaseException as exc:
        # A bad line or interrupted read can leave the actual reply queued.
        # Retire the child under the lock without replaying the handler.
        _SERVE = None
        with proc:
            proc.kill()
        if isinstance(exc, (ValueError, RecursionError)):
            raise RuntimeError("modal_runner returned an invalid serve reply") from None
        raise
    else:
        _SERVE = None
        print(f"[run] serve child EOF (exit={proc.poll()}), one-shot fallback", file=sys.stderr)
    return _run_one_shot(entrypoint, input_json, env)


def _run_one_shot(entrypoint, input_json, env):
    # The ORIGINAL cold path, byte-identical to before: exec a fresh `modal_runner`,
    # one envelope, then it exits. Used when serve is disabled or as the serve fallback.
    with open("/tmp/in.json", "w") as f:
        f.write(input_json)
    proc = subprocess.run(
        [_RUNNER, "--entrypoint", entrypoint, "--input-file", "/tmp/in.json"],
        capture_output=True,
        text=True,
        env=env,
    )
    if proc.stderr:
        print(proc.stderr, file=sys.stderr)
    print(f"[run] modal_runner exit={proc.returncode}", file=sys.stderr)
    out = proc.stdout.strip()
    if not out:
        raise RuntimeError(
            f"modal_runner produced no envelope; exit={proc.returncode}; "
            f"stderr tail: {proc.stderr[-500:]!r}"
        )
    return out


# Reserved RESERVED describe sentinel (S2): when the facade invokes the wrapper with
# this entrypoint name, run the runner ONE-SHOT in `--describe` mode and return its
# manifest JSON line verbatim instead of executing a real entrypoint. Lowercase
# (NOT a `MODAL_RUST_` literal) so it never trips the env drift-guard. Real
# entrypoints never carry this name, so the sentinel is purely additive.
_DESCRIBE_SENTINEL = "__modal_rust_describe__"


def _run_describe(env):
    # One-shot describe: `_build(env)` already compiled the runner + populated the
    # runner-binary cache, so this just reads the manifest off the frozen `--describe`
    # mode (NOT the serve loop — describe is intentionally one-shot). Returns the
    # manifest JSON line verbatim (the same bytes the local `--describe` would emit).
    proc = subprocess.run(
        [_RUNNER, "--describe"],
        capture_output=True,
        text=True,
        env=env,
    )
    if proc.stderr:
        print(proc.stderr, file=sys.stderr)
    print(f"[describe] modal_runner exit={proc.returncode}", file=sys.stderr)
    out = proc.stdout.strip()
    if not out:
        raise RuntimeError(
            f"modal_runner --describe produced no manifest; exit={proc.returncode}; "
            f"stderr tail: {proc.stderr[-500:]!r}"
        )
    return out


class _RustHandlerError(Exception):
    """Modal copies repr(exc) into GenericResult.exception for CBOR inputs."""

    _tag = "modal-rust:function-error:v1:"

    def __repr__(self):
        return self._tag + self.args[0]

    def __str__(self):
        return "Rust handler returned an error"


def handler(entrypoint, input_json):
    out = _dispatch(entrypoint, input_json)
    # Only function errors need conversion to a Modal exception.
    if '"function_error"' in out:
        envelope = json.loads(out)
        if envelope.get("ok") is False and envelope["error"]["kind"] == "function_error":
            # Modal truncates exceptions at 2 MiB. Keep a parseable error
            # and signal the omission even for a very large user message.
            if len(out.encode("utf-8")) + len(_RustHandlerError._tag) >= 2 * 1024 * 1024:
                error = envelope["error"]
                error["message"] = error["message"][:1024] + " [error exceeded 2 MiB, details omitted]"
                error["details"] = None
                error["backtrace"] = ""
                out = json.dumps(envelope)
            raise _RustHandlerError(out)
    return out


def _dispatch(entrypoint, input_json):
    # Replies carry no request ID. The same caller must own startup, the
    # entire pipe exchange and any fallback using the shared input file.
    with _REQUEST_LOCK:
        return _exchange(entrypoint, input_json)


def _exchange(entrypoint, input_json):
    env = _env()
    _build(env)
    # S2 describe sentinel: after the normal build (which populates the runner-binary
    # cache), return the runner's `--describe` manifest verbatim. Off the serve child
    # by design (one-shot). The (entrypoint, input) -> envelope contract for REAL
    # calls below is unchanged.
    if entrypoint == _DESCRIBE_SENTINEL:
        return _run_describe(env)
    if _serve_enabled():
        return _run_serve(entrypoint, input_json, env)
    return _run_one_shot(entrypoint, input_json, env)
