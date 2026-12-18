//! The [`Function`] handle: real in-process `.local()` plus the live
//! `.remote()`/`.spawn()`/`.map()` async RUN-path surface.
//!
//! `.local()` dispatches through the FROZEN [`Registry`](crate::Registry) exactly
//! as the runner would, minus the subprocess: `serde_json::to_vec(&input)` →
//! `(HandlerFn)(&bytes)` → `serde_json::from_slice(&out)`. So
//! `add(AddInput{a:40,b:2})` yields `AddOutput{sum:42}`, identical to the CLI
//! runner.

use crate::{Error, HandlerFn, MapItem, MapOrder, MapStream, Result};
#[cfg(feature = "client")]
use futures_util::Stream;

/// A handle to a single registered entrypoint of an [`App`](crate::App).
///
/// Obtained via [`App::function`](crate::App::function). The handler is resolved
/// at construction (cheap, `Copy`); an unknown name is reported as
/// [`Error::UnknownEntrypoint`] when an operation is actually invoked.
pub struct Function<'a> {
    pub(crate) app: &'a crate::App,
    /// Owned: `App::function` takes `&str`.
    pub(crate) name: String,
    /// `Some` if the entrypoint was found in the registry, `None` if unknown.
    pub(crate) handler: Option<HandlerFn>,
}

impl<'a> Function<'a> {
    /// Run the registered handler IN-PROCESS via the FROZEN [`Registry`](crate::Registry):
    /// serialize `input` to JSON, invoke the [`HandlerFn`], deserialize the JSON
    /// output to `Out`. Zero Modal, zero network. Mirrors Modal Python's
    /// `Function.local()` = `raw_f(*args)`.
    ///
    /// The double JSON round-trip is intentional and correct: input → JSON →
    /// handler's own `codec::decode` → `In`; handler's `codec::encode` → JSON →
    /// `from_slice` → `Out`. This is identical to running the runner without a
    /// subprocess.
    ///
    /// # Errors
    /// - [`Error::UnknownEntrypoint`] if the name is not registered.
    /// - [`Error::Encode`] if `input` fails to serialize to JSON.
    /// - [`Error::Runner`] wrapping any of the five frozen runtime failure kinds
    ///   (handler-side decode of `In`, function body `Err`, encode of `Out`, panic).
    /// - [`Error::Decode`] if the handler's JSON output does not match `Out`.
    pub fn local<In, Out>(&self, input: In) -> Result<Out>
    where
        In: serde::Serialize,
        Out: serde::de::DeserializeOwned,
    {
        let handler = self.handler.ok_or_else(|| self.unknown())?;
        let bytes = serde_json::to_vec(&input).map_err(Error::Encode)?;
        let out = handler(&bytes).map_err(Error::Runner)?;
        serde_json::from_slice(&out).map_err(Error::Decode)
    }

    /// Run the function body REMOTELY on Modal (the RUN path), returning the typed
    /// output with the SAME semantics as [`Function::local`].
    ///
    /// Requires a connected App ([`App::connect`](crate::App::connect)) — otherwise
    /// [`Error::NotConnected`]. On first call the App ensures the wrapper function
    /// exists for this entrypoint's effective config (uploads the source crate as a
    /// mount, builds the run image, creates + publishes the FILE-mode function);
    /// later calls to the same entrypoint with the same config reuse the memoized
    /// `function_id`. The user's Rust crate is `cargo build`-ed IN THE FUNCTION
    /// BODY at invoke time (the run boundary), then `modal_runner` execs the
    /// registered handler and emits the same JSON envelope `.local()` produces.
    ///
    /// # Errors
    /// - [`Error::NotConnected`] if the App was not connected.
    /// - [`Error::Encode`] if `input` fails to serialize to JSON.
    /// - [`Error::Sdk`] for any control-plane / upload / build / invoke failure
    ///   (including a remote `cargo build` failure, surfaced with its traceback).
    /// - [`Error::Runner`] wrapping the frozen five-kind taxonomy (identical to
    ///   `.local()`) when the handler itself reports a structured failure.
    /// - [`Error::Decode`] if the envelope / output does not match `Out`.
    #[cfg(feature = "client")]
    pub async fn remote<In, Out>(&self, input: In) -> Result<Out>
    where
        In: serde::Serialize,
        Out: serde::de::DeserializeOwned,
    {
        let input_json = serde_json::to_string(&input).map_err(Error::Encode)?;
        let envelope = self.app.remote_invoke(&self.name, input_json).await?;
        crate::remote::parse_envelope::<Out>(&envelope)
    }

    /// LIGHT-build stub for [`remote`](Function::remote): without the `client`
    /// feature the gRPC client is absent, so `.remote()` returns a clear error.
    /// The signature + generic bounds match the real method so a default-features
    /// user crate still type-checks `app.fn(..).remote()`.
    #[cfg(not(feature = "client"))]
    pub async fn remote<In, Out>(&self, _input: In) -> Result<Out>
    where
        In: serde::Serialize,
        Out: serde::de::DeserializeOwned,
    {
        Err(Error::client_feature(".remote()"))
    }

    /// Fire-and-forget spawn (the RUN path): enqueue ONE input on Modal and return
    /// a [`FunctionCall`] handle carrying the `function_call_id` IMMEDIATELY, without
    /// waiting for the output. Fetch the result later with [`FunctionCall::get`].
    ///
    /// Mirrors Modal Python's `Function.spawn`. The FIRST spawn on a fresh App
    /// ensures a config-keyed wrapper function exists (upload + create + publish),
    /// exactly as `.remote()`; the spawned input pays the cold in-body `cargo build`
    /// when its container first handles it (covered by the `get` poll deadline).
    ///
    /// # Errors
    /// - [`Error::NotConnected`] if the App was not connected.
    /// - [`Error::Encode`] if `input` fails to serialize to JSON.
    /// - [`Error::Sdk`] for any control-plane / upload / enqueue failure.
    #[cfg(feature = "client")]
    pub async fn spawn<In>(&self, input: In) -> Result<FunctionCall<'a>>
    where
        In: serde::Serialize,
    {
        let input_json = serde_json::to_string(&input).map_err(Error::Encode)?;
        let (function_call_id, default_timeout) =
            self.app.remote_spawn(&self.name, input_json).await?;
        Ok(FunctionCall {
            app: self.app,
            function_call_id,
            default_timeout,
        })
    }

    /// LIGHT-build stub for [`spawn`](Function::spawn).
    #[cfg(not(feature = "client"))]
    pub async fn spawn<In>(&self, _input: In) -> Result<FunctionCall<'a>>
    where
        In: serde::Serialize,
    {
        Err(Error::client_feature(".spawn()"))
    }

    /// Fan-out over many inputs (the RUN path): enqueue N inputs under ONE map call
    /// and collect the N typed outputs in INPUT ORDER (Modal tags each output with
    /// its input ordinal; the SDK reassembles by ordinal), running across containers
    /// in parallel. Each output decodes with the SAME semantics as
    /// [`Function::local`]/[`Function::remote`].
    ///
    /// A handler failure after retries or a transport error stops collection.
    /// Other runner errors are decoded in input order after collection.
    ///
    /// # Errors
    /// - [`Error::NotConnected`] if the App was not connected.
    /// - [`Error::Encode`] if any input fails to serialize to JSON.
    /// - [`Error::Sdk`] for any control-plane / upload / enqueue / poll failure.
    /// - [`Error::Runner`] / [`Error::Decode`] per output, identical to `.remote()`.
    #[cfg(feature = "client")]
    pub async fn map<In, Out, I>(&self, inputs: I) -> Result<Vec<Out>>
    where
        In: serde::Serialize,
        Out: serde::de::DeserializeOwned,
        I: IntoIterator<Item = In>,
    {
        let inputs_json = inputs
            .into_iter()
            .map(|i| serde_json::to_string(&i).map_err(Error::Encode))
            .collect::<Result<Vec<_>>>()?;
        let envelopes = self.app.remote_map(&self.name, inputs_json).await?;
        envelopes
            .iter()
            .map(|e| crate::remote::parse_envelope::<Out>(e))
            .collect()
    }

    /// LIGHT-build stub for [`map`](Function::map).
    #[cfg(not(feature = "client"))]
    pub async fn map<In, Out, I>(&self, _inputs: I) -> Result<Vec<Out>>
    where
        In: serde::Serialize,
        Out: serde::de::DeserializeOwned,
        I: IntoIterator<Item = In>,
    {
        Err(Error::client_feature(".map()"))
    }

    /// Alias for [`map`](Function::map). Each item must supply the complete
    /// serialized input. For a handler with several arguments use its generated
    /// `Input` struct. Python-style positional tuple expansion is unsupported.
    ///
    /// # Errors
    /// Identical to [`map`](Function::map).
    #[cfg(feature = "client")]
    pub async fn starmap<In, Out, I>(&self, inputs: I) -> Result<Vec<Out>>
    where
        In: serde::Serialize,
        Out: serde::de::DeserializeOwned,
        I: IntoIterator<Item = In>,
    {
        self.map::<In, Out, I>(inputs).await
    }

    /// LIGHT-build stub for [`starmap`](Function::starmap).
    #[cfg(not(feature = "client"))]
    pub async fn starmap<In, Out, I>(&self, _inputs: I) -> Result<Vec<Out>>
    where
        In: serde::Serialize,
        Out: serde::de::DeserializeOwned,
        I: IntoIterator<Item = In>,
    {
        Err(Error::client_feature(".starmap()"))
    }

    /// Wait for [`map`](Function::map) and discard the returned values.
    /// The caller never names an output type. Each envelope is still checked
    /// for errors after collection.
    #[cfg(feature = "client")]
    pub async fn for_each<In, I>(&self, inputs: I) -> Result<()>
    where
        In: serde::Serialize,
        I: IntoIterator<Item = In>,
    {
        let _: Vec<serde::de::IgnoredAny> = self.map(inputs).await?;
        Ok(())
    }

    /// LIGHT-build stub for [`for_each`](Function::for_each).
    #[cfg(not(feature = "client"))]
    pub async fn for_each<In, I>(&self, _inputs: I) -> Result<()>
    where
        In: serde::Serialize,
        I: IntoIterator<Item = In>,
    {
        Err(Error::client_feature(".for_each()"))
    }

    /// Submit all inputs under one map call without waiting for results.
    /// Python's `spawn_map` returns `None`. Rust returns a [`FunctionCall`]
    /// whose `get` polls the first input only. Use [`map`](Function::map)
    /// to collect all results.
    ///
    /// # Errors
    /// - [`Error::NotConnected`] if the App was not connected.
    /// - [`Error::Encode`] if any input fails to serialize to JSON.
    /// - [`Error::Sdk`] for any control-plane / upload / enqueue failure (including
    ///   zero inputs — spawn_map requires at least one).
    #[cfg(feature = "client")]
    pub async fn spawn_map<In, I>(&self, inputs: I) -> Result<FunctionCall<'a>>
    where
        In: serde::Serialize,
        I: IntoIterator<Item = In>,
    {
        let inputs_json = inputs
            .into_iter()
            .map(|i| serde_json::to_string(&i).map_err(Error::Encode))
            .collect::<Result<Vec<_>>>()?;
        let (function_call_id, default_timeout) =
            self.app.remote_spawn_map(&self.name, inputs_json).await?;
        Ok(FunctionCall {
            app: self.app,
            function_call_id,
            default_timeout,
        })
    }

    /// LIGHT-build stub for [`spawn_map`](Function::spawn_map).
    #[cfg(not(feature = "client"))]
    pub async fn spawn_map<In, I>(&self, _inputs: I) -> Result<FunctionCall<'a>>
    where
        In: serde::Serialize,
        I: IntoIterator<Item = In>,
    {
        Err(Error::client_feature(".spawn_map()"))
    }

    /// Build the [`Error::UnknownEntrypoint`] for this handle, listing the App's
    /// known names.
    fn unknown(&self) -> Error {
        Error::UnknownEntrypoint {
            name: self.name.clone(),
            known: self.app.known_names(),
        }
    }
}

/// Handle returned by [`Function::spawn`], carrying the spawned call's
/// `function_call_id` and a borrow of the [`App`](crate::App) it was spawned on
/// (which owns the live control-plane client). Mirrors Modal Python's
/// `_FunctionCall`, which carries `(function_call_id, client)`.
///
/// The borrow ties the handle's lifetime to the App: hold the App alive (it owns
/// the ephemeral run) and call [`get`](FunctionCall::get) to fetch the result.
///
/// Always defined (so the LIGHT-build `.spawn()`/`.spawn_map()` stubs can name it as
/// a return type), but constructed ONLY on the `client` path; `allow(dead_code)`
/// keeps the light build warning-free since `app` is read only by the client `get`.
#[allow(dead_code)]
pub struct FunctionCall<'a> {
    app: &'a crate::App,
    function_call_id: String,
    default_timeout: std::time::Duration,
}

// Manual `Debug` (not derived): the `&App` field is not `Debug` and printing the
// live control-plane handle is noise — the call id is the useful identity.
impl std::fmt::Debug for FunctionCall<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FunctionCall")
            .field("function_call_id", &self.function_call_id)
            .finish_non_exhaustive()
    }
}

/// A typed, positional CALL BUILDER produced by the `#[modal_rust::function]`
/// macro's generated `app.<fn>(args)` extension method (the auto-I/O ergonomics
/// path). Pure SUGAR over [`App::function`](crate::App::function) +
/// [`Function`]: it owns the macro-built named-input value (`In`, built from the
/// positional args) and pins the typed output (`Out`, the handler's return type),
/// so the caller chains into `.local()/.remote()/.spawn()/.map()` WITHOUT ever
/// naming a type.
///
/// The constructor takes `(&App, &'static str, In)`: the macro knows the
/// entrypoint `name` as a compile-time `&'static str` (the registry key) and the
/// already-built `In`, so the handle is construct-cheap and borrows the [`App`]
/// like [`Function`] does. Every method forwards verbatim to the matching
/// [`Function`] method, so the frozen serialize → registry/RUN path → decode
/// pipeline (and `retry_transient`/build-boundary/config, which live BELOW
/// `Function`) is unchanged.
pub struct TypedCall<'a, In, Out> {
    app: &'a crate::App,
    /// The frozen entrypoint key (registry name); a compile-time literal from the
    /// macro (the fn name, or the `name = "..."` override).
    name: &'static str,
    /// The generated named-input value, already built from the positional args.
    input: In,
    /// Pins the typed output without storing one.
    _out: std::marker::PhantomData<Out>,
}

impl<'a, In, Out> TypedCall<'a, In, Out>
where
    In: serde::Serialize,
    Out: serde::de::DeserializeOwned,
{
    /// Build a typed call over the entrypoint `name` with a pre-built `input`.
    /// Called by the macro-generated `app.<fn>(args)` method; rarely constructed
    /// by hand.
    pub fn new(app: &'a crate::App, name: &'static str, input: In) -> Self {
        TypedCall {
            app,
            name,
            input,
            _out: std::marker::PhantomData,
        }
    }

    /// Run IN-PROCESS via the frozen [`Registry`](crate::Registry), sugar over
    /// [`App::function(name).local`](Function::local). Returns the typed `Out`.
    pub fn local(self) -> Result<Out> {
        self.app.function(self.name).local::<In, Out>(self.input)
    }

    /// Run REMOTELY on Modal (the RUN path), sugar over
    /// [`App::function(name).remote`](Function::remote). Returns the typed `Out`.
    #[cfg(feature = "client")]
    pub async fn remote(self) -> Result<Out> {
        self.app
            .function(self.name)
            .remote::<In, Out>(self.input)
            .await
    }

    /// LIGHT-build stub for [`remote`](TypedCall::remote).
    #[cfg(not(feature = "client"))]
    pub async fn remote(self) -> Result<Out> {
        Err(Error::client_feature(".remote()"))
    }

    /// Fire-and-forget spawn (the RUN path), sugar over
    /// [`App::function(name).spawn`](Function::spawn). Returns a typed
    /// [`TypedFunctionCall`] whose `.get().await?` decodes to `Out` without the
    /// caller naming a type.
    #[cfg(feature = "client")]
    pub async fn spawn(self) -> Result<TypedFunctionCall<'a, Out>> {
        let call = self.app.function(self.name).spawn::<In>(self.input).await?;
        Ok(TypedFunctionCall {
            call,
            _out: std::marker::PhantomData,
        })
    }

    /// LIGHT-build stub for [`spawn`](TypedCall::spawn).
    #[cfg(not(feature = "client"))]
    pub async fn spawn(self) -> Result<TypedFunctionCall<'a, Out>> {
        Err(Error::client_feature(".spawn()"))
    }

    /// Fan-out over many inputs (the RUN path), sugar over
    /// [`App::function(name).map`](Function::map). The leading positional args only
    /// fixed the entrypoint + types; this handle's own `input` is DISCARDED and
    /// `map` runs the supplied iterator of `In` instead. Returns `Vec<Out>` in
    /// input order.
    #[cfg(feature = "client")]
    pub async fn map<I>(self, inputs: I) -> Result<Vec<Out>>
    where
        I: IntoIterator<Item = In>,
    {
        self.app.function(self.name).map::<In, Out, I>(inputs).await
    }

    /// LIGHT-build stub for [`map`](TypedCall::map).
    #[cfg(not(feature = "client"))]
    pub async fn map<I>(self, _inputs: I) -> Result<Vec<Out>>
    where
        I: IntoIterator<Item = In>,
    {
        Err(Error::client_feature(".map()"))
    }

    /// Stream complete inputs through [`Function::map_stream`]. As with
    /// [`TypedCall::map`], the arguments used to select the function only
    /// determine its input and output types.
    #[cfg(feature = "client")]
    pub fn map_stream<I>(
        self,
        inputs: I,
        max_in_flight: usize,
        order: MapOrder,
    ) -> Result<MapStream<impl Stream<Item = MapItem<Out>> + Unpin + use<'a, In, Out, I>>>
    where
        I: IntoIterator<Item = In>,
    {
        self.app
            .function(self.name)
            .map_stream(inputs, max_in_flight, order)
    }

    /// Requires the `client` feature.
    #[cfg(not(feature = "client"))]
    pub fn map_stream<I>(
        self,
        _inputs: I,
        _max_in_flight: usize,
        _order: MapOrder,
    ) -> Result<MapStream<std::iter::Empty<MapItem<Out>>>>
    where
        I: IntoIterator<Item = In>,
    {
        Err(Error::client_feature(".map_stream()"))
    }

    /// Map complete inputs via
    /// [`App::function(name).starmap`](Function::starmap). Like
    /// [`map`](TypedCall::map), this handle's own `input` is DISCARDED and the
    /// supplied iterator is run instead. Returns `Vec<Out>` in input order.
    #[cfg(feature = "client")]
    pub async fn starmap<I>(self, inputs: I) -> Result<Vec<Out>>
    where
        I: IntoIterator<Item = In>,
    {
        self.app
            .function(self.name)
            .starmap::<In, Out, I>(inputs)
            .await
    }

    /// LIGHT-build stub for [`starmap`](TypedCall::starmap).
    #[cfg(not(feature = "client"))]
    pub async fn starmap<I>(self, _inputs: I) -> Result<Vec<Out>>
    where
        I: IntoIterator<Item = In>,
    {
        Err(Error::client_feature(".starmap()"))
    }

    /// Side-effect fan-out (waits, discards outputs), sugar over
    /// [`App::function(name).for_each`](Function::for_each). This handle's own
    /// `input` is DISCARDED and the supplied iterator is run instead. Returns `()`.
    #[cfg(feature = "client")]
    pub async fn for_each<I>(self, inputs: I) -> Result<()>
    where
        I: IntoIterator<Item = In>,
    {
        self.app.function(self.name).for_each::<In, I>(inputs).await
    }

    /// LIGHT-build stub for [`for_each`](TypedCall::for_each).
    #[cfg(not(feature = "client"))]
    pub async fn for_each<I>(self, _inputs: I) -> Result<()>
    where
        I: IntoIterator<Item = In>,
    {
        Err(Error::client_feature(".for_each()"))
    }

    /// Fire-and-forget fan-out, sugar over
    /// [`App::function(name).spawn_map`](Function::spawn_map). This handle's own
    /// `input` is DISCARDED and the supplied iterator is run instead. Returns a
    /// [`FunctionCall`] for the map call without waiting for any output.
    #[cfg(feature = "client")]
    pub async fn spawn_map<I>(self, inputs: I) -> Result<FunctionCall<'a>>
    where
        I: IntoIterator<Item = In>,
    {
        self.app
            .function(self.name)
            .spawn_map::<In, I>(inputs)
            .await
    }

    /// LIGHT-build stub for [`spawn_map`](TypedCall::spawn_map).
    #[cfg(not(feature = "client"))]
    pub async fn spawn_map<I>(self, _inputs: I) -> Result<FunctionCall<'a>>
    where
        I: IntoIterator<Item = In>,
    {
        Err(Error::client_feature(".spawn_map()"))
    }
}

/// A typed wrapper around [`FunctionCall`] returned by [`TypedCall::spawn`]: pins
/// the output type so `.get(timeout).await?` decodes to `Out` (= the handler's
/// return type) without the caller naming a type. Pure sugar over
/// [`FunctionCall::get`].
///
/// Always defined (so the LIGHT-build `TypedCall::spawn` stub can name it), but
/// constructed only on the `client` path; `allow(dead_code)` keeps the light build
/// warning-free.
#[allow(dead_code)]
pub struct TypedFunctionCall<'a, Out> {
    call: FunctionCall<'a>,
    _out: std::marker::PhantomData<Out>,
}

impl<Out> TypedFunctionCall<'_, Out>
where
    Out: serde::de::DeserializeOwned,
{
    /// The spawned call's `function_call_id` (Modal's handle for the queued call).
    pub fn function_call_id(&self) -> &str {
        self.call.function_call_id()
    }

    /// Request cancellation. See [FunctionCall::cancel] for container semantics.
    pub async fn cancel(&self, terminate_containers: bool) -> Result<()> {
        self.call.cancel(terminate_containers).await
    }

    /// Await the spawned call's result, sugar over [`FunctionCall::get`]. Decodes
    /// to the pinned `Out` type.
    #[cfg(feature = "client")]
    pub async fn get(&self, timeout: Option<std::time::Duration>) -> Result<Out> {
        self.call.get::<Out>(timeout).await
    }

    /// LIGHT-build stub for [`get`](TypedFunctionCall::get).
    #[cfg(not(feature = "client"))]
    pub async fn get(&self, _timeout: Option<std::time::Duration>) -> Result<Out> {
        Err(Error::client_feature(".get()"))
    }
}

impl FunctionCall<'_> {
    /// Request cancellation of this call. Passing true may also interrupt
    /// other inputs in the same containers. A call may already have completed.
    /// A local timeout or dropping a future never requests cancellation.
    #[cfg(feature = "client")]
    pub async fn cancel(&self, terminate_containers: bool) -> Result<()> {
        self.app
            .remote_cancel(&self.function_call_id, terminate_containers)
            .await
    }

    /// Requires the client feature.
    #[cfg(not(feature = "client"))]
    pub async fn cancel(&self, _terminate_containers: bool) -> Result<()> {
        Err(Error::client_feature(".cancel()"))
    }

    /// The spawned call's `function_call_id` (Modal's handle for the queued call).
    pub fn function_call_id(&self) -> &str {
        &self.function_call_id
    }

    /// Await the spawned call's result (the RUN path): poll Modal's
    /// `FunctionGetOutputs` for this call's single output (index `0` — spawn enqueues
    /// one input) and decode it with the SAME semantics as
    /// [`Function::local`]/[`Function::remote`].
    ///
    /// Each `get(None)` waits up to the resolved function timeout plus 120 seconds.
    /// `Some(duration)` replaces that budget for this wait only.
    ///
    /// # Errors
    /// - [`Error::NotConnected`] if the App was not connected.
    /// - [`Error::Sdk`] for any poll failure or a no-output timeout.
    /// - [`Error::Runner`] wrapping the frozen five-kind taxonomy (identical to
    ///   `.local()`) when the handler reports a structured failure.
    /// - [`Error::Decode`] if the envelope / output does not match `Out`.
    #[cfg(feature = "client")]
    pub async fn get<Out>(&self, timeout: Option<std::time::Duration>) -> Result<Out>
    where
        Out: serde::de::DeserializeOwned,
    {
        let envelope = self
            .app
            .remote_get(
                &self.function_call_id,
                0,
                timeout.unwrap_or(self.default_timeout),
            )
            .await?;
        crate::remote::parse_envelope::<Out>(&envelope)
    }

    /// LIGHT-build stub for [`get`](FunctionCall::get).
    #[cfg(not(feature = "client"))]
    pub async fn get<Out>(&self, _timeout: Option<std::time::Duration>) -> Result<Out>
    where
        Out: serde::de::DeserializeOwned,
    {
        Err(Error::client_feature(".get()"))
    }
}

#[cfg(all(test, feature = "client"))]
mod tests {
    use crate::{App, Error, FunctionOptions, RemoteConfig};
    use modal_rust_testkit::prelude::*;
    use std::path::Path;
    use std::time::Duration;

    #[tokio::test]
    async fn spawned_results_use_the_resolved_function_timeout() {
        for (timeout_secs, expected_secs) in [(Some(3600), 3720), (Some(15), 135), (None, 1920)] {
            let mock = MockModal::builder()
                .on_function_get_outputs(|_| Ok(FunctionGetOutputsResponse::default()))
                .start()
                .await
                .unwrap();
            let config = RemoteConfig {
                local_root: Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/add"),
                package: "example-add".into(),
                use_cargo_scoping: false,
                timeout_secs: 1800,
                ..Default::default()
            };
            let app = App::connect_at_with_configs(
                "spawn-timeout",
                example_add::modal_registry(),
                [(
                    "add".to_string(),
                    FunctionOptions {
                        timeout_secs,
                        ..Default::default()
                    },
                )],
                mock.url(),
                config,
            )
            .await
            .unwrap();

            let add = app.function("add");
            let single = add.spawn(1).await.unwrap();
            let batch = add.spawn_map([1, 2]).await.unwrap();

            for call in [&single, &batch] {
                assert_eq!(call.default_timeout, Duration::from_secs(expected_secs));
                assert!(matches!(
                    call.get::<String>(Some(Duration::ZERO)).await,
                    Err(Error::Sdk(crate::sdk::Error::Deadline(_)))
                ));
            }
        }
    }
}
