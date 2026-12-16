"""modal-rust FILE-mode DEPLOY wrapper (ports deploy_app.py call_entrypoint).

Baked to /root/modal_rust_deploy_wrapper.py. Deployed-runtime invariant: this body
NEVER builds and NEVER mounts source. It execs ONLY the prebuilt /app/modal_runner
baked at IMAGE-BUILD time and raises on handler errors so Modal can retry.
"""
import json, os, subprocess, sys
import threading

# Baked at IMAGE-BUILD time; never rebuilt. The env override exists ONLY so
# wrapper_test.py can exercise this module against a fake runner (H3); deployed
# containers never set it.
_RUNNER = os.environ.get("MODAL_RUST_RUNNER", "/app/modal_runner")

# ONE persistent `/app/modal_runner --serve` child per warm container so a `#[cls]`
# `#[enter]` runs once and is reused across calls (cls-design.md §2.1). Module-global,
# reused for the container's lifetime. ADDITIVE: the per-call envelope contract is
# unchanged and the cold one-shot fallback stays byte-identical.
_SERVE = None
_REQUEST_LOCK = threading.Lock()


def _serve_enabled():
    return os.environ.get("MODAL_RUST_SERVE", "1").strip().lower() not in (
        "0", "false", "no", "off",
    )


def _serve_child():
    global _SERVE
    if _SERVE is not None and _SERVE.poll() is None:
        return _SERVE
    print("[deploy] spawning persistent modal_runner --serve child", file=sys.stderr)
    _SERVE = subprocess.Popen(
        [_RUNNER, "--serve"],
        stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=sys.stderr, text=True,
    )
    return _SERVE


def _run_one_shot(entrypoint, input_json):
    with open("/tmp/in.json", "w") as f:
        f.write(input_json)
    proc = subprocess.run(
        [_RUNNER, "--entrypoint", entrypoint, "--input-file", "/tmp/in.json"],
        capture_output=True, text=True,
    )
    if proc.stderr:
        print(proc.stderr, file=sys.stderr)
    print(f"[deploy] modal_runner exit={proc.returncode}", file=sys.stderr)
    out = proc.stdout.strip()
    if not out:
        raise RuntimeError(
            f"modal_runner produced no envelope; exit={proc.returncode}; "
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


def _exchange(entrypoint, input_json):
    if not _serve_enabled():
        return _run_one_shot(entrypoint, input_json)
    global _SERVE
    proc = _serve_child()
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
        print(f"[deploy] serve pipe failed ({exc!r}), one-shot fallback", file=sys.stderr)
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
        print(f"[deploy] serve child EOF (exit={proc.poll()}), one-shot fallback", file=sys.stderr)
    return _run_one_shot(entrypoint, input_json)


def _make_web_handler(entrypoint):
    # Web endpoints §4: the PER-ENDPOINT HTTP adapter FACTORY. Modal's FUNCTION
    # webhook introspects the implementation callable's signature, so the deploy
    # bake GENERATES one module-level `web_<sanitized> = _make_web_handler("<ep>")`
    # line per endpoint entrypoint after this static source. FastAPI is imported
    # LOCALLY (in-image only for endpoint deploys): a non-endpoint deploy never
    # calls this factory, so its import stays byte-identical off-path.
    from fastapi import Request, Response

    async def _web(request: Request):
        # The raw request body IS the entrypoint's input JSON (same shape as
        # --input). Use the same serve child while retaining HTTP error mapping,
        # so `#[cls]` load-once + the memory-snapshot prime compose for free.
        body = (await request.body()).decode() or "{}"
        env = json.loads(_dispatch(entrypoint, body))
        if env.get("ok"):
            # FastAPI JSON-encodes the decoded envelope value as the response body.
            return env.get("value")
        err = env.get("error") or {}
        code = 422 if err.get("kind") == "decode_error" else 500
        # REDACT: expose only {kind, message} to HTTP callers. The full error envelope
        # (backtrace, internal context) stays on stderr/logs, never in the response.
        redacted = {"kind": err.get("kind"), "message": err.get("message")}
        return Response(json.dumps(redacted), status_code=code, media_type="application/json")

    return _web


def _make_web_server_handler(port, entrypoint):
    # Web server §5: the PER-ENTRYPOINT WEB-SERVER launcher FACTORY. Modal's WEB_SERVER
    # webhook (a RAW PORT PROXY) invokes this callable ONCE at container start; it must
    # LAUNCH the server bound to `port` and RETURN so Modal's runtime can wait for the
    # port and then forward all traffic. We Popen the prebuilt /app/modal_runner in
    # `--web-server --port <port>` mode (the runner blocks, serving forever) and return.
    # The deploy bake GENERATES one module-level
    # `web_server_<sanitized> = _make_web_server_handler(<port>, "<ep>")` line per
    # web-server entrypoint after the static source. NO fastapi (a raw port proxy, unlike
    # the FUNCTION endpoints which need an ASGI adapter).
    def _serve_web_server():
        cmd = [_RUNNER, "--web-server", "--port", str(port), "--entrypoint", entrypoint]
        if not _serve_enabled():
            # Dry-run (wrapper_test.py): show the launch line instead of spawning.
            print(f"[deploy] web_server DRY-RUN launch: {' '.join(cmd)}", file=sys.stderr)
            return
        print(f"[deploy] launching web_server: {' '.join(cmd)}", file=sys.stderr)
        # Detached child; it OWNS the port and serves forever. We return so Modal's
        # web_server proxy can wait for the port and forward traffic.
        subprocess.Popen(cmd, stdout=sys.stderr, stderr=sys.stderr)

    return _serve_web_server


def _snapshot_prime_enabled():
    return os.environ.get("MODAL_RUST_SNAPSHOT_PRIME", "").strip().lower() in (
        "1", "true", "yes", "on",
    )


def _snapshot_best_effort():
    # OPT-IN: degrade a FAILED prime to lazy `#[enter]` instead of failing loudly. Default
    # OFF (strict) — a broken prime must never be a hidden perf cliff. Baked from the
    # deploy-time MODAL_RUST_SNAPSHOT_BEST_EFFORT env when the operator opts in.
    return os.environ.get("MODAL_RUST_SNAPSHOT_BEST_EFFORT", "").strip().lower() in (
        "1", "true", "yes", "on",
    )


def _snapshot_prime_fail(msg, proc):
    # STRICT default: a failed prime FAILS LOUD — raise at import so the container fails to
    # boot and Modal surfaces it at DEPLOY time, instead of silently re-running `#[enter]`
    # on every cold start (a hidden perf cliff). The opt-in MODAL_RUST_SNAPSHOT_BEST_EFFORT
    # degrades to lazy `#[enter]` instead (the import continues; the first real request
    # runs `#[enter]` lazily). Drop the child so the lazy path respawns cleanly.
    global _SERVE
    if _snapshot_best_effort():
        print(f"[deploy] snapshot prime FAILED: {msg}; degrading to lazy #[enter] "
              "(MODAL_RUST_SNAPSHOT_BEST_EFFORT)", file=sys.stderr)
        _SERVE = None
        return
    raise RuntimeError(
        f"modal-rust memory-snapshot prime FAILED at container init: {msg}. Fix the "
        f"failing #[enter] (or the prime path), or set MODAL_RUST_SNAPSHOT_BEST_EFFORT=1 "
        "to degrade to lazy #[enter] instead of failing the deploy."
    )


def _snapshot_prime():
    # MODULE-GLOBAL eager prime (memory-snapshot v0 §6): runs at IMPORT, BEFORE Modal's
    # snapshot point, so the snapshot-enabled `#[cls]` `#[enter]` lands INSIDE the freeze
    # window and is restored (load-once-EVER) rather than re-run on every cold start.
    # Baked on ONLY when a deployed entrypoint opted into `enable_memory_snapshot`
    # (the MODAL_RUST_SNAPSHOT_PRIME ENV); off ⇒ no-op + byte-identical import.
    #
    # STRICT BY DEFAULT: any prime failure (IO error, missing/garbled ack, or a reported
    # `#[enter]` failure) FAILS LOUD via _snapshot_prime_fail. Opt into degrade-to-lazy
    # with MODAL_RUST_SNAPSHOT_BEST_EFFORT.
    if not (_serve_enabled() and _snapshot_prime_enabled()):
        return
    try:
        proc = _serve_child()
        proc.stdin.write(json.dumps({"kind": "prime"}) + "\n")
        proc.stdin.flush()
        ack = proc.stdout.readline().strip()
    except Exception as e:  # noqa: BLE001
        _snapshot_prime_fail(f"prime frame IO failed: {e!r}", _SERVE)
        return
    if not ack:
        _snapshot_prime_fail(f"runner produced no prime ack (child exit={proc.poll()})", proc)
        return
    try:
        report = json.loads(ack)
        failed = int(report.get("failed", 0))
        errors = report.get("errors", [])
    except Exception as e:  # noqa: BLE001
        _snapshot_prime_fail(f"unparseable prime ack {ack!r}: {e!r}", proc)
        return
    if failed:
        _snapshot_prime_fail(f"{failed} #[enter] prime(s) failed: {errors}", proc)
        return
    print(f"[deploy] snapshot prime ack: {ack!r}", file=sys.stderr)


_snapshot_prime()
