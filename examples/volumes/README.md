# volumes

Mount a Volume on the decorator (`#[function(volumes = ["/data=my-vol"])]`),
write a file, and read it back on the next call — persistent storage across
invocations. `record_visit` appends a label to a log on the volume and returns
the running count.

## Run it

```bash
cd examples/volumes
modal-rust run record_visit --input '{"label":"first"}'
```

Expected output (`count` grows by one on each subsequent call against the same
volume — a value > 1 proves the previous write survived):

```json
{"ok":true,"value":{"count":1,"recorded":"first"}}
```

## Prereqs

Modal credentials configured (`modal token new`), and a Modal Volume named
`my-vol` (`modal volume create my-vol --version 2`). Run `modal-rust doctor --rust` to check
your environment first.

## Download from the host

For an existing **V2** Volume, [the download example](examples/download.rs)
uses `Volume::lookup` and `read_file` to read a small file into memory.
You need credentials and a file that has been committed to the Volume.
From the repository root, replace `my-vol` and `visits.log` as needed.

```bash
cargo run -p example-volumes --example download -- my-vol visits.log
```

The example prints the number of bytes downloaded. Use `read_file_into`
with an asynchronous writer for a file too large to hold in memory.
Run `cargo run -p example-volumes --example download -- --help` offline to
check the command syntax.
