# Sources checked on 2026-12-15

- [Python client 1.7.0 input check](https://github.com/modal-labs/modal-client/blob/py/v1.7.0/py/modal/_utils/function_utils.py#L612-L667)
  and [default object sizes](https://github.com/modal-labs/modal-client/blob/py/v1.7.0/py/modal/_utils/blob_utils.py#L37-L40).
  Checked against the local 1.7.0 package.
- [Python blob transfer](https://github.com/modal-labs/modal-client/blob/py/v1.7.0/py/modal/_utils/blob_utils.py)
  and the adjacent Go client (`../modal/client/go/function.go` and
  `../modal/client/go/blob.go`) show the two response shapes for upload URLs.
- The [vendored protocol](../../../crates/modal-rust-sdk/proto/api.proto)
  specifies both `BlobCreateResponse` variants and the optional fields on
  `FunctionHandleMetadata`.
