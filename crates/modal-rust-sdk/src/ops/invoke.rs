//! Function invocation: `FunctionMap` → `FunctionPutInputs` fallback → poll
//! `FunctionGetOutputs`, with the CBOR `(args, kwargs)` codec.
//!
//! ## Fix #3 — fall back to `FunctionPutInputs` when `FunctionMap` does not enqueue
//!
//! `FunctionMap` (with `pipelined_inputs`) usually enqueues the input directly and
//! echoes it back in `FunctionMapResponse.pipelined_inputs`. modal-rs assumed that
//! always happened and went straight to polling → "Function call not found". We
//! check: if `pipelined_inputs` comes back EMPTY, the input was NOT enqueued, so we
//! call `FunctionPutInputs` to actually enqueue it before polling outputs.
//!
//! ## Encoding
//!
//! The payload is the 2-tuple `(args, kwargs)` — `args` a positional sequence,
//! `kwargs` a map — CBOR-encoded ([`crate::codec`]) with
//! `FunctionInput.data_format = DATA_FORMAT_CBOR`. Outputs are decoded per
//! `FunctionGetOutputsItem.data_format` (CBOR → decode; PICKLE → opaque bytes).

use std::time::Duration;

use serde::de::DeserializeOwned;
use serde::Serialize;

use crate::client::ModalClient;
use crate::codec;
use crate::error::{Error, Result};
use crate::ops::input_retry::{build_function_retry_inputs_request, ClientRetries, RetryDelays};
use crate::ops::map_retry::MapRetries;
use crate::ops::{result_status, ResultState};
use crate::proto::api::generic_result::GenericStatus;
use crate::proto::api::{
    DataFormat, FunctionCallInvocationType, FunctionCallType, FunctionGetOutputsRequest,
    FunctionMapRequest, FunctionPutInputsItem, FunctionPutInputsRequest, GenericResult,
};

/// Per-poll timeout (seconds) for `FunctionGetOutputs` long-poll reconnects.
const OUTPUTS_TIMEOUT_SECS: f32 = 55.0;
/// Initial `last_entry_id` cursor for `FunctionGetOutputs` — the "from the
/// beginning" sentinel. Modal's server REQUIRES a non-empty `last_entry_id` on a
/// per-index get (`start_idx`/`end_idx` set), rejecting an empty string with
/// `INVALID_ARGUMENT: "No last_entry_id provided."`. The Python client always
/// seeds `"0-0"` (`_functions.py` `pop_function_call_outputs`, `parallel_map.py`
/// `get_all_outputs`); we match it for every poll so the indexed `get` path works
/// and the unfiltered `.remote()`/`map` polls stay byte-compatible with Python.
const LAST_ENTRY_ID_INITIAL: &str = "0-0";
/// Default safety cap on total wall-clock time spent waiting for a function
/// output. Used by [`ModalClient::invoke_cbor`]/[`invoke_raw`] (ordinary calls).
/// The RUN path overrides this with [`invoke_cbor_with_deadline`] because its
/// first invocation triggers a cold in-body `cargo build` that can run for many
/// minutes — the client must poll at least as long as the function's own
/// container timeout, not give up at the default.
const DEFAULT_INVOKE_DEADLINE: Duration = Duration::from_secs(600);

/// A decoded function output plus the wire format it arrived in.
#[derive(Debug, Clone)]
pub struct Invocation {
    /// Raw result bytes from inline data or a downloaded blob.
    pub data: Vec<u8>,
    /// The wire format of `data` (`DATA_FORMAT_CBOR` for our recipe).
    pub data_format: DataFormat,
}

impl Invocation {
    /// Decode the output as CBOR into `T`. Errors if the output was not CBOR.
    pub fn decode_cbor<T: DeserializeOwned>(&self) -> Result<T> {
        if self.data_format != DataFormat::Cbor {
            return Err(Error::codec(format!(
                "expected CBOR output, got {}",
                self.data_format.as_str_name()
            )));
        }
        codec::decode(&self.data)
    }
}

/// Build the `FunctionMap` request (api.proto) — pure, no I/O.
///
/// The single builder for ALL THREE invoke call-shapes (the `function_call_type` +
/// `function_call_invocation_type` + `pipelined_inputs` distinguish them):
/// - unary+sync = `.remote()` (one pipelined input),
/// - unary+async = `.spawn()` (one pipelined input),
/// - map+sync = `.map()` (EMPTY pipelined — the MAP call opens empty).
pub(crate) fn build_function_map_request(
    function_id: &str,
    call_type: FunctionCallType,
    invocation_type: FunctionCallInvocationType,
    pipelined: Vec<FunctionPutInputsItem>,
) -> FunctionMapRequest {
    FunctionMapRequest {
        function_id: function_id.to_string(),
        function_call_type: call_type as i32,
        function_call_invocation_type: invocation_type as i32,
        pipelined_inputs: pipelined,
        ..Default::default()
    }
}

/// Build the `FunctionPutInputs` request (api.proto) — pure, no I/O.
///
/// Shared by the fix-#3 fallback enqueue (`.remote()`/`.spawn()`, one input) and the
/// `.map()` fan-out (N inputs, each carrying its `idx`).
pub(crate) fn build_function_put_inputs_request(
    function_id: &str,
    function_call_id: &str,
    inputs: Vec<FunctionPutInputsItem>,
) -> FunctionPutInputsRequest {
    FunctionPutInputsRequest {
        function_id: function_id.to_string(),
        function_call_id: function_call_id.to_string(),
        inputs,
    }
}

/// Clearing a call expires the entire output channel, including unread pages.
pub(crate) enum OutputPoll {
    Unary(Option<i32>),
    Indexed(i32),
    Map(i32),
    AcknowledgeMap,
}

pub(crate) fn build_function_get_outputs_request(
    function_call_id: &str,
    last_entry_id: String,
    poll: OutputPoll,
) -> FunctionGetOutputsRequest {
    let (index, max_values, clear_on_success, timeout) = match poll {
        OutputPoll::Unary(index) => (index, 1, true, OUTPUTS_TIMEOUT_SECS),
        OutputPoll::Indexed(index) => (Some(index), 1, false, OUTPUTS_TIMEOUT_SECS),
        OutputPoll::Map(n) => (None, n, false, OUTPUTS_TIMEOUT_SECS),
        OutputPoll::AcknowledgeMap => (None, 0, true, 0.0),
    };
    FunctionGetOutputsRequest {
        function_call_id: function_call_id.to_string(),
        max_values,
        timeout,
        last_entry_id,
        clear_on_success,
        start_idx: index,
        end_idx: index,
        ..Default::default()
    }
}

async fn bounded<T>(
    deadline: Duration,
    op: impl std::future::Future<Output = Result<T>>,
) -> Result<T> {
    tokio::time::timeout(deadline, Box::pin(op))
        .await
        .map_err(|_| {
            Error::deadline(format!(
                "no output within {deadline:?}, remote work may still be running"
            ))
        })?
}

impl ModalClient {
    /// Invoke `function_id` with CBOR-encoded `args` (a serializable positional
    /// tuple) and `kwargs` (a serializable map), returning the decoded result `R`.
    ///
    /// Encodes `(args, kwargs)` as CBOR, drives the
    /// `FunctionMap` → `FunctionPutInputs` (fix #3) → `FunctionGetOutputs` path,
    /// and decodes the CBOR output. A terminal remote failure surfaces as
    /// [`Error::Build`] carrying the function's `exception`/`traceback` or
    /// [`Error::Handler`] for the Rust adapter's tagged failure.
    pub async fn invoke_cbor<A, K, R>(
        &mut self,
        function_id: &str,
        args: &A,
        kwargs: &K,
    ) -> Result<R>
    where
        A: Serialize,
        K: Serialize,
        R: DeserializeOwned,
    {
        self.invoke_cbor_with_deadline(function_id, args, kwargs, DEFAULT_INVOKE_DEADLINE)
            .await
    }

    /// Like [`invoke_cbor`](Self::invoke_cbor) but with an explicit wall-clock
    /// `deadline` for enqueue and output polling. The RUN path passes its function's
    /// container timeout here so the client keeps polling while the cold in-body
    /// `cargo build` runs (the default 600s is far too short for a first build).
    pub async fn invoke_cbor_with_deadline<A, K, R>(
        &mut self,
        function_id: &str,
        args: &A,
        kwargs: &K,
        deadline: Duration,
    ) -> Result<R>
    where
        A: Serialize,
        K: Serialize,
        R: DeserializeOwned,
    {
        let payload = (args, kwargs);
        let encoded = codec::encode(&payload)?;
        let invocation = self
            .invoke_raw_with_deadline(function_id, encoded, deadline)
            .await?;
        invocation.decode_cbor()
    }

    /// Low-level invoke: enqueue already-CBOR-encoded `(args, kwargs)` bytes and
    /// return the raw [`Invocation`] (bytes + format) without decoding.
    ///
    /// Arguments above the function's inline limit are uploaded before submission.
    pub async fn invoke_raw(
        &mut self,
        function_id: &str,
        args_serialized: Vec<u8>,
    ) -> Result<Invocation> {
        self.invoke_raw_with_deadline(function_id, args_serialized, DEFAULT_INVOKE_DEADLINE)
            .await
    }

    /// Like [`invoke_raw`](Self::invoke_raw) but with an explicit enqueue and poll
    /// `deadline` (see [`invoke_cbor_with_deadline`](Self::invoke_cbor_with_deadline)).
    pub async fn invoke_raw_with_deadline(
        &mut self,
        function_id: &str,
        args_serialized: Vec<u8>,
        deadline: Duration,
    ) -> Result<Invocation> {
        bounded(
            deadline,
            self.invoke_inner(function_id, args_serialized, deadline),
        )
        .await
    }

    async fn invoke_inner(
        &mut self,
        function_id: &str,
        args_serialized: Vec<u8>,
        deadline: Duration,
    ) -> Result<Invocation> {
        let invocation = FunctionCallInvocationType::Sync;
        let item = self
            .input_item(function_id, invocation, 0, args_serialized)
            .await?;

        // Steps 1+2 — UNARY+SYNC FunctionMap with the input pipelined, then the fix-#3
        // FunctionPutInputs fallback when the server did not enqueue it. See
        // [`ModalClient::enqueue_pipelined`] for transport retry semantics.
        let call = self
            .enqueue_pipelined(function_id, invocation, item)
            .await?;

        // Step 3 — poll FunctionGetOutputs until the result arrives. When the server
        // delegated this call's retries to the client, failed attempts are retried
        // here first.
        match call.client_retries {
            None => {
                self.poll_outputs_indexed(&call.function_call_id, None, deadline)
                    .await
            }
            Some(retries) => {
                self.poll_with_client_retries(&call.function_call_id, &retries, deadline)
                    .await
            }
        }
    }

    /// Long-poll `FunctionGetOutputs` (api.proto:4247), advancing `last_entry_id`,
    /// until an output for the call arrives; decode its terminal `GenericResult`.
    /// Gives up after `deadline` wall-clock with a deadline error.
    ///
    /// `index` selects WHICH output:
    /// - `None` — read the next available output, unfiltered (the single-input
    ///   `.remote()` case: one input at `idx 0`, exactly as before this refactor).
    /// - `Some(i)` — request ONLY index `i` (`start_idx == end_idx == i`, per the
    ///   Python per-index pop) and assert the returned `item.idx == i` before
    ///   decoding (the `FunctionCall::get`-by-call case).
    async fn poll_outputs_indexed(
        &mut self,
        function_call_id: &str,
        index: Option<i32>,
        deadline: Duration,
    ) -> Result<Invocation> {
        let started = std::time::Instant::now();
        let mut last_entry_id = LAST_ENTRY_ID_INITIAL.to_string();
        let (result, data_format) = self
            .next_output(
                function_call_id,
                index,
                &[],
                started,
                deadline,
                &mut last_entry_id,
            )
            .await?;
        self.read_invocation(
            result,
            data_format,
            "function call",
            deadline.saturating_sub(started.elapsed()),
        )
        .await
    }

    /// Wait for a SYNC call's result, retrying its input the way the official client
    /// does when the server delegates retries (`_Invocation.run_function`):
    ///
    /// - `SUCCESS` and `TERMINATED` end the call.
    /// - `INTERNAL_FAILURE` (the server lost the input, or its worker was preempted)
    ///   is retried at once and does not use up the policy's retries.
    /// - Any other failure waits out the policy's next delay and is retried, until
    ///   the policy's retries are used up; then that failure is the call's result.
    ///
    /// `deadline` bounds the whole call, every attempt and wait included.
    async fn poll_with_client_retries(
        &mut self,
        function_call_id: &str,
        retries: &ClientRetries,
        deadline: Duration,
    ) -> Result<Invocation> {
        let started = std::time::Instant::now();
        let mut last_entry_id = LAST_ENTRY_ID_INITIAL.to_string();
        let expected = [retries.input_jwt.clone()];
        let mut delays = RetryDelays::new(retries.policy);

        let (result, data_format) = loop {
            let (result, data_format) = self
                .next_output(
                    function_call_id,
                    Some(0),
                    &expected,
                    started,
                    deadline,
                    &mut last_entry_id,
                )
                .await?;

            let status = GenericStatus::try_from(result.status).unwrap_or(GenericStatus::Failure);
            if matches!(status, GenericStatus::Success | GenericStatus::Terminated) {
                break (result, data_format);
            }
            if status != GenericStatus::InternalFailure {
                match delays.next_delay() {
                    // A retry that could not start before the deadline is not worth
                    // waiting for: the failure in hand is the call's result.
                    Some(delay) if started.elapsed() + delay <= deadline => {
                        tokio::time::sleep(delay).await;
                    }
                    _ => break (result, data_format),
                }
            }

            let req = build_function_retry_inputs_request(retries);
            self.retry_rpc("function_retry_inputs", req, |mut stub, req| async move {
                stub.function_retry_inputs(req).await
            })
            .await?;
        };
        self.read_invocation(
            result,
            data_format,
            "function call",
            deadline.saturating_sub(started.elapsed()),
        )
        .await
    }

    /// Long-poll until the call has an output whose result is finished, and return
    /// that result undecoded. `input_jwts` is passed through to the poll (see
    /// [`ModalClient::poll_one_output`]). Gives up once `deadline` has passed since
    /// `started`.
    async fn next_output(
        &mut self,
        function_call_id: &str,
        index: Option<i32>,
        input_jwts: &[String],
        started: std::time::Instant,
        deadline: Duration,
        last_entry_id: &mut String,
    ) -> Result<(GenericResult, DataFormat)> {
        loop {
            if started.elapsed() > deadline {
                return Err(Error::deadline(format!(
                    "function call {function_call_id} produced no output within {}s",
                    deadline.as_secs()
                )));
            }

            // Pure read with a last_entry_id cursor — a transient reset retries the
            // single poll window rather than failing the whole invoke (analogous to
            // the image-build poll reconnect). The shared helper advances the cursor.
            let poll = match index {
                Some(i) if input_jwts.is_empty() => OutputPoll::Indexed(i),
                _ => OutputPoll::Unary(index),
            };
            let resp = self
                .poll_one_output(function_call_id, last_entry_id, poll, input_jwts)
                .await?;

            if let Some(item) = resp.outputs.into_iter().next() {
                // When a specific index was requested, defensively ignore any output
                // for a different index (the server should already filter via
                // start_idx/end_idx, but keep the cursor advancing and re-poll).
                if let Some(want) = index {
                    if item.idx != want {
                        continue;
                    }
                }
                let data_format =
                    DataFormat::try_from(item.data_format).unwrap_or(DataFormat::Unspecified);
                let result = item.result.ok_or_else(|| {
                    Error::build("FunctionGetOutputs item had no result".to_string())
                })?;
                // A finished output with UNSPECIFIED status is unexpected; treat as
                // pending and keep polling rather than mis-decoding.
                if result_status(Some(&result)) != ResultState::Pending {
                    return Ok((result, data_format));
                }
            }
            // No output this window (and num_unfinished_inputs > 0) — keep polling.
        }
    }

    /// Enqueue ONE input (fire-and-forget) and return its `function_call_id`
    /// IMMEDIATELY, WITHOUT polling for the output. CBOR-encodes `(args, kwargs)`,
    /// then defers to [`spawn_raw`](Self::spawn_raw).
    ///
    /// Mirrors Python `Function.spawn` (_functions.py:1860) →
    /// `_Invocation.create(..., ASYNC)` (_functions.py:134): a UNARY `FunctionMap`
    /// with `function_call_invocation_type = ASYNC` and the input pipelined, then
    /// `_FunctionCall._new_hydrated(invocation.function_call_id, ...)` — no wait.
    pub async fn spawn_cbor<A, K>(
        &mut self,
        function_id: &str,
        args: &A,
        kwargs: &K,
    ) -> Result<String>
    where
        A: Serialize,
        K: Serialize,
    {
        let encoded = codec::encode(&(args, kwargs))?;
        self.spawn_raw(function_id, encoded).await
    }

    /// Low-level fire-and-forget enqueue: send already-CBOR-encoded
    /// `(args, kwargs)` bytes as ONE input and return the `function_call_id` without
    /// polling. Reuses the `.remote()` step-1 (`FunctionMap`) + step-2 (fix-#3
    /// `FunctionPutInputs` fallback) enqueue, but DROPS the output poll.
    ///
    /// Unlike `.remote()` it sends `FunctionCallInvocationType::Async` (Python
    /// `spawn` does the same, _functions.py:1878) — the client will not hold a sync
    /// poll open; the result is fetched later via
    /// [`get_by_call_cbor`](Self::get_by_call_cbor).
    pub async fn spawn_raw(
        &mut self,
        function_id: &str,
        args_serialized: Vec<u8>,
    ) -> Result<String> {
        let invocation = FunctionCallInvocationType::Async;
        let item = self
            .input_item(function_id, invocation, 0, args_serialized)
            .await?;

        // Steps 1+2 — UNARY+ASYNC FunctionMap with the input pipelined, then the
        // fix-#3 FunctionPutInputs fallback. Same shared sequence as `.remote()` but
        // ASYNC (Python `spawn`, _functions.py:1878); see
        // [`ModalClient::enqueue_pipelined`] for transport retry semantics.
        let function_call_id = self
            .enqueue_pipelined(function_id, invocation, item)
            .await?
            .function_call_id;

        // Step 3 — return the call id. Do NOT poll (fire-and-forget).
        Ok(function_call_id)
    }

    /// Poll `FunctionGetOutputs` for an already-known `function_call_id`, returning
    /// the output at `index` decoded into `R` (CBOR). Mirrors Python
    /// `FunctionCall.get` (_functions.py:1959) → `poll_function(timeout, index)`.
    pub async fn get_by_call_cbor<R: DeserializeOwned>(
        &mut self,
        function_call_id: &str,
        index: i32,
        deadline: Duration,
    ) -> Result<R> {
        self.get_by_call_raw(function_call_id, index, deadline)
            .await?
            .decode_cbor()
    }

    /// Like [`get_by_call_cbor`](Self::get_by_call_cbor) but returns the raw
    /// [`Invocation`] (bytes + format) without decoding. Delegates to
    /// [`poll_outputs_indexed`](Self::poll_outputs_indexed) with `Some(index)` so
    /// the request carries `start_idx == end_idx == index` (the per-index get).
    pub async fn get_by_call_raw(
        &mut self,
        function_call_id: &str,
        index: i32,
        deadline: Duration,
    ) -> Result<Invocation> {
        bounded(
            deadline,
            self.poll_outputs_indexed(function_call_id, Some(index), deadline),
        )
        .await
    }

    /// Request cancellation of a spawned call. Terminating its containers may
    /// interrupt unrelated inputs. An acknowledgment can race with completion.
    pub async fn cancel_function_call(
        &self,
        function_call_id: &str,
        terminate_containers: bool,
    ) -> Result<()> {
        let req = crate::proto::api::FunctionCallCancelRequest {
            function_call_id: function_call_id.to_owned(),
            terminate_containers,
            function_id: None,
        };
        self.retry_rpc("function_call_cancel", req, |mut stub, req| async move {
            stub.function_call_cancel(req).await
        })
        .await
    }

    /// Fan-out N inputs under ONE map call and return their decoded envelopes in
    /// INPUT ORDER. Each `inputs[i]` is the `(args, kwargs)` for input ordinal `i`;
    /// the ordinal becomes the `FunctionPutInputsItem.idx`, which is the ordering
    /// key the server tags each output with.
    ///
    /// Mirrors Python `_map_invocation` (parallel_map.py:361): a `FunctionMap`
    /// (`function_call_type = MAP`) opens the call EMPTY, then `FunctionPutInputs`
    /// enqueues the inputs each carrying its `idx`, then `FunctionGetOutputs` is
    /// polled and outputs are reordered by `item.idx`. When the server delegates
    /// retries, each input has its own backoff timer. Other inputs can complete
    /// during that wait. All attempts share `deadline`. The first terminal
    /// failure ends the map (`return_exceptions = false`).
    pub async fn map_cbor<A, K, R>(
        &mut self,
        function_id: &str,
        inputs: &[(A, K)],
        deadline: Duration,
    ) -> Result<Vec<R>>
    where
        A: Serialize,
        K: Serialize,
        R: DeserializeOwned,
    {
        if inputs.is_empty() {
            return Ok(Vec::new());
        }
        let started = tokio::time::Instant::now();
        let (call_id, results) = bounded(
            deadline,
            self.map_inner(function_id, inputs, started, deadline),
        )
        .await?;

        // Match Python's final zero-wait acknowledgement. Cleanup must not
        // discard decoded results or keep the caller past its wait budget.
        let remaining = deadline.saturating_sub(started.elapsed());
        if !remaining.is_zero() {
            let req = build_function_get_outputs_request(
                &call_id,
                LAST_ENTRY_ID_INITIAL.to_owned(),
                OutputPoll::AcknowledgeMap,
            );
            let ack = self.retry_rpc("function_get_outputs", req, |mut stub, req| async move {
                stub.function_get_outputs(req).await
            });
            let _ = tokio::time::timeout(remaining.min(Duration::from_secs(1)), ack).await;
        }
        Ok(results)
    }

    async fn map_inner<A, K, R>(
        &mut self,
        function_id: &str,
        inputs: &[(A, K)],
        started: tokio::time::Instant,
        deadline: Duration,
    ) -> Result<(String, Vec<R>)>
    where
        A: Serialize,
        K: Serialize,
        R: DeserializeOwned,
    {
        let n = inputs.len();

        // Steps 1-3 — open a SYNC MAP call and enqueue all N inputs (the input
        // ordinal IS the ordering key the server tags each output with).
        let (function_call_id, mut retries) = self
            .open_map_and_enqueue(function_id, FunctionCallInvocationType::Sync, inputs)
            .await?;

        // Step 4 — collect N outputs, reorder by idx (BTreeMap keyed on the input
        // ordinal). Same long-poll loop / cursor / retry as `poll_outputs_indexed`,
        // but unfiltered and batched (max_values = N), fail-fast on any failure.
        let mut got: std::collections::BTreeMap<i32, R> = std::collections::BTreeMap::new();
        let mut last_entry_id = LAST_ENTRY_ID_INITIAL.to_string();
        while got.len() < n {
            if started.elapsed() > deadline {
                return Err(Error::deadline(format!(
                    "map call {function_call_id} produced {} of {n} outputs within {}s",
                    got.len(),
                    deadline.as_secs()
                )));
            }
            retries.send_due(self, started, deadline).await?;
            let tokens = retries.waiting_tokens();
            let poll = self.poll_one_output(
                &function_call_id,
                &mut last_entry_id,
                OutputPoll::Map(n as i32),
                &tokens,
            );
            let resp = match retries.next_retry_at() {
                None => poll.await?,
                Some(at) if tokens.is_empty() => {
                    // Every unfinished input is waiting for its retry.
                    tokio::time::sleep_until(at).await;
                    continue;
                }
                Some(at) => {
                    // Poll other inputs during backoff. A map read never clears
                    // outputs and advances the cursor only on a complete reply.
                    match tokio::time::timeout_at(at, poll).await {
                        Ok(response) => response?,
                        Err(_) => continue,
                    }
                }
            };

            for item in resp.outputs {
                let data_format =
                    DataFormat::try_from(item.data_format).unwrap_or(DataFormat::Unspecified);
                let result = item.result.ok_or_else(|| {
                    Error::build("FunctionGetOutputs item had no result".to_string())
                })?;
                let state = result_status(Some(&result));
                if state == ResultState::Pending
                    || !retries.is_final(
                        item.idx,
                        item.retry_count,
                        state,
                        deadline.saturating_sub(started.elapsed()),
                    )
                {
                    continue;
                }
                let inv = self
                    .read_invocation(
                        result,
                        data_format,
                        "map function call",
                        deadline.saturating_sub(started.elapsed()),
                    )
                    .await?;
                got.insert(item.idx, inv.decode_cbor()?);
            }
        }

        // Step 5 — reassemble in input order (idx 0..N).
        Ok((function_call_id, reassemble_in_order(got, n)?))
    }

    /// Open a MAP call and enqueue all N inputs under it, returning the
    /// `function_call_id` WITHOUT polling any output. Shared by the
    /// result-collecting [`map_cbor`](Self::map_cbor) (`Sync`) and the
    /// fire-and-forget [`spawn_map_cbor`](Self::spawn_map_cbor) (`Async`); the only
    /// difference between the two map families is the invocation type and whether the
    /// caller then polls.
    ///
    /// Mirrors the open+enqueue head of Python `_map_invocation`
    /// (parallel_map.py:371-378): a `FunctionMap` (`function_call_type = MAP`) opens
    /// the call EMPTY, then one `FunctionPutInputs` enqueues all N inputs each
    /// carrying its sequential `idx`. (The MAP open deliberately does NOT take the
    /// `enqueue_pipelined` fix-#3 path — it opens with no inputs.)
    async fn open_map_and_enqueue<A, K>(
        &mut self,
        function_id: &str,
        invocation_type: FunctionCallInvocationType,
        inputs: &[(A, K)],
    ) -> Result<(String, MapRetries)>
    where
        A: Serialize,
        K: Serialize,
    {
        let n = inputs.len();
        // Prepare each input before opening the call. A failed upload must
        // leave no map awaiting inputs on the server.
        let mut items = Vec::with_capacity(n);
        for (i, (args, kwargs)) in inputs.iter().enumerate() {
            let encoded = codec::encode(&(args, kwargs))?;
            items.push(
                self.input_item(function_id, invocation_type, i as i32, encoded)
                    .await?,
            );
        }

        // Step 2 — open the MAP call EMPTY.
        let map_req =
            build_function_map_request(function_id, FunctionCallType::Map, invocation_type, vec![]);
        let map = self
            .retry_rpc("function_map", map_req, |mut stub, req| async move {
                stub.function_map(req).await
            })
            .await?;
        let function_call_id = map.function_call_id;
        if function_call_id.is_empty() {
            return Err(Error::build(
                "FunctionMap (MAP) returned an empty function_call_id".to_string(),
            ));
        }

        let mut retries = MapRetries::new(
            invocation_type == FunctionCallInvocationType::Sync && map.sync_client_retries_enabled,
            map.retry_policy,
            map.function_call_jwt,
            &items,
        );
        let put_req = build_function_put_inputs_request(function_id, &function_call_id, items);
        let put = self
            .retry_rpc("function_put_inputs", put_req, |mut stub, req| async move {
                stub.function_put_inputs(req).await
            })
            .await?;
        if put.inputs.len() < n {
            return Err(Error::build(format!(
                "FunctionPutInputs accepted {} of {n} inputs (input queue full?)",
                put.inputs.len()
            )));
        }
        retries.accept(put.inputs)?;
        Ok((function_call_id, retries))
    }

    /// Fire-and-forget fan-out: open a MAP call and enqueue all N inputs, returning
    /// the map call's `function_call_id` IMMEDIATELY — WITHOUT polling any output.
    /// The fan-out runs on Modal regardless; results are not collected.
    ///
    /// This is the map-family analogue of [`spawn_cbor`](Self::spawn_cbor) (one
    /// input) for N inputs. Mirrors Python `Function.spawn_map` /
    /// `_spawn_map_invocation` (parallel_map.py:290): an `Async` MAP call whose
    /// inputs are created, then the call exits without waiting for the map to
    /// complete. Returns `(function_call_id, n)` so the caller can record the call
    /// and how many inputs were enqueued.
    pub async fn spawn_map_cbor<A, K>(
        &mut self,
        function_id: &str,
        inputs: &[(A, K)],
    ) -> Result<(String, usize)>
    where
        A: Serialize,
        K: Serialize,
    {
        let n = inputs.len();
        if n == 0 {
            return Err(Error::invalid(
                "spawn_map called with zero inputs".to_string(),
            ));
        }
        let (function_call_id, _) = self
            .open_map_and_enqueue(function_id, FunctionCallInvocationType::Async, inputs)
            .await?;
        Ok((function_call_id, n))
    }
}

// The adapter controls repr(exc). Inspect the failed result only after retry
// handling, never normal response data or arbitrary traceback text.
pub(crate) fn invocation_failure(
    context: &str,
    status: GenericStatus,
    result: &GenericResult,
) -> Error {
    if status == GenericStatus::Failure {
        if let Some(raw) = result
            .exception
            .strip_prefix("modal-rust:function-error:v1:")
        {
            return Error::Handler(raw.to_owned());
        }
    }
    Error::build(crate::ops::describe_failure(context, status, result))
}

/// Reassemble a by-`idx` output map into a `Vec` in INPUT ORDER (idx `0..n`).
///
/// The ordering guarantee of [`ModalClient::map_cbor`] lives here: outputs arrive
/// tagged with their input ordinal (`FunctionGetOutputsItem.idx`) in COMPLETION
/// order, are accumulated into a `BTreeMap<idx, R>`, then popped `0,1,..,n-1`. This
/// is the Rust-`Vec` form of Python's reorder buffer (parallel_map.py:556-577).
///
/// Returns an error (rather than panicking) if any index in `0..n` is missing — a
/// defensive guard; `map_cbor` only calls this once `got.len() == n`.
fn reassemble_in_order<R>(mut got: std::collections::BTreeMap<i32, R>, n: usize) -> Result<Vec<R>> {
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        match got.remove(&(i as i32)) {
            Some(v) => out.push(v),
            None => {
                return Err(Error::build(format!(
                    "map output reassembly is missing index {i} of {n}"
                )))
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proto::api::{function_input::ArgsOneof, FunctionInput};
    use std::collections::HashMap;

    #[tokio::test]
    async fn only_a_tagged_failure_identifies_a_rust_handler_error() {
        use crate::proto::api::generic_result::DataOneof;
        let mock = modal_rust_testkit::MockModal::start().await.unwrap();
        let config = crate::ModalConfig {
            server_url: mock.url(),
            ..crate::ModalConfig::from_credentials("ak-mock", "as-mock").unwrap()
        };
        let client = ModalClient::from_config(config).await.unwrap();
        let marker = "modal-rust:function-error:v1:opaque";
        let result = GenericResult {
            status: GenericStatus::Success as i32,
            data_oneof: Some(DataOneof::Data(codec::encode(&marker).unwrap())),
            exception: marker.into(),
            ..Default::default()
        };
        let success = client
            .read_invocation(
                result.clone(),
                DataFormat::Cbor,
                "function call",
                Duration::from_secs(5),
            )
            .await
            .unwrap();
        assert_eq!(success.decode_cbor::<String>().unwrap(), marker);
        for (status, exception) in [
            (GenericStatus::Terminated, marker.to_owned()),
            (GenericStatus::Failure, format!("RuntimeError('{marker}')")),
        ] {
            let failure = GenericResult {
                status: status as i32,
                exception,
                ..result.clone()
            };
            assert!(matches!(
                client
                    .read_invocation(
                        failure,
                        DataFormat::Cbor,
                        "function call",
                        Duration::from_secs(5)
                    )
                    .await,
                Err(Error::Build(_))
            ));
        }
    }

    #[test]
    fn invocation_decode_rejects_non_cbor() {
        let inv = Invocation {
            data: vec![1, 2, 3],
            data_format: DataFormat::Pickle,
        };
        let decoded: Result<i64> = inv.decode_cbor();
        assert!(decoded.is_err());
    }

    #[test]
    fn invocation_round_trips_cbor_payload() {
        // Mirror an echo handler returning the args tuple.
        let mut payload = HashMap::new();
        payload.insert("hi".to_string(), 1_i64);
        let encoded = codec::encode(&payload).expect("encode");
        let inv = Invocation {
            data: encoded,
            data_format: DataFormat::Cbor,
        };
        let decoded: HashMap<String, i64> = inv.decode_cbor().expect("decode");
        assert_eq!(decoded.get("hi"), Some(&1));
    }

    #[test]
    fn reassemble_orders_by_idx_regardless_of_completion_order() {
        // Outputs arrive in COMPLETION order (here: 2, 0, 3, 1) tagged with their
        // input ordinal; reassembly must yield INPUT order 0,1,2,3. This is the
        // core `map` ordering invariant.
        let mut got = std::collections::BTreeMap::new();
        got.insert(2_i32, "c");
        got.insert(0_i32, "a");
        got.insert(3_i32, "d");
        got.insert(1_i32, "b");
        let ordered = reassemble_in_order(got, 4).expect("complete");
        assert_eq!(ordered, vec!["a", "b", "c", "d"]);
    }

    #[test]
    fn reassemble_single_input() {
        let mut got = std::collections::BTreeMap::new();
        got.insert(0_i32, 42_i64);
        assert_eq!(reassemble_in_order(got, 1).expect("complete"), vec![42]);
    }

    #[test]
    fn reassemble_empty_is_empty() {
        let got: std::collections::BTreeMap<i32, i64> = std::collections::BTreeMap::new();
        assert!(reassemble_in_order(got, 0).expect("complete").is_empty());
    }

    #[test]
    fn reassemble_missing_index_errors_not_panics() {
        // idx 1 missing out of 3 — defensive error, never a panic.
        let mut got = std::collections::BTreeMap::new();
        got.insert(0_i32, "a");
        got.insert(2_i32, "c");
        let err = reassemble_in_order(got, 3).unwrap_err();
        assert!(format!("{err}").contains("missing index 1 of 3"));
    }

    fn input_item(idx: i32) -> FunctionPutInputsItem {
        FunctionPutInputsItem {
            idx,
            input: Some(FunctionInput {
                data_format: DataFormat::Cbor as i32,
                final_input: false,
                method_name: None,
                args_oneof: Some(ArgsOneof::Args(vec![1, 2, 3])),
            }),
            ..Default::default()
        }
    }

    #[test]
    fn build_function_map_request_three_call_shapes() {
        // remote = unary + sync, one pipelined input.
        let remote = build_function_map_request(
            "fu-1",
            FunctionCallType::Unary,
            FunctionCallInvocationType::Sync,
            vec![input_item(0)],
        );
        assert_eq!(remote.function_id, "fu-1");
        assert_eq!(remote.function_call_type, FunctionCallType::Unary as i32);
        assert_eq!(
            remote.function_call_invocation_type,
            FunctionCallInvocationType::Sync as i32
        );
        assert_eq!(remote.pipelined_inputs.len(), 1);

        // spawn = unary + ASYNC, one pipelined input (the spawn invariant).
        let spawn = build_function_map_request(
            "fu-1",
            FunctionCallType::Unary,
            FunctionCallInvocationType::Async,
            vec![input_item(0)],
        );
        assert_eq!(
            spawn.function_call_invocation_type,
            FunctionCallInvocationType::Async as i32
        );
        assert_eq!(spawn.pipelined_inputs.len(), 1);

        // map = MAP + sync, EMPTY pipelined (the MAP call opens empty).
        let map = build_function_map_request(
            "fu-1",
            FunctionCallType::Map,
            FunctionCallInvocationType::Sync,
            vec![],
        );
        assert_eq!(map.function_call_type, FunctionCallType::Map as i32);
        assert!(
            map.pipelined_inputs.is_empty(),
            "MAP opens with empty pipelined_inputs"
        );
    }

    #[test]
    fn build_function_put_inputs_request_carries_inputs() {
        let items = vec![input_item(0), input_item(1)];
        let req = build_function_put_inputs_request("fu-1", "fc-1", items);
        assert_eq!(req.function_id, "fu-1");
        assert_eq!(req.function_call_id, "fc-1");
        assert_eq!(req.inputs.len(), 2);
        assert_eq!(req.inputs[0].idx, 0);
        assert_eq!(req.inputs[1].idx, 1);
    }

    #[test]
    fn build_function_get_outputs_request_index_filter_and_constants() {
        // index=None ⇒ start_idx/end_idx both None (the single-input .remote() shape).
        let unfiltered =
            build_function_get_outputs_request("fc-1", "0-0".to_string(), OutputPoll::Unary(None));
        assert_eq!(unfiltered.function_call_id, "fc-1");
        assert_eq!(unfiltered.max_values, 1);
        assert_eq!(unfiltered.last_entry_id, "0-0");
        assert!(unfiltered.clear_on_success);
        assert_eq!(unfiltered.timeout, OUTPUTS_TIMEOUT_SECS);
        assert_eq!(unfiltered.start_idx, None);
        assert_eq!(unfiltered.end_idx, None);

        // index=Some(i) ⇒ start_idx == end_idx == i (the per-index get path).
        let indexed =
            build_function_get_outputs_request("fc-1", "1-0".to_string(), OutputPoll::Indexed(3));
        assert_eq!(indexed.start_idx, Some(3));
        assert_eq!(indexed.end_idx, Some(3));
        assert_eq!(indexed.last_entry_id, "1-0");
    }
}
