//! Exercise the real runner entry point without publishing a noisy example function.
use std::process::Command;

#[modal_rust::function]
fn echo(name: String) -> anyhow::Result<String> {
    if name == "A" {
        println!("processing A");
        println!(r#"{{"ok":true,"value":"fake"}}"#);
        assert!(Command::new("echo").arg("child log").status()?.success());
    }
    Ok(name)
}

fn main() {
    if matches!(
        std::env::args().nth(1).as_deref(),
        Some("--serve" | "--entrypoint")
    ) {
        std::process::exit(modal_rust::run_cli_from_inventory());
    }

    if cfg!(unix) {
        let status = Command::new("python3")
            .args(["-I", "-B", "tests/stdout.py"])
            .arg(std::env::current_exe().unwrap())
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .status()
            .unwrap();
        assert!(status.success());
    }
}
