# dict-kv

[`record_scores`](src/lib.rs) computes Scrabble scores and writes them in a
single `Dict::update` request. The [caller](src/bin/dict_kv.rs) opens
`dict-kv-scores` by name and iterates over `items::<i64>()`. Each
`next().await?` yields a word and its score, or `None` at the end of the stream.

This example enables the `client` feature. Check both sides offline from
the repository root with `cargo test -p example-dict-kv --test mock_dict`.
Use a dedicated environment for the live driver. It deletes the named Dict
unless you set `DICT_KV_KEEP=1`.

## Run it

Invoke the writer with the `modal-rust` CLI — `record_scores` scores each word
and writes the batch to the named Dict, returning the entry count.

```bash
cd examples/dict-kv
modal-rust run record_scores --input '{"words":["jazz","quartz","modal","rust"]}'
```

Expected output (four entries written, now live in `Dict::from_name("dict-kv-scores")`):

```json
{"ok":true,"value":4}
```

A Python (or any) reader can then open the same Dict by name and read the scores
back (see the interop note below) — that is the shared-state point.

To see the **full writer + reader round-trip in one process** (function writes
in a container, this process reads back, then deletes the demo Dict), use the
driver:

```bash
RUN_REMOTE=1 cargo run -p example-dict-kv --bin dict_kv   # live round-trip
cargo run -p example-dict-kv --bin dict_kv                # offline: local scores only
cargo test -p example-dict-kv                             # offline write→read vs mock backend
```

Offline driver output:

```
local scores (what record_scores writes to the Dict):
  local: jazz -> 29
  local: quartz -> 24
  local: modal -> 8
  local: rust -> 4
(skipping live function-writes/caller-reads — set RUN_REMOTE=1 with Modal credentials to run it)
```

## The Python interop boundary (by design)

Dict keys and values ride the wire as restricted pickle, matching Modal's own
Go/JS clients — so **plain data interops with Python**: keys are strings, and
values round-trip for str/int/float/bool/bytes/lists/dicts/structs-as-dicts
(a Rust struct reads as a Python dict). A Python reader sees this example's
entries as ordinary `str -> int`:

```python
import modal
d = modal.Dict.from_name("dict-kv-scores")
print(d["jazz"])  # 29
```

Pickled **Python custom classes/functions do NOT interop**: reading one from
Rust fails with a typed codec error — never a panic, never a silent `None`.
`get_raw`/`put_raw` are the bring-your-own-codec escape hatch.

Use `keys()` or `values()` to avoid fetching the other field. Entries expire
after 7 days of inactivity. `len()` is expensive and caps at 100,000.
