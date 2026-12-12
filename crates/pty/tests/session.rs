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
