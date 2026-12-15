//! Download a small file from an existing V2 Volume without launching a function.

use modal_rust::Volume;

#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args == ["--help"] {
        println!("download <volume> <path>");
        return Ok(());
    }
    let [name, path] = args.as_slice() else {
        anyhow::bail!("usage: download <volume> <path>");
    };
    let volume = Volume::lookup(name).await?;
    let data = volume.read_file(path).await?;
    println!("Downloaded {} bytes from {name}/{path}", data.len());
    Ok(())
}
