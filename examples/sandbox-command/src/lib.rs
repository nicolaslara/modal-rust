//! Run one Python command in an isolated container.

use modal_rust::{sdk::ImageSpec, Sandbox, SandboxExit};
use std::time::Duration;

pub const COMMAND: &[&str] = &["python", "-c", "print(40 + 2)"];

pub async fn add(app: &str) -> Result<String, Box<dyn std::error::Error>> {
    let sandbox = Sandbox::create(app, &ImageSpec::default_base(), COMMAND, 60).await?;
    let timeout = Duration::from_secs(90);
    let status = match sandbox.wait(timeout).await {
        Ok(status) => status,
        Err(err) => {
            sandbox.terminate().await?;
            return Err(err.into());
        }
    };
    if status != SandboxExit::Exited(0) {
        let detail = sandbox.stderr(4096, timeout).await?;
        return Err(format!("Sandbox ended with {status:?} {detail}").into());
    }
    Ok(sandbox.stdout(4096, timeout).await?)
}
