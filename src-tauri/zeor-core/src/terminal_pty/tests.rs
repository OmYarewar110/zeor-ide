use super::TerminalManager;
use parking_lot::Mutex;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tempfile::tempdir;

#[cfg(target_os = "windows")]
#[test]
fn detects_powershell_profile_and_spawns_pty() {
    let mgr = TerminalManager::new();
    let profiles = mgr.list_profiles();
    assert!(!profiles.is_empty());
    assert!(profiles.iter().any(|p| p.kind == "powershell"));

    let dir = tempdir().unwrap();
    let output = Arc::new(Mutex::new(String::new()));
    let output_clone = Arc::clone(&output);

    let sid = mgr
        .spawn_session(
            "powershell",
            dir.path(),
            100,
            30,
            move |_id, chunk| {
                output_clone.lock().push_str(&chunk);
            },
            |_id| {},
        )
        .unwrap();

    mgr.resize(&sid, 100, 30).unwrap();

    // ConPTY / PSReadLine queries cursor position via CSI 6n; xterm.js answers this in the UI.
    let dsr_deadline = Instant::now() + Duration::from_secs(4);
    let mut answered_dsr = false;
    while Instant::now() < dsr_deadline {
        if output.lock().contains("\x1b[6n") {
            let _ = mgr.write(&sid, "\x1b[1;1R");
            answered_dsr = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    if !answered_dsr {
        let _ = mgr.write(&sid, "\x1b[1;1R");
    }

    std::thread::sleep(Duration::from_millis(250));
    mgr.write(&sid, "Write-Output ZEOR_PTY_OK\r").unwrap();

    let deadline = Instant::now() + Duration::from_secs(12);
    while Instant::now() < deadline {
        let snap = output.lock().clone();
        if snap.contains("\x1b[6n") {
            let _ = mgr.write(&sid, "\x1b[1;1R");
        }
        if snap.contains("ZEOR_PTY_OK") {
            break;
        }
        std::thread::sleep(Duration::from_millis(80));
    }

    let captured = output.lock().clone();
    assert!(captured.contains("ZEOR_PTY_OK"), "PTY output was: {captured:?}");
    mgr.close(&sid).unwrap();
}

#[cfg(not(target_os = "windows"))]
#[test]
fn detects_unix_shell_profile_and_runs_harness() {
    let mgr = TerminalManager::new();
    let profiles = mgr.list_profiles();
    assert!(!profiles.is_empty());
    assert!(profiles.iter().any(|p| p.kind == "sh"));

    let dir = tempdir().unwrap();
    let (code, output) = mgr
        .run_harness_command(
            dir.path(),
            dir.path(),
            "echo ZEOR_UNIX_OK",
            "linux",
            Duration::from_secs(10),
        )
        .unwrap();
    assert_eq!(code, 0);
    assert!(output.contains("ZEOR_UNIX_OK"), "output was: {output:?}");
}

#[test]
fn strips_windows_unc_prefix_from_terminal_cwd() {
    let cleaned = super::clean_windows_cwd(std::path::Path::new(r"\\?\C:\Users\lenovo\Documents\L1\1"));
    assert_eq!(cleaned.to_string_lossy(), r"C:\Users\lenovo\Documents\L1\1");
}

#[test]
fn harness_command_streams_chains_and_reports_nonzero_exit() {
    let mgr = TerminalManager::new();
    let streamed = Arc::new(Mutex::new(String::new()));
    let streamed_clone = Arc::clone(&streamed);
    mgr.set_harness_sink(move |chunk| {
        streamed_clone.lock().push_str(&chunk);
    });

    let dir = tempdir().unwrap();
    let (code, output) = mgr
        .run_harness_command(
            dir.path(),
            dir.path(),
            "echo ZEOR_CHAIN_1 && echo ZEOR_CHAIN_2",
            "powershell",
            Duration::from_secs(15),
        )
        .unwrap();
    assert_eq!(code, 0, "chained output was: {output:?}");
    assert!(output.contains("ZEOR_CHAIN_1") && output.contains("ZEOR_CHAIN_2"));

    let sink_text = streamed.lock().clone();
    assert!(sink_text.contains("[zeor-harness:"));
    assert!(sink_text.contains("ZEOR_CHAIN_1"));

    let (fail_code, _) = mgr
        .run_harness_command(
            dir.path(),
            dir.path(),
            "exit 7",
            "powershell",
            Duration::from_secs(15),
        )
        .unwrap();
    assert_ne!(fail_code, 0, "non-zero shell exit must propagate cleanly");
}
