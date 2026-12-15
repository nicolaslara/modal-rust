# Storage operations on 2026-12-15

## Decisions

- A Dict batch serializes all entries before sending one `DictUpdate`.
  Iterators consume `DictContents` one message at a time. Each projection
  asks the server for just the required fields. Do not reconnect midstream
  because there is no resume token to prevent duplicate keys.
- Named Queue partitions share the connection. A blocking get must leave
  the transport available for puts from another handle. A put sets expiry
  on the entire partition. Unscoped `clear` retains its existing all-partition
  behavior. Use `clear_partition` to clear the default partition alone.
- Full-file Volume downloads validate the range and block count, restore
  trailing zeroes in each block and write blocks in order. A failed transfer
  can leave partial output. Use `read_file_into` for large files.
- Remaining gaps include ephemeral Dict and Queue lifetimes, configurable
  waits for full queues, Volume directory operations and retry of interrupted
  block downloads. The storage client does not change function payload limits.

## Development server

The following command ran on devbox-nicolas-5cb2. All three
tests passed in 1.41 seconds. Each probe created its own object and deleted it
by resolved id after the check.

```bash
MODAL_SERVER_URL=http://127.0.0.1:8888 cargo test -p modal-rust --features live --test live_storage -- --ignored --nocapture
```

- A two-entry Dict update yielded both expected typed pairs via `items`.
- A put to a named partition left the default partition empty. Total length
  was two and both items came back in order. This verified acceptance of a
  60-second expiry. It did not measure deletion after 60 seconds.
- A V2 Volume accepted one file. Reading it returned bytes equal to the
  original. Multi-block padding and failure cases were tested on loopback.
