//! PTY sessions for Terminl.
//!
//! A [`Session`] owns one pseudo-console (ConPTY on Windows) and the process
//! running in it. Output is delivered on a reader thread through a callback;
//! input is queued to a writer thread so callers never block on the pipe.
//!
//! The host must behave like a terminal: on startup ConPTY sends a cursor
//! position query (`ESC [ 6 n`) and the child does not run until the host
//! answers it (xterm.js does this automatically).
//!
//! Exit ordering: when the child exits, the waiter thread closes the
//! pseudo-console, waits for the reader to drain the remaining output, and only
//! then calls `on_exit`. This guarantees the exit notification arrives after
//! the last byte of output.

use std::ffi::OsString;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread;

use anyhow::{Context, Result, anyhow, bail};
use portable_pty::{ChildKiller, CommandBuilder, MasterPty, PtySize, native_pty_system};

/// Size of each read from the PTY. Large reads batch output, which keeps IPC
/// overhead per byte low when a program floods the terminal.
const READ_CHUNK: usize = 64 * 1024;

/// Largest single write accepted by [`Session::write`].
pub const MAX_WRITE: usize = 64 * 1024;

/// Writes that may be queued before [`Session::write`] reports the queue as
/// full. With [`MAX_WRITE`] this bounds queued input to 16 MiB per session.
const MAX_QUEUED_WRITES: usize = 256;

/// What to run in a session.
#[derive(Debug, Clone)]
pub struct SpawnOptions {
    pub program: OsString,
    pub args: Vec<OsString>,
    pub cwd: Option<PathBuf>,
    pub env: Vec<(OsString, OsString)>,
}

impl SpawnOptions {
    pub fn new(program: impl Into<OsString>) -> Self {
        Self {
            program: program.into(),
            args: Vec::new(),
            cwd: None,
            env: Vec::new(),
        }
    }

    pub fn arg(mut self, arg: impl Into<OsString>) -> Self {
        self.args.push(arg.into());
        self
    }

    pub fn cwd(mut self, cwd: impl Into<PathBuf>) -> Self {
        self.cwd = Some(cwd.into());
        self
    }

    pub fn env(mut self, key: impl Into<OsString>, value: impl Into<OsString>) -> Self {
        self.env.push((key.into(), value.into()));
        self
    }

    /// The user's default shell: PowerShell 7 if installed, then Windows
    /// PowerShell, then cmd.exe. Starts in the user's home directory.
    pub fn default_shell() -> Self {
        let program = ["pwsh.exe", "powershell.exe"]
            .into_iter()
            .find(|exe| find_in_path(exe).is_some())
            .unwrap_or("cmd.exe");
        let mut opts = Self::new(program);
        if let Some(home) = std::env::var_os("USERPROFILE") {
            opts.cwd = Some(home.into());
        }
        opts
    }

    fn to_command(&self) -> CommandBuilder {
        let mut cmd = CommandBuilder::new(&self.program);
        cmd.args(&self.args);
        if let Some(cwd) = &self.cwd {
            cmd.cwd(cwd);
        }
        // Identify the terminal to programs running inside it.
        cmd.env("TERM", "xterm-256color");
        cmd.env("COLORTERM", "truecolor");
        cmd.env("TERM_PROGRAM", "Terminl");
        cmd.env("TERM_PROGRAM_VERSION", env!("CARGO_PKG_VERSION"));
        for (k, v) in &self.env {
            cmd.env(k, v);
        }
        cmd
    }
}

/// Look up an executable on PATH.
pub fn find_in_path(exe: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join(exe))
        .find(|p| p.is_file())
}

type Master = Arc<Mutex<Option<Box<dyn MasterPty + Send>>>>;
type Writer = Arc<Mutex<Option<Box<dyn Write + Send>>>>;

/// Lock ignoring poisoning: the guarded values stay valid if a holder panicked.
fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// A running process attached to a pseudo-console.
///
/// Dropping a `Session` kills its process. The background threads then clean
/// themselves up and `on_exit` still fires.
pub struct Session {
    master: Master,
    input: mpsc::SyncSender<Vec<u8>>,
    killer: Box<dyn ChildKiller + Send + Sync>,
    pid: Option<u32>,
}

impl Session {
    /// Start `opts` in a new pseudo-console of `cols` x `rows`.
    ///
    /// `on_output` is called on a background thread with each chunk of
    /// output. `on_exit` is called once, after all output has been delivered,
    /// with the process exit code.
    pub fn spawn(
        opts: &SpawnOptions,
        cols: u16,
        rows: u16,
        mut on_output: impl FnMut(&[u8]) + Send + 'static,
        on_exit: impl FnOnce(u32) + Send + 'static,
    ) -> Result<Self> {
        let pair = native_pty_system()
            .openpty(size(cols, rows))
            .context("failed to open pseudo-console")?;
        let mut child = pair
            .slave
            .spawn_command(opts.to_command())
            .with_context(|| format!("failed to start {:?}", opts.program))?;
        // The slave end must be closed in this process, or the pseudo-console
        // stays open after the child exits and the reader never sees EOF.
        drop(pair.slave);

        let pid = child.process_id();
        let killer = child.clone_killer();
        let mut reader = pair
            .master
            .try_clone_reader()
            .context("failed to clone PTY reader")?;
        // Shared so the waiter can close it: ConPTY does not shut down (and
        // the reader never sees EOF) while the input pipe is still open.
        let writer: Writer = Arc::new(Mutex::new(Some(
            pair.master
                .take_writer()
                .context("failed to take PTY writer")?,
        )));
        let master: Master = Arc::new(Mutex::new(Some(pair.master)));

        let reader_thread = thread::Builder::new()
            .name("pty-reader".into())
            .spawn(move || {
                let mut buf = vec![0u8; READ_CHUNK];
                loop {
                    match reader.read(&mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => on_output(&buf[..n]),
                    }
                }
            })?;

        let (input, input_rx) = mpsc::sync_channel::<Vec<u8>>(MAX_QUEUED_WRITES);
        let thread_writer = Arc::clone(&writer);
        thread::Builder::new()
            .name("pty-writer".into())
            .spawn(move || {
                // Ends when the Session (the only Sender) is dropped or the
                // waiter has closed the pipe.
                for data in input_rx {
                    let mut guard = lock(&thread_writer);
                    let Some(w) = guard.as_mut() else { break };
                    if w.write_all(&data).and_then(|()| w.flush()).is_err() {
                        break;
                    }
                }
            })?;

        let waiter_master = Arc::clone(&master);
        thread::Builder::new()
            .name("pty-waiter".into())
            .spawn(move || {
                let code = child.wait().map(|s| s.exit_code()).unwrap_or(u32::MAX);
                // Close input, then the pseudo-console. That flushes the
                // remaining output and makes the reader hit EOF.
                // Take each value out before dropping it, so no lock is held
                // while the pseudo-console closes (that can take a while).
                let w = lock(&writer).take();
                drop(w);
                let m = lock(&waiter_master).take();
                drop(m);
                let _ = reader_thread.join();
                on_exit(code);
            })?;

        Ok(Self {
            master,
            input,
            killer,
            pid,
        })
    }

    /// Queue bytes to send to the process. Never blocks: fails if `data` is
    /// larger than [`MAX_WRITE`] or too much input is already queued.
    pub fn write(&self, data: impl Into<Vec<u8>>) -> Result<()> {
        let data = data.into();
        if data.len() > MAX_WRITE {
            bail!(
                "write of {} bytes exceeds the {MAX_WRITE}-byte limit",
                data.len()
            );
        }
        self.input.try_send(data).map_err(|e| match e {
            mpsc::TrySendError::Full(_) => anyhow!("session input queue is full"),
            mpsc::TrySendError::Disconnected(_) => anyhow!("session input is closed"),
        })
    }

    /// Resize the pseudo-console. A no-op after the process has exited.
    pub fn resize(&self, cols: u16, rows: u16) -> Result<()> {
        let guard = lock(&self.master);
        match guard.as_ref() {
            Some(master) => master
                .resize(size(cols, rows))
                .context("failed to resize pseudo-console"),
            None => Ok(()),
        }
    }

    pub fn pid(&self) -> Option<u32> {
        self.pid
    }

    /// Kill the process. `on_exit` still fires.
    ///
    /// The pseudo-console is then closed, which also ends console programs the
    /// process started. Like Windows Terminal, processes with their own
    /// console or window (GUI apps) are left running.
    ///
    /// Returns nothing: portable-pty 0.9 inverts the success check of
    /// `TerminateProcess` on Windows (success reports "os error 0", failure
    /// reports Ok), so its result carries no information. Callers learn the
    /// outcome from `on_exit`.
    pub fn kill(&mut self) {
        let _ = self.killer.kill();
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // Already-exited processes return an error here, which is fine.
        let _ = self.killer.kill();
    }
}

fn size(cols: u16, rows: u16) -> PtySize {
    // ConPTY rejects a zero dimension.
    PtySize {
        cols: cols.max(1),
        rows: rows.max(1),
        pixel_width: 0,
        pixel_height: 0,
    }
}
