use example_sandbox_command::{add, COMMAND};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    if std::env::var("RUN_REMOTE").as_deref() == Ok("1") {
        let output = add("modal-rust-sandbox-example").await?;
        assert_eq!(output.trim(), "42");
        print!("{output}");
    } else {
        println!("Planned command {COMMAND:?}");
    }
    Ok(())
}
