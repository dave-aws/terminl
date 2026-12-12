// Hide the console window in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod pty;

use tauri::{Manager, WindowEvent};

fn main() {
    restrict_dll_search();

    tauri::Builder::default()
        .manage(pty::Sessions::default())
        .invoke_handler(tauri::generate_handler![
            pty::pty_spawn,
            pty::pty_write,
            pty::pty_ack,
            pty::pty_resize,
            pty::pty_kill,
            pty::pty_reset,
        ])
        .on_window_event(|window, event| {
            if let WindowEvent::Destroyed = event {
                window.state::<pty::Sessions>().close_window(window.label());
            }
        })
        .run(tauri::generate_context!())
        .expect("error while running Terminl");
}

/// Load DLLs only from the application directory and System32.
///
/// portable-pty loads `conpty.dll` by bare name. With the default search order
/// a missing copy next to the executable would fall through to the current
/// directory and PATH, where a planted DLL could be picked up.
fn restrict_dll_search() {
    use windows_sys::Win32::System::LibraryLoader::{
        SetDefaultDllDirectories, LOAD_LIBRARY_SEARCH_APPLICATION_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32,
    };
    // SAFETY: plain Win32 call with constant flags; no pointers involved.
    let ok = unsafe {
        SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_APPLICATION_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32)
    };
    if ok == 0 {
        eprintln!("warning: SetDefaultDllDirectories failed; using the default DLL search order");
    }
}
