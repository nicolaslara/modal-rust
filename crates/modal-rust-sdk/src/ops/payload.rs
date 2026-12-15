//! Transport for the encoded arguments and results of one function input.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::client::ModalClient;
use crate::error::{Error, Result};
use crate::ops::invoke::{invocation_failure, Invocation};
use crate::ops::{result_status, ResultState};
use crate::proto::api::function_input::ArgsOneof;
use crate::proto::api::generic_result::DataOneof;
use crate::proto::api::{
    DataFormat, FunctionCallInvocationType, FunctionHandleMetadata, FunctionInput,
    FunctionPutInputsItem, GenericResult,
};

// Fallbacks for missing metadata and users invoking a bare function ID.
const MAX_OBJECT_SIZE_BYTES: u64 = 2 * 1024 * 1024;
const MAX_ASYNC_OBJECT_SIZE_BYTES: u64 = 8 * 1024;

#[derive(Clone, Copy, PartialEq, Eq)]
struct Limits {
    sync: u64,
    asynchronous: u64,
}

impl Limits {
    fn from_metadata(metadata: Option<&FunctionHandleMetadata>) -> Self {
        let sync = metadata
            .and_then(|m| m.max_object_size_bytes)
            .unwrap_or(MAX_OBJECT_SIZE_BYTES);
        // Async inputs also have to fit under the general object size limit.
        let asynchronous = metadata
            .and_then(|m| m.max_async_object_size_bytes)
            .unwrap_or(MAX_ASYNC_OBJECT_SIZE_BYTES)
            .min(sync);
        Self { sync, asynchronous }
    }
}

/// Creation, lookup and invocation can run on different clones of one client.
/// Hold this lock only to access non-default limits, never during transport.
#[derive(Clone, Default)]
pub(crate) struct PayloadLimits(Arc<Mutex<HashMap<String, Limits>>>);

impl PayloadLimits {
    pub(crate) fn record(&self, function_id: &str, metadata: Option<&FunctionHandleMetadata>) {
        let limits = Limits::from_metadata(metadata);
        let mut overrides = self.0.lock().unwrap();
        if limits == Limits::from_metadata(None) {
            overrides.remove(function_id);
        } else if !function_id.is_empty() {
            overrides.insert(function_id.to_owned(), limits);
        }
    }

    fn max_inline_bytes(&self, function_id: &str, invocation: FunctionCallInvocationType) -> u64 {
        let limits = self
            .0
            .lock()
            .unwrap()
            .get(function_id)
            .copied()
            .unwrap_or_else(|| Limits::from_metadata(None));
        match invocation {
            FunctionCallInvocationType::Async => limits.asynchronous,
            _ => limits.sync,
        }
    }
}

impl ModalClient {
    pub(crate) async fn input_item(
        &self,
        function_id: &str,
        invocation: FunctionCallInvocationType,
        idx: i32,
        encoded: Vec<u8>,
    ) -> Result<FunctionPutInputsItem> {
        let limit = self
            .payload_limits
            .max_inline_bytes(function_id, invocation);
        let args = if encoded.len() as u64 > limit {
            ArgsOneof::ArgsBlobId(self.blob_create_and_put(&encoded).await?)
        } else {
            ArgsOneof::Args(encoded)
        };
        Ok(FunctionPutInputsItem {
            idx,
            input: Some(FunctionInput {
                data_format: DataFormat::Cbor as i32,
                args_oneof: Some(args),
                ..Default::default()
            }),
            ..Default::default()
        })
    }

    /// Download only successful results. Failed retries can carry exception
    /// data in another format and must retain the original server error.
    pub(crate) async fn read_invocation(
        &self,
        result: GenericResult,
        data_format: DataFormat,
        context: &str,
        remaining: Duration,
    ) -> Result<Invocation> {
        match result_status(Some(&result)) {
            ResultState::Success => {
                let data = match result.data_oneof {
                    Some(DataOneof::Data(bytes)) => bytes,
                    Some(DataOneof::DataBlobId(id)) => {
                        tokio::time::timeout(remaining, self.blob_get(id))
                            .await
                            .map_err(|_| {
                                Error::deadline("function result blob download timed out")
                            })??
                    }
                    None => Vec::new(),
                };
                Ok(Invocation { data, data_format })
            }
            ResultState::Failure(status) => Err(invocation_failure(context, status, &result)),
            ResultState::Pending => {
                Err(Error::build("function call output had no finished result"))
            }
        }
    }
}
