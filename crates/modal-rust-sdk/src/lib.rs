//! # modal-rust-sdk (`modal_rust::sdk`)
//!
//! A lean, first-party Rust gRPC client that talks to Modal's control plane
//! directly. This crate is the durable foundation for the higher-level
//! `modal_rust` orchestration (programmatic `FunctionCreate`, deploy, and local
//! `.remote()` / `.local()` dispatch) and grows toward full Modal client-SDK
//! compatibility over later milestones.
//!
//! The authenticated transport is built from credential/endpoint resolution
//! ([`config`]), the `x-modal-*` auth interceptor ([`auth`]), the hardened TLS
//! [`channel`], and the CBOR [`codec`]. A typed [`ModalClient`] performs a
//! `ClientHello` handshake on connect and exposes a cheap, safe
//! [`ModalClient::app_get_or_create`] round-trip to prove auth end-to-end.
//!
//! On top of that, the [`ops`] module is a native Rust port of the proven
//! FILE-mode recipe (the "shim-backend" spike), with the three modal-rs bug
//! fixes baked in. The full path is method calls on [`ModalClient`]:
//! [`app_get_or_create_id`](ModalClient::app_get_or_create_id) /
//! [`app_create_ephemeral`](ModalClient::app_create_ephemeral) →
//! [`client_mount_id`](ModalClient::client_mount_id) →
//! [`image_get_or_create`](ModalClient::image_get_or_create) →
//! [`function_precreate`](ModalClient::function_precreate) →
//! [`function_create`](ModalClient::function_create) →
//! [`app_publish`](ModalClient::app_publish) →
//! [`function_from_name`](ModalClient::function_from_name) →
//! [`invoke_cbor`](ModalClient::invoke_cbor). The [`ImageSpec`] / [`FunctionSpec`]
//! builders describe the image and function; [`ModalClient::inner_mut`] remains
//! the escape hatch for any other control-plane RPC.
//!
//! ## Attribution
//!
//! The vendored proto (`proto/api.proto`) is copied verbatim from the official
//! Modal Python SDK, **modal-client**
//! (<https://github.com/modal-labs/modal-client>, Apache-2.0 / MIT). The
//! build-script recipe (tonic-prost-build + protoc-bin-vendored), the
//! auth/channel/interceptor structure, and the CBOR codec follow the unofficial
//! Rust SDK, **modal-rs** (<https://github.com/thehumanworks/modal-rs>, MIT).
//!
//! This crate does **not** depend on either project at build or run time — both
//! are read-only references. See `NOTICE` for the full attribution.

mod proto;

pub mod auth;
pub mod channel;
pub mod client;
pub mod codec;
pub mod config;
pub mod error;
pub mod ops;
pub mod pickle;
pub(crate) mod retry;

/// Generated Modal control-plane protobuf types and the `ModalClient` gRPC stub
/// (`package modal.client`). Re-exported so consumers and later phases can build
/// requests against the canonical Modal API.
pub use proto::modal;

pub use auth::{AuthInterceptor, CLIENT_TYPE_CLIENT, CLIENT_VERSION};
pub use client::{ModalClient, ModalClientStub};
pub use config::{
    read_modal_config, ModalConfig, ModalProfile, DEFAULT_ENVIRONMENT, DEFAULT_SERVER_URL,
};
pub use error::{Error, Result};

// Typed control-plane operation surface (the FILE-mode recipe).
pub use ops::app::PublishedApp;
pub use ops::function::{
    CreatedFunction, FunctionAutoscaler, FunctionResources, FunctionSpec, FunctionVolumeMount,
    WebhookSpec,
};
pub use ops::image::ImageSpec;
pub use ops::invoke::Invocation;
pub use ops::local_dir::{WorkspaceClosureSpec, DEFAULT_IGNORE_PATTERNS, DEFAULT_MODALIGNORE_NAME};
pub use ops::mount::{client_mount_name, python_standalone_mount_name};
pub use ops::sandbox::{Sandbox, SandboxExit};
pub use ops::{DEFAULT_BASE_IMAGE, RUST_TOOLCHAIN_VERSION};

/// Typed, SDK-owned planning projections for the facade's offline dry-run/dump
/// (`modal_rust::dump`): assemble the SAME control-plane requests the live path
/// sends — built ON the identical internal `build_*_request` builders the run/deploy
/// ops call, so the dumped manifest can never drift from the wire — then PROJECT
/// them into SDK-owned plain structs ([`PlannedImage`](planning::PlannedImage) /
/// [`PlannedFunction`](planning::PlannedFunction)). This keeps RAW `modal.client`
/// proto types OUT of the SDK's public API: the facade reads the typed projection,
/// never the proto.
pub mod planning {
    pub use crate::ops::planning::{
        plan_function_request, plan_image_request, PlannedFunction, PlannedImage,
    };
}
