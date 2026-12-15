//! Run one command in a Modal Sandbox. Command execution is separate from
//! the Function runner and does not upload project sources.

use std::time::Duration;

use crate::proto::api::{self, generic_result::GenericStatus, FileDescriptor};
use crate::{Error, ImageSpec, ModalClient, Result};

/// Handle to the initial process in a Sandbox. Dropping the handle does
/// not stop the process. Use [`Self::terminate`] for early termination.
#[derive(Clone)]
pub struct Sandbox {
    client: ModalClient,
    id: String,
}

/// Outcome of the initial command. A timeout on the client is a separate
/// [`Error::Deadline`] and leaves the Sandbox running.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SandboxExit {
    Exited(i32),
    TimedOut,
    Terminated,
    Failed(String),
}

impl ModalClient {
    /// Resolve the named app and image, then start a single Sandbox. Each
    /// command argument is passed literally. No shell is inserted.
    pub async fn sandbox_create(
        &mut self,
        app: &str,
        image: &ImageSpec,
        args: &[&str],
        timeout_secs: u32,
    ) -> Result<Sandbox> {
        if app.trim().is_empty()
            || args.first().is_none_or(|arg| arg.is_empty())
            || timeout_secs == 0
            || args.iter().any(|arg| arg.contains('\0'))
        {
            return Err(Error::invalid(
                "a Sandbox requires an app, a valid command and a positive timeout",
            ));
        }
        let app_id = self.app_get_or_create_id(app, None).await?;
        let image_id = self.image_get_or_create(&app_id, image).await?;
        let request = api::SandboxCreateRequest {
            app_id,
            definition: Some(api::Sandbox {
                image_id,
                entrypoint_args: args.iter().map(|arg| (*arg).to_owned()).collect(),
                timeout_secs,
                resources: Some(api::Resources::default()),
                ..Default::default()
            }),
            ..Default::default()
        };
        // A lost reply can mean the command is already running. New creation
        // attempts would execute its side effects again.
        let id = self
            .stub()
            .sandbox_create(request)
            .await?
            .into_inner()
            .sandbox_id;
        if id.is_empty() {
            return Err(Error::build("SandboxCreate returned an empty sandbox_id"));
        }
        Ok(Sandbox {
            client: self.clone(),
            id,
        })
    }

    /// Attach to an existing Sandbox, checking its ID with a nonblocking poll.
    pub async fn sandbox_from_id(&self, id: &str) -> Result<Sandbox> {
        if id.trim().is_empty() {
            return Err(Error::invalid("empty sandbox_id"));
        }
        let sandbox = Sandbox {
            client: self.clone(),
            id: id.into(),
        };
        sandbox.poll().await?;
        Ok(sandbox)
    }
}

impl Sandbox {
    /// Start a command using configured credentials. A missing app is created.
    pub async fn create(
        app: &str,
        image: &ImageSpec,
        args: &[&str],
        timeout_secs: u32,
    ) -> Result<Self> {
        ModalClient::connect()
            .await?
            .sandbox_create(app, image, args, timeout_secs)
            .await
    }

    /// Attach using configured credentials.
    pub async fn from_id(id: &str) -> Result<Self> {
        ModalClient::connect().await?.sandbox_from_id(id).await
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    async fn wait_once(&self, timeout: f32) -> Result<Option<SandboxExit>> {
        let request = api::SandboxWaitRequest {
            sandbox_id: self.id.clone(),
            timeout,
        };
        let response = self
            .client
            .retry_rpc("sandbox_wait", request, |mut stub, req| async move {
                stub.sandbox_wait(req).await
            })
            .await?;
        let Some(result) = response.result else {
            return Ok(None);
        };
        let status = GenericStatus::try_from(result.status)
            .map_err(|_| Error::build(format!("unknown Sandbox status {}", result.status)))?;
        Ok(Some(match status {
            GenericStatus::Unspecified => return Ok(None),
            GenericStatus::Success => SandboxExit::Exited(result.exitcode),
            GenericStatus::Failure if result.exitcode != 0 => SandboxExit::Exited(result.exitcode),
            GenericStatus::Timeout | GenericStatus::IdleTimeout => SandboxExit::TimedOut,
            GenericStatus::Terminated => SandboxExit::Terminated,
            _ => SandboxExit::Failed(if result.exception.is_empty() {
                status.as_str_name().to_owned()
            } else {
                result.exception
            }),
        }))
    }

    /// Check once without waiting for the process to finish.
    pub async fn poll(&self) -> Result<Option<SandboxExit>> {
        self.wait_once(0.0).await
    }

    /// Wait up to `timeout` locally. Use [`Self::poll`] to check without waiting.
    pub async fn wait(&self, timeout: Duration) -> Result<SandboxExit> {
        tokio::time::timeout(timeout, async {
            loop {
                if let Some(exit) = self.wait_once(30.0).await? {
                    return Ok(exit);
                }
            }
        })
        .await
        .map_err(|_| Error::deadline(format!("waiting for Sandbox {}", self.id)))?
    }

    /// Request termination. Use [`Self::wait`] to confirm the final status.
    pub async fn terminate(&self) -> Result<()> {
        self.client
            .stub()
            .sandbox_terminate(api::SandboxTerminateRequest {
                sandbox_id: self.id.clone(),
            })
            .await?;
        Ok(())
    }

    /// Read standard output from the beginning until EOF. Errors if the
    /// UTF-8 data exceeds `max_bytes` or the local deadline expires.
    pub async fn stdout(&self, max_bytes: usize, timeout: Duration) -> Result<String> {
        self.read_logs(FileDescriptor::Stdout, max_bytes, timeout)
            .await
    }

    /// Read standard error with the same bounds as [`Self::stdout`].
    pub async fn stderr(&self, max_bytes: usize, timeout: Duration) -> Result<String> {
        self.read_logs(FileDescriptor::Stderr, max_bytes, timeout)
            .await
    }

    async fn read_logs(&self, fd: FileDescriptor, max: usize, timeout: Duration) -> Result<String> {
        let mut req = api::SandboxGetLogsRequest {
            sandbox_id: self.id.clone(),
            file_descriptor: fd.into(),
            timeout: 55.0,
            last_entry_id: String::new(),
        };
        tokio::time::timeout(timeout, async {
            let mut out = String::new();
            loop {
                let mut stream = self
                    .client
                    .stub()
                    .sandbox_get_logs(req.clone())
                    .await?
                    .into_inner();
                while let Some(batch) = stream.message().await? {
                    for item in batch.items {
                        if item.data.len() > max - out.len() {
                            return Err(Error::build(format!(
                                "Sandbox output exceeds {max} bytes"
                            )));
                        }
                        out.push_str(&item.data);
                    }
                    if batch.eof {
                        return Ok(out);
                    }
                    if !batch.entry_id.is_empty() {
                        req.last_entry_id = batch.entry_id;
                    }
                }
            }
        })
        .await
        .map_err(|_| Error::deadline(format!("reading Sandbox {} logs", self.id)))?
    }
}
