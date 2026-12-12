//! Tauri commands that expose `terminl-pty` sessions to the frontend.
//!
//! Each session streams *frames* over one IPC channel, so output and the exit
//! notification arrive in order (Tauri orders messages within a channel, not
//! across channels):
//!
//! - `[FRAME_OUTPUT, bytes...]`: process output
//! - `[FRAME_EXIT, code as u32 LE]`: the process exited; always the last frame
//!
//! Output is flow-controlled: the reader thread stops sending once
//! [`HIGH_WATER`] bytes are unacknowledged, until the frontend calls `pty_ack`
//! after xterm.js has processed them. Without this a fast producer grows
//! memory without bound.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::{AppHandle, Manager, State, Window};
use terminl_pty::{Session, SpawnOptions};

/// Upper bound for a terminal dimension; guards against nonsense from the webview.
const MAX_DIM: u16 = 2000;
/// Upper bound on live sessions across all windows.
const MAX_SESSIONS: usize = 64;
/// Unacknowledged output bytes at which the reader pauses.
const HIGH_WATER: usize = 4 * 1024 * 1024;

const FRAME_OUTPUT: u8 = 0;
const FRAME_EXIT: u8 = 1;

/// Output flow control shared by a session's reader thread and the commands.
#[derive(Default)]
struct Flow {
    state: Mutex<FlowState>,
    room: Condvar,
}

#[derive(Default)]
struct FlowState {
    unacked: usize,
    /// Set when the session is being torn down: stop waiting and stop sending.
    closed: bool,
}

impl Flow {
    /// Block until there is room to send more output. Returns false once closed.
    fn wait_for_room(&self) -> bool {
        let mut st = lock(&self.state);
        while st.unacked >= HIGH_WATER && !st.closed {
            st = self
                .room
                .wait_timeout(st, Duration::from_secs(1))
                .map(|(g, _)| g)
                .unwrap_or_else(|e| e.into_inner().0);
        }
        !st.closed
    }

    fn sent(&self, n: usize) {
        lock(&self.state).unacked += n;
    }

    fn ack(&self, n: usize) {
        let mut st = lock(&self.state);
        st.unacked = st.unacked.saturating_sub(n);
        self.room.notify_all();
    }

    fn close(&self) {
        lock(&self.state).closed = true;
        self.room.notify_all();
    }
}

struct Entry {
    session: Session,
    flow: Arc<Flow>,
    /// Label of the window that owns the session.
    window: String,
}

#[derive(Default)]
struct Table {
    live: HashMap<u32, Entry>,
    /// Sessions whose process exited before `pty_spawn` inserted them.
    exited_early: HashSet<u32>,
}

#[derive(Default)]
pub struct Sessions {
    next_id: AtomicU32,
    table: Mutex<Table>,
}

impl Sessions {
    fn table(&self) -> MutexGuard<'_, Table> {
        lock(&self.table)
    }

    fn with<T>(
        &self,
        id: u32,
        f: impl FnOnce(&mut Entry) -> anyhow::Result<T>,
    ) -> Result<T, String> {
        let mut table = self.table();
        let entry = table
            .live
            .get_mut(&id)
            .ok_or_else(|| format!("no session {id}"))?;
        f(entry).map_err(|e| format!("{e:#}"))
    }

    /// Kill and forget every session owned by `window`.
    pub fn close_window(&self, window: &str) {
        let doomed: Vec<Entry> = {
            let mut table = self.table();
            let ids: Vec<u32> = table
                .live
                .iter()
                .filter(|(_, e)| e.window == window)
                .map(|(id, _)| *id)
                .collect();
            ids.iter().filter_map(|id| table.live.remove(id)).collect()
        };
        // Dropped outside the lock: closing a pseudo-console can be slow.
        for entry in doomed {
            entry.flow.close();
        }
    }
}

/// Lock ignoring poisoning: the guarded values stay valid if a holder panicked.
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn check_dims(cols: u16, rows: u16) -> Result<(), String> {
    if cols == 0 || rows == 0 || cols > MAX_DIM || rows > MAX_DIM {
        return Err(format!("invalid terminal size {cols}x{rows}"));
    }
    Ok(())
}

fn frame(tag: u8, payload: &[u8]) -> InvokeResponseBody {
    let mut buf = Vec::with_capacity(payload.len() + 1);
    buf.push(tag);
    buf.extend_from_slice(payload);
    InvokeResponseBody::Raw(buf)
}

/// Start the default shell for the calling window. Runs off the UI thread:
/// creating a pseudo-console and a process takes tens of milliseconds.
#[tauri::command(async)]
pub fn pty_spawn(
    app: AppHandle,
    window: Window,
    sessions: State<'_, Sessions>,
    cols: u16,
    rows: u16,
    frames: Channel<InvokeResponseBody>,
) -> Result<u32, String> {
    check_dims(cols, rows)?;
    if sessions.table().live.len() >= MAX_SESSIONS {
        return Err(format!("too many sessions (limit {MAX_SESSIONS})"));
    }
    let id = sessions.next_id.fetch_add(1, Ordering::Relaxed);
    let flow = Arc::new(Flow::default());

    let out_flow = Arc::clone(&flow);
    let out_frames = frames.clone();
    let on_output = move |bytes: &[u8]| {
        if out_flow.wait_for_room() {
            out_flow.sent(bytes.len());
            let _ = out_frames.send(frame(FRAME_OUTPUT, bytes));
        }
    };
    let on_exit = move |code: u32| {
        let _ = frames.send(frame(FRAME_EXIT, &code.to_le_bytes()));
        let sessions = app.state::<Sessions>();
        let removed = {
            let mut table = sessions.table();
            let removed = table.live.remove(&id);
            if removed.is_none() {
                table.exited_early.insert(id);
            }
            removed
        };
        drop(removed);
    };

    let session = Session::spawn(
        &SpawnOptions::default_shell(),
        cols,
        rows,
        on_output,
        on_exit,
    )
    .map_err(|e| format!("{e:#}"))?;

    let mut table = sessions.table();
    if !table.exited_early.remove(&id) {
        let window = window.label().to_string();
        table.live.insert(
            id,
            Entry {
                session,
                flow,
                window,
            },
        );
    }
    Ok(id)
}

/// Send input. `binary` input (legacy mouse reports) maps each char to one byte.
#[tauri::command]
pub fn pty_write(
    sessions: State<'_, Sessions>,
    id: u32,
    data: String,
    binary: bool,
) -> Result<(), String> {
    let bytes = if binary {
        data.chars()
            .map(|c| {
                u8::try_from(u32::from(c)).map_err(|_| "binary input must be bytes".to_string())
            })
            .collect::<Result<Vec<u8>, String>>()?
    } else {
        data.into_bytes()
    };
    sessions.with(id, |e| e.session.write(bytes))
}

/// The frontend has processed `bytes` of output.
#[tauri::command]
pub fn pty_ack(sessions: State<'_, Sessions>, id: u32, bytes: usize) -> Result<(), String> {
    sessions.with(id, |e| {
        e.flow.ack(bytes);
        Ok(())
    })
}

#[tauri::command]
pub fn pty_resize(
    sessions: State<'_, Sessions>,
    id: u32,
    cols: u16,
    rows: u16,
) -> Result<(), String> {
    check_dims(cols, rows)?;
    sessions.with(id, |e| e.session.resize(cols, rows))
}

/// Kill a session. The exit frame still arrives.
#[tauri::command]
pub fn pty_kill(sessions: State<'_, Sessions>, id: u32) -> Result<(), String> {
    sessions.with(id, |e| {
        e.flow.close();
        e.session.kill();
        Ok(())
    })
}

/// Called when a page loads: ends sessions left over from before a reload.
#[tauri::command]
pub fn pty_reset(window: Window, sessions: State<'_, Sessions>) {
    sessions.close_window(window.label());
}
