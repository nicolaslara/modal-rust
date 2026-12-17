# Summarize text over HTTP

[`summarize`](src/lib.rs) scores sentences by word frequency and returns
the top sentences in their original order. The `#[endpoint]` attribute
exposes the function at a web address when deployed.

## Test locally

From the repository root, exercise the handler without publishing an endpoint.

```bash
cargo test -p web-endpoint --test local
```

The [local test](tests/local.rs) checks that the two highest-scoring
sentences survive. The [scoring code](src/extractive.rs) lives in a separate
module. These types and the handler define the request and response.

```rust endpoint
#[derive(Debug, Serialize, Deserialize)]
pub struct Summary {
    /// The selected sentences, joined in their original order.
    pub summary: String,
    /// How many sentences the summary kept.
    pub sentences_kept: usize,
    /// How many sentences the input text held.
    pub sentences_total: usize,
    /// How many words the input text held.
    pub words_total: usize,
}

/// Return up to `max_sentences` sentences in their original order.
#[endpoint(method = "POST")]
pub fn summarize(text: String, max_sentences: usize) -> anyhow::Result<Summary> {
    anyhow::ensure!(max_sentences > 0, "max_sentences must be at least 1");
    let sentences = extractive::split_sentences(&text);
    anyhow::ensure!(
        !sentences.is_empty(),
        "text holds no sentences to summarize"
    );
    let picked = extractive::pick_top(&sentences, max_sentences);
    Ok(Summary {
        sentences_kept: picked.len(),
        sentences_total: sentences.len(),
        words_total: extractive::word_count(&text),
        summary: picked.join(" "),
    })
}
```

`method` is **required** — one of `"GET" | "POST" | "PUT" | "DELETE" | "PATCH"` (a
missing or invalid method is a compile error, never a live-deploy surprise).

## Entrypoint names

The deployed function keeps its Rust name, `summarize`. If you supply a
manifest with multiple web handlers, names must be nonempty and contain
only ASCII letters, digits, dots, hyphens or underscores. The client keeps
`api-v1`, `api.v1` and `api_v1` distinct. An endpoint named `server_x`
can also share an app with a web server named `x`.

Check [manifest names](tests/manifest.rs) offline from the repository root.

```bash
cargo test -p web-endpoint --test manifest
```

## Deploy and send a request

**This creates a public endpoint.** To require credentials, configure
[proxy authentication](#proxy-authentication) before deploying. Choose an
unused app name. The deploy image includes FastAPI.

```bash
cd examples/web-endpoint
modal-rust deploy summarize --app modal-rust-web-endpoint
```

Set `URL` to the address printed by `deploy`, then send a request.

```bash
curl -X POST "$URL" \
  -H 'content-type: application/json' \
  -d '{"text":"Rust guarantees memory safety without a garbage collector. The borrow checker proves memory safety at compile time. My cat enjoys long naps. Most memory bugs in large systems are safety violations a compiler can catch.","max_sentences":2}'
```

```json
{"summary":"Rust guarantees memory safety without a garbage collector. The borrow checker proves memory safety at compile time.","sentences_kept":2,"sentences_total":4,"words_total":35}
```

The request body has the same fields as `--input`. A successful response
contains the summary directly. Malformed input returns 422 and a handler
failure, such as `max_sentences = 0`, returns 500. Both error bodies include
`kind` and `message`. A GET request to this POST route returns 405.

## Proxy authentication

To require proxy credentials, change the attribute in `src/lib.rs` before
deploying.

```rust
#[endpoint(method = "POST", requires_proxy_auth = true)]
```

Send proxy credentials in the `Modal-Key` and `Modal-Secret` headers.

```bash
curl -X POST "$URL" \
  -H "Modal-Key: $MODAL_PROXY_TOKEN_ID" \
  -H "Modal-Secret: $MODAL_PROXY_TOKEN_SECRET" \
  -H 'content-type: application/json' -d '{"text":"Rust is fast.","max_sentences":1}'
```

## Invoke the handler without publishing a URL

From `examples/web-endpoint`, `run` invokes an ephemeral Function with
billable compute. It returns a runner envelope.

```bash
modal-rust run summarize --input '{"text":"Rust guarantees memory safety without a garbage collector. The borrow checker proves memory safety at compile time. My cat enjoys long naps. Most memory bugs in large systems are safety violations a compiler can catch.","max_sentences":1}'
```

```json
{"ok":true,"value":{"summary":"Rust guarantees memory safety without a garbage collector.","sentences_kept":1,"sentences_total":4,"words_total":35}}
```

The [manifest test](tests/manifest.rs) checks that only deployment sets
the webhook configuration. Use the web address for deployed requests.
`modal-rust call` expects an ordinary Function. To support both forms,
keep a plain `#[function]` and call it from an endpoint.

For multiple routes, streaming or WebSockets, use a
[`#[web_server]`](../burn-lm-bench).
