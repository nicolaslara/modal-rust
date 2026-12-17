//! Per-input retries for synchronous maps. Only retain payloads when the
//! control plane explicitly delegates retries to this client.

use std::collections::BTreeMap;
use std::time::Duration;

use tokio::time::Instant;

use super::input_retry::RetryDelays;
use super::ResultState;
use crate::proto::api::generic_result::GenericStatus;
use crate::proto::api::{
    FunctionInput, FunctionPutInputsItem, FunctionPutInputsResponseItem, FunctionRetryInputsItem,
    FunctionRetryInputsRequest, FunctionRetryPolicy,
};
use crate::{Error, ModalClient, Result};

struct Input {
    original: FunctionInput,
    token: String,
    attempt: u32,
    delays: RetryDelays,
    retry_at: Option<Instant>,
}

#[derive(Default)]
pub(super) struct MapRetries {
    call_token: String,
    active: BTreeMap<i32, Input>,
}

impl MapRetries {
    pub(super) fn new(
        delegated: bool,
        policy: Option<FunctionRetryPolicy>,
        call_token: String,
        items: &[FunctionPutInputsItem],
    ) -> Self {
        let Some(policy) = policy.filter(|p| delegated && p.retries > 0) else {
            return Self::default();
        };
        let active = items
            .iter()
            .map(|item| {
                (
                    item.idx,
                    Input {
                        original: item
                            .input
                            .clone()
                            .expect("map inputs are built with a payload"),
                        token: String::new(),
                        attempt: 0,
                        delays: RetryDelays::new(policy),
                        retry_at: None,
                    },
                )
            })
            .collect();
        Self { call_token, active }
    }

    pub(super) fn accept(&mut self, items: Vec<FunctionPutInputsResponseItem>) -> Result<()> {
        if self.active.is_empty() {
            return Ok(());
        }
        for item in items {
            if let Some(input) = self.active.get_mut(&item.idx) {
                input.token = item.input_jwt;
            }
        }
        if self.call_token.is_empty() || self.active.values().any(|i| i.token.is_empty()) {
            return Err(Error::build("missing token for delegated map retries"));
        }
        Ok(())
    }

    pub(super) fn waiting_tokens(&self) -> Vec<String> {
        self.active
            .values()
            .filter(|input| input.retry_at.is_none())
            .map(|input| input.token.clone())
            .collect()
    }

    pub(super) fn next_retry_at(&self) -> Option<Instant> {
        self.active
            .values()
            .filter_map(|input| input.retry_at)
            .min()
    }

    /// An attempt number identifies stale duplicate outputs. Infrastructure
    /// failures advance this number without consuming the user retry budget.
    pub(super) fn is_final(
        &mut self,
        idx: i32,
        attempt: u32,
        state: ResultState,
        remaining: Duration,
    ) -> bool {
        if self.call_token.is_empty() {
            return true;
        }
        let Some(input) = self.active.get_mut(&idx) else {
            return false;
        };
        if attempt != input.attempt || input.retry_at.is_some() {
            return false;
        }
        let delay = match state {
            ResultState::Pending => return false,
            ResultState::Success | ResultState::Failure(GenericStatus::Terminated) => None,
            ResultState::Failure(GenericStatus::InternalFailure) => Some(Duration::ZERO),
            ResultState::Failure(_) => input.delays.next_delay(),
        };
        if let Some(delay) = delay.filter(|d| *d < remaining) {
            input.retry_at = Some(Instant::now() + delay);
            false
        } else {
            self.active.remove(&idx);
            true
        }
    }

    pub(super) async fn send_due(
        &mut self,
        client: &ModalClient,
        started: Instant,
        deadline: Duration,
    ) -> Result<()> {
        // A retry response contains only tokens, without input indices.
        // Send one input per request to associate each replacement token.
        for input in self.active.values_mut() {
            if input.retry_at.is_none_or(|at| at > Instant::now()) {
                continue;
            }
            if started.elapsed() >= deadline {
                return Err(Error::deadline("map deadline elapsed before retry"));
            }
            input.retry_at = None;
            input.attempt += 1;
            let req = FunctionRetryInputsRequest {
                function_call_jwt: self.call_token.clone(),
                inputs: vec![FunctionRetryInputsItem {
                    input_jwt: input.token.clone(),
                    input: Some(input.original.clone()),
                    retry_count: input.attempt,
                }],
            };
            let mut response = client
                .retry_rpc("function_retry_inputs", req, |mut stub, req| async move {
                    stub.function_retry_inputs(req).await
                })
                .await?;
            input.token = response
                .input_jwts
                .pop()
                .filter(|jwt| !jwt.is_empty() && response.input_jwts.is_empty())
                .ok_or_else(|| Error::build("expected one replacement token for map retry"))?;
        }
        Ok(())
    }
}
