use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use terminl_pty::{Session, SpawnOptions};

const TIMEOUT: Duration = Duration::from_secs(20);

const CURSOR_QUERY: &[u8] = b"[6n";

type Output = Arc<Mutex<Vec<u8>>>;
/// (exit code, bytes of output received when `on_exit` fired)
type ExitRx = mpsc::Receiver<(u32, usize)>;

/// Spawns `opts`, returns (session, collected output, exit receiver).
///
/// Acts like a minimal terminal: answers ConPTY's startup cursor position
/// query, without which the child never runs.
fn start(opts: SpawnOptions) -> (Session, Output, ExitRx) {
    let out = Arc::new(Mutex::new(Vec::new()));
    let (tx, rx) = mpsc::channel();
    let (query_tx, query_rx) = mpsc::channel::<()>();
    let sink = Arc::clone(&out);
    let at_exit = Arc::clone(&out);
    let session = Session::spawn(
        &opts,
        80,
        24,
        move |b| {
            if b.windows(CURSOR_QUERY.len()).any(|w| w == CURSOR_QUERY) {
                let _ = query_tx.send(());
            }
            sink.lock().unwrap().extend_from_slice(b);
        },
        // Record how much output had arrived when exit fired.
        move |code| tx.send((code, at_exit.lock().unwrap().len())).unwrap(),
    )
    .expect("spawn");
    query_rx
        .recv_timeout(TIMEOUT)
        .expect("ConPTY should send a cursor query");
    session.write(b"[1;1R".to_vec()).unwrap();
    (session, out, rx)
}

fn text(out: &Output) -> String {
    String::from_utf8_lossy(&out.lock().unwrap()).into_owned()
}

#[test]
fn output_arrives_before_exit_with_exit_code() {
    let opts = SpawnOptions::new("cmd.exe")
        .arg("/c")
        .arg("echo terminl-marker & exit 3");
    let (_s, out, exit) = start(opts);
    let (code, len_at_exit) = exit.recv_timeout(TIMEOUT).expect("process should exit");
    assert_eq!(code, 3);
    let all = text(&out);
    assert!(all.contains("terminl-marker"), "output was: {all:?}");
    assert_eq!(
        len_at_exit,
        out.lock().unwrap().len(),
        "output arrived after on_exit"
    );
}

#[test]
fn input_reaches_the_process() {
    let (s, out, exit) = start(SpawnOptions::new("cmd.exe").arg("/q").arg("/k"));
    s.write(b"echo from-input-%USERNAME:~0,0%ok\r\n".to_vec())
        .unwrap();
    s.write(b"exit 0\r\n".to_vec()).unwrap();
    let (code, _) = exit.recv_timeout(TIMEOUT).expect("process should exit");
    assert_eq!(code, 0);
    // The %...% expansion proves cmd evaluated the line rather than us
    // matching our own echoed keystrokes.
    assert!(
        text(&out).contains("from-input-ok"),
        "output was: {:?}",
        text(&out)
    );
}

#[test]
fn terminal_environment_is_set() {
    let opts = SpawnOptions::new("cmd.exe")
        .arg("/c")
        .arg("echo [%TERM_PROGRAM%][%COLORTERM%]");
    let (_s, out, exit) = start(opts);
    exit.recv_timeout(TIMEOUT).expect("process should exit");
    assert!(
        text(&out).contains("[Terminl][truecolor]"),
        "output was: {:?}",
        text(&out)
    );
}

#[test]
fn resize_is_seen_by_the_process() {
    let (s, out, exit) = start(SpawnOptions::new("cmd.exe").arg("/q").arg("/k"));
    s.resize(132, 50).unwrap();
    std::thread::sleep(Duration::from_millis(300));
    s.write(b"mode con\r\nexit 0\r\n".to_vec()).unwrap();
    exit.recv_timeout(TIMEOUT).expect("process should exit");
    let t = text(&out);
    assert!(t.contains("132"), "expected 132 columns in: {t:?}");
}

#[test]
fn dropping_a_session_kills_the_process_and_still_reports_exit() {
    let (s, _out, exit) = start(SpawnOptions::new("cmd.exe").arg("/q").arg("/k"));
    drop(s);
    exit.recv_timeout(TIMEOUT)
        .expect("on_exit should fire after drop");
}

#[test]
fn resize_after_exit_is_a_no_op() {
    let (s, _out, exit) = start(SpawnOptions::new("cmd.exe").arg("/c").arg("exit 0"));
    exit.recv_timeout(TIMEOUT).unwrap();
    s.resize(100, 30).unwrap();
}

#[test]
fn kill_ends_the_process() {
    let (mut s, _out, exit) = start(SpawnOptions::new("cmd.exe").arg("/q").arg("/k"));
    s.kill();
    exit.recv_timeout(TIMEOUT)
        .expect("on_exit should fire after kill");
}

#[test]
fn oversized_write_is_rejected() {
    let (s, _out, _exit) = start(SpawnOptions::new("cmd.exe").arg("/q").arg("/k"));
    assert!(s.write(vec![b'a'; terminl_pty::MAX_WRITE + 1]).is_err());
    assert!(s.write(vec![b'a'; 16]).is_ok());
}

#[test]
fn default_shell_exists() {
    let opts = SpawnOptions::default_shell();
    let exe = opts.program.to_string_lossy().into_owned();
    assert!(
        terminl_pty::find_in_path(&exe).is_some() || exe == "cmd.exe",
        "{exe}"
    );
}

/// Whether `ping.exe` with `pid` is still running. Matching the image name
/// as well as the PID guards against the PID being reused.
fn is_running(pid: u32) -> bool {
    let out = std::process::Command::new("tasklist")
        .args([
            "/NH",
            "/FO",
            "CSV",
            "/FI",
            &format!("PID eq {pid}"),
            "/FI",
            "IMAGENAME eq ping.exe",
        ])
        .output()
        .expect("tasklist");
    String::from_utf8_lossy(&out.stdout).contains(&format!("\"{pid}\""))
}

/// Force-kills the grandchild when dropped, so a failing assertion never
/// leaves a 10-minute `ping` behind.
struct KillOnDrop(u32);

impl Drop for KillOnDrop {
    fn drop(&mut self) {
        let _ = std::process::Command::new("taskkill")
            .args(["/F", "/PID", &self.0.to_string()])
            .output();
    }
}

/// Polls until `pid` has exited or `within` elapses; returns whether it exited.
fn exits_within(pid: u32, within: Duration) -> bool {
    let deadline = std::time::Instant::now() + within;
    while std::time::Instant::now() < deadline {
        if !is_running(pid) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    !is_running(pid)
}

/// Starts a long-running grandchild with `start_expr` (a PowerShell
/// expression yielding a Process), kills the session, and returns whether
/// the grandchild exited `within` that time. Cleans up survivors.
fn grandchild_exits_on_kill(start_expr: &str, within: Duration) -> bool {
    let script = format!("$p = {start_expr}; Write-Output \"GPID=$($p.Id)=\"; Start-Sleep 600");
    let opts = SpawnOptions::new("powershell.exe")
        .arg("-NoProfile")
        .arg("-Command")
        .arg(script);
    let (mut s, out, exit) = start(opts);
    let deadline = std::time::Instant::now() + TIMEOUT;
    let pid: u32 = loop {
        let t = text(&out);
        if let Some(rest) = t.split("GPID=").nth(1)
            && let Some((id, _)) = rest.split_once('=')
            && let Ok(id) = id.trim().parse()
        {
            break id;
        }
        assert!(std::time::Instant::now() < deadline, "no GPID in: {t:?}");
        std::thread::sleep(Duration::from_millis(50));
    };
    let _cleanup = KillOnDrop(pid);
    assert!(is_running(pid), "grandchild {pid} should be running");
    s.kill();
    exit.recv_timeout(TIMEOUT).expect("on_exit should fire");
    exits_within(pid, within)
}

/// Closing the pseudo-console ends every process attached to it, so a
/// session's console programs (dev servers, builds) die with it.
#[test]
fn kill_ends_console_grandchildren() {
    assert!(
        grandchild_exits_on_kill(
            "Start-Process ping -ArgumentList '-n','600','127.0.0.1' -NoNewWindow -PassThru",
            Duration::from_secs(15)
        ),
        "console grandchild survived session kill"
    );
}

/// Like Windows Terminal, processes with their own console or window (GUI
/// apps such as `code .`) outlive the session. This is deliberate: a Job
/// Object with kill-on-close would end them too.
#[test]
fn kill_leaves_grandchildren_with_their_own_console() {
    assert!(
        !grandchild_exits_on_kill(
            "Start-Process ping -ArgumentList '-n','600','127.0.0.1' -WindowStyle Hidden -PassThru",
            Duration::from_secs(5)
        ),
        "a grandchild with its own console should outlive the session"
    );
}
