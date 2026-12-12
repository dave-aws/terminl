//! Spike S1: raw PTY throughput, without any rendering.
//!
//! Runs a producer in a pseudo-console and reports how fast N MiB of output
//! comes back. Two producers:
//! - `chunked` (default): this binary re-run with `--emit`, writing 64 KiB at a time
//! - `type`: `cmd /c type <file>`, which writes in small pieces
//!
//!     cargo run --release -p terminl-pty --example throughput -- 100 [chunked|type]
//!
//! Place Microsoft's conpty.dll + OpenConsole.exe next to the binary to
//! measure the current ConPTY instead of the one built into Windows.

use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Arc};
use std::time::Instant;

use terminl_pty::{Session, SpawnOptions};

const LINE: &str =
    "The quick brown fox jumps over the lazy dog 0123456789 ABCDEFGHIJKLMNOPQRSTUVWXYZ\r\n";
const CURSOR_QUERY: &[u8] = b"\x1b[6n";

/// Child mode: write `mib` MiB of lines to stdout in 64 KiB writes.
fn emit(mib: usize) -> anyhow::Result<()> {
    let chunk = LINE.repeat(64 * 1024 / LINE.len());
    let mut out = std::io::stdout().lock();
    for _ in 0..(mib * 1024 * 1024 / chunk.len()) {
        out.write_all(chunk.as_bytes())?;
    }
    out.flush()?;
    Ok(())
}

/// A file of `mib` MiB of lines for the `type` producer, created once.
fn test_file(mib: usize) -> anyhow::Result<PathBuf> {
    let path = std::env::temp_dir().join(format!("terminl-throughput-{mib}.txt"));
    if !path.exists() {
        let mut f = std::io::BufWriter::new(std::fs::File::create(&path)?);
        for _ in 0..(mib * 1024 * 1024 / LINE.len()) {
            f.write_all(LINE.as_bytes())?;
        }
    }
    Ok(path)
}

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let mib: usize = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(100);
    if args.get(1).map(String::as_str) == Some("--emit") {
        return emit(mib);
    }
    let mib: usize = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(100);
    let mode = args.get(2).map(String::as_str).unwrap_or("chunked");
    let opts = match mode {
        "type" => SpawnOptions::new("cmd.exe")
            .arg("/c")
            .arg("type")
            .arg(test_file(mib)?),
        _ => SpawnOptions::new(std::env::current_exe()?)
            .arg("--emit")
            .arg(mib.to_string()),
    };

    let received = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&received);
    let (exit_tx, exit_rx) = mpsc::channel();
    let (query_tx, query_rx) = mpsc::channel::<()>();

    let start = Instant::now();
    let session = Session::spawn(
        &opts,
        120,
        40,
        move |b| {
            // Answer ConPTY's startup cursor query, as a terminal would.
            if b.windows(CURSOR_QUERY.len()).any(|w| w == CURSOR_QUERY) {
                let _ = query_tx.send(());
            }
            counter.fetch_add(b.len(), Ordering::Relaxed);
        },
        move |code| exit_tx.send(code).unwrap(),
    )?;
    query_rx.recv()?;
    session.write(b"\x1b[1;1R".to_vec())?;
    let code = exit_rx.recv()?;
    let secs = start.elapsed().as_secs_f64();
    let got = received.load(Ordering::Relaxed) as f64 / 1048576.0;

    println!("producer: {mode}   exit code {code}");
    println!("content:  {mib} MiB, received {got:.1} MiB from ConPTY");
    println!("time:     {secs:.2} s");
    println!("rate:     {:.1} MiB/s of content", mib as f64 / secs);
    Ok(())
}
