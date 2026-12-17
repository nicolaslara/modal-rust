//! Upload to an existing V2 Volume without overwriting a file.

use modal_rust::Volume;
use std::path::Path;

#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args == ["--help"] {
        println!("upload <volume> <local-file> <remote-path>");
        return Ok(());
    }
    let [name, local, remote] = args.as_slice() else {
        anyhow::bail!("usage: upload <volume> <local-file> <remote-path>");
    };
    let volume = Volume::lookup(name).await?;
    let stats = volume.put(Path::new(local), remote, false).await?;
    println!("Uploaded {} bytes in {} files", stats.bytes, stats.files);
    Ok(())
}
