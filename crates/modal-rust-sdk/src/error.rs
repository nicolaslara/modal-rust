//! Error type and `Result` alias for the Modal SDK.
//!
//! The public error type is a flat enum (`Error`) covering the failure modes of
//! config resolution, channel/transport construction, gRPC status responses, and
//! the operation surface. Helper constructors keep call sites terse; `From` impls
//! make `?` ergonomic against the underlying tonic / toml / io errors.
//!
//! # Error taxonomy
//!
//! The application-level variants encode distinct user actions:
//!
//! - [`Error::Invalid`] — **fix your code / decorator**. A value the *caller*
//!   supplied was rejected before anything was sent to Modal: a malformed
//!   retries/schedule spec string, a bad GPU count, an autoscaler bounds
//!   violation, an unrecognised webhook method. The user must change the
//!   argument; retrying unchanged is pointless.
//!
//! - [`Error::Build`] — **look at Modal logs**. A remote operation that Modal
//!   accepted and ran returned a failure result: an image build that exited
//!   non-zero, a function call whose container raised an unhandled exception, a
//!   protocol shape violation (missing fields in a server response). The failure
//!   happened on Modal's side; reading the build/run logs is the next step.
//!
//! - [`Error::Handler`] carries a Rust handler's error envelope after any
//!   configured retries. The facade validates it and restores the typed error.
//!
//! - [`Error::Deadline`] — **raise the timeout (or the function is hung)**.
//!   The client-side poll deadline expired before the function produced output.
//!   The function may still be running on Modal. Increasing
//!   `invoke_cbor_with_deadline`'s deadline (or the function's `timeout_secs`)
//!   is the fix; alternatively the function itself may be hung.
//!
//! [`Error::Config`] / [`Error::Transport`] / [`Error::Status`] / [`Error::Codec`]
//! cover configuration, network, gRPC, and serialisation failures respectively.

use std::fmt;

/// The error type for `modal-rust-sdk` operations.
#[derive(Debug)]
pub enum Error {
    /// Credential / config-file resolution failure (missing tokens, unreadable
    /// `~/.modal.toml`, unknown `MODAL_PROFILE`, malformed TOML, …).
    Config(String),
    /// gRPC channel / TLS / connection establishment failure.
    Transport(tonic::transport::Error),
    /// A gRPC call returned a non-OK status (includes auth rejections).
    Status(tonic::Status),
    /// Invalid input or unsupported configuration prepared client-side
    /// (e.g. a server URL that cannot be parsed, an un-encodable header value,
    /// a malformed retries/schedule spec, a bad GPU count, autoscaler bounds
    /// violation, unrecognised webhook method). **Fix your code.**
    Invalid(String),
    /// CBOR (or other payload) encode/decode failure.
    Codec(String),
    /// A Modal build/operation terminated with a remote failure result
    /// (surfaces `GenericResult.exception` for image/function builds).
    /// **Look at Modal logs.**
    Build(String),
    /// The adapter raised a tagged Rust handler error after the last attempt.
    /// Contains the original runner envelope for the Rust facade.
    Handler(String),
    /// The client-side poll deadline expired before the function produced
    /// output. The function may still be running on Modal.
    /// **Raise the timeout or investigate a hung function.**
    Deadline(String),
}

impl Error {
    /// Construct a [`Error::Config`] from any displayable value.
    pub fn config(msg: impl fmt::Display) -> Self {
        Error::Config(msg.to_string())
    }

    /// Construct a [`Error::Invalid`] from any displayable value.
    pub fn invalid(msg: impl fmt::Display) -> Self {
        Error::Invalid(msg.to_string())
    }

    /// Construct a [`Error::Codec`] from any displayable value.
    pub fn codec(msg: impl fmt::Display) -> Self {
        Error::Codec(msg.to_string())
    }

    /// Construct a [`Error::Build`] from any displayable value.
    pub fn build(msg: impl fmt::Display) -> Self {
        Error::Build(msg.to_string())
    }

    /// Construct a [`Error::Deadline`] from any displayable value.
    pub fn deadline(msg: impl fmt::Display) -> Self {
        Error::Deadline(msg.to_string())
    }

    /// Map a header-value parse failure (token/version/platform metadata that is
    /// not valid ASCII for a gRPC header) into a clean [`Error::Invalid`].
    pub fn invalid_metadata(err: impl fmt::Display) -> Self {
        Error::Invalid(format!("invalid gRPC metadata value: {err}"))
    }

    /// Whether this error is a transient transport blip that is safe to retry
    /// (connection reset, h2 protocol body read, broken pipe, `UNAVAILABLE`,
    /// deadline-exceeded). Long-poll streams (image builds) reconnect on these;
    /// callers may also retry whole operations. Terminal failures
    /// ([`Error::Build`], [`Error::Status`] with a definite error like
    /// `INVALID_ARGUMENT`/`UNAUTHENTICATED`) are NOT transient.
    pub fn is_transient(&self) -> bool {
        match self {
            // Channel/TLS establishment errors are virtually always transient.
            Error::Transport(_) => true,
            Error::Status(s) => {
                use tonic::Code;
                if matches!(
                    s.code(),
                    Code::Unavailable
                        | Code::DeadlineExceeded
                        | Code::ResourceExhausted
                        // h2/transport resets land on Unknown/Internal mid-stream;
                        // Python (grpc_utils.py) + modal-rs retry both. Adding the
                        // codes makes us robust to message wording the sniff misses.
                        | Code::Internal
                        | Code::Unknown
                ) {
                    return true;
                }
                // h2/transport resets often arrive as Unknown/Internal with a
                // recognizable message; sniff the text.
                let m = s.message().to_ascii_lowercase();
                m.contains("connection reset")
                    || m.contains("connectionreset")
                    || m.contains("error reading a body")
                    || m.contains("h2 protocol error")
                    || m.contains("broken pipe")
                    || m.contains("transport error")
                    || m.contains("socket connection closed")
                    || m.contains("goaway")
                    || m.contains("connection closed")
            }
            _ => false,
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Config(msg) => write!(f, "configuration error: {msg}"),
            Error::Transport(e) => write!(f, "transport error: {e}"),
            Error::Status(s) => write!(f, "gRPC error: {s}"),
            Error::Invalid(msg) => write!(f, "invalid input: {msg}"),
            Error::Codec(msg) => write!(f, "codec error: {msg}"),
            Error::Handler(_) => write!(f, "Rust handler returned an error"),
            Error::Build(msg) => write!(f, "build error: {msg}"),
            Error::Deadline(msg) => write!(f, "deadline exceeded: {msg}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Transport(e) => Some(e),
            Error::Status(e) => Some(e),
            Error::Config(_)
            | Error::Invalid(_)
            | Error::Codec(_)
            | Error::Handler(_)
            | Error::Build(_)
            | Error::Deadline(_) => None,
        }
    }
}

impl From<tonic::transport::Error> for Error {
    fn from(e: tonic::transport::Error) -> Self {
        Error::Transport(e)
    }
}

impl From<tonic::Status> for Error {
    fn from(e: tonic::Status) -> Self {
        Error::Status(e)
    }
}

impl From<tonic::metadata::errors::InvalidMetadataValue> for Error {
    fn from(e: tonic::metadata::errors::InvalidMetadataValue) -> Self {
        Error::invalid_metadata(e)
    }
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Config(format!("IO error: {e}"))
    }
}

impl From<toml::de::Error> for Error {
    fn from(e: toml::de::Error) -> Self {
        Error::Config(format!("TOML parse error: {e}"))
    }
}

/// A specialized `Result` for `modal-rust-sdk` operations.
pub type Result<T> = std::result::Result<T, Error>;

#[cfg(test)]
mod tests {
    use super::*;
    use tonic::{Code, Status};

    fn status(code: Code) -> Error {
        Error::Status(Status::new(code, "x"))
    }

    #[test]
    fn transient_codes_are_retryable() {
        for code in [
            Code::Unavailable,
            Code::DeadlineExceeded,
            Code::ResourceExhausted,
            Code::Internal,
            Code::Unknown,
        ] {
            assert!(
                status(code).is_transient(),
                "{code:?} must be classified transient"
            );
        }
    }

    #[test]
    fn terminal_codes_are_not_retryable() {
        for code in [
            Code::Unauthenticated,
            Code::PermissionDenied,
            Code::InvalidArgument,
            Code::NotFound,
            Code::AlreadyExists,
            Code::FailedPrecondition,
        ] {
            assert!(
                !status(code).is_transient(),
                "{code:?} must surface immediately (never retried)"
            );
        }
    }

    #[test]
    fn build_and_config_are_not_transient() {
        assert!(!Error::build("remote build failed").is_transient());
        assert!(!Error::config("missing token").is_transient());
        assert!(!Error::invalid("bad arg").is_transient());
        assert!(!Error::codec("bad cbor").is_transient());
        assert!(!Error::deadline("timed out").is_transient());
    }

    #[test]
    fn reset_message_text_is_transient_even_on_ok_code() {
        // A reset reported as Code::Ok-with-text still trips the substring sniff.
        let e = Error::Status(Status::new(Code::Ok, "h2 protocol error: connection reset"));
        assert!(e.is_transient());
    }
}
