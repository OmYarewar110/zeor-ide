pub mod profiles;
#[cfg(test)]
mod tests;

use crate::error::{ZeorError, ZeorResult};
use crate::terminal_pty::profiles::{detect_shell_profiles, find_profile, ShellProfile};
use parking_lot::Mutex;
use portable_pty::{native_pty_system, Child, CommandBuilder, MasterPty, PtySize};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;

struct PtySession {
    master: Box<dyn MasterPty + Send>,
    writer: Arc<Mutex<Box<dyn Write + Send>>>,
    child: Box<dyn Child + Send + Sync>,
}

pub type HarnessOutputSink = Arc<dyn Fn(String) + Send + Sync>;

pub struct TerminalManager {
    sessions: Arc<Mutex<HashMap<String, PtySession>>>,
    harness_sink: Arc<Mutex<Option<HarnessOutputSink>>>,
}

impl Default for TerminalManager {
    fn default() -> Self {
        Self::new()
    }
}

impl TerminalManager {
    pub fn new() -> Self {
        Self {
            sessions: Arc::new(Mutex::new(HashMap::new())),
            harness_sink: Arc::new(Mutex::new(None)),
        }
    }

    /// Registers a live UI sink (such as Tauri's `terminal:output` for `"zeor-harness"`) so every agent command renders in Zeor IDE's bottom terminal.
    pub fn set_harness_sink<F>(&self, sink: F)
    where
        F: Fn(String) + Send + Sync + 'static,
    {
        *self.harness_sink.lock() = Some(Arc::new(sink));
    }

    pub fn list_profiles(&self) -> Vec<ShellProfile> {
        detect_shell_profiles()
    }

    pub fn spawn_session<FData, FExit>(
        &self,
        profile_id: &str,
        cwd: &Path,
        cols: u16,
        rows: u16,
        on_data: FData,
        on_exit: FExit,
    ) -> ZeorResult<String>
    where
        FData: Fn(String, String) + Send + Sync + 'static,
        FExit: Fn(String) + Send + Sync + 'static,
    {
        let profile = find_profile(profile_id)
            .or_else(|| detect_shell_profiles().into_iter().next())
            .ok_or_else(|| ZeorError::new("NO_SHELL", "No shell profile available on system", false))?;

        let pty_system = native_pty_system();
        let pair = pty_system
            .openpty(PtySize {
                rows: rows.max(4),
                cols: cols.max(20),
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|e| ZeorError::new("PTY_ERROR", format!("Failed opening PTY: {e}"), false))?;

        let mut cmd = CommandBuilder::new(&profile.program);
        for arg in &profile.args {
            cmd.arg(arg);
        }
        let launch_cwd = clean_windows_cwd(cwd);
        cmd.cwd(&launch_cwd);
        cmd.env("TERM", "xterm-256color");
        cmd.env("COLORTERM", "truecolor");

        let child = pair.slave.spawn_command(cmd).map_err(|e| {
            ZeorError::new(
                "PTY_SPAWN_ERROR",
                format!("Failed spawning {}: {e}", profile.label),
                false,
            )
        })?;
        drop(pair.slave);

        let mut reader = pair.master.try_clone_reader().map_err(|e| {
            ZeorError::new("PTY_READER_ERROR", format!("Failed cloning PTY reader: {e}"), false)
        })?;
        let writer = Arc::new(Mutex::new(pair.master.take_writer().map_err(|e| {
            ZeorError::new("PTY_WRITER_ERROR", format!("Failed taking PTY writer: {e}"), false)
        })?));

        let session_id = uuid::Uuid::new_v4().to_string();
        self.sessions.lock().insert(
            session_id.clone(),
            PtySession {
                master: pair.master,
                writer,
                child,
            },
        );

        let sid_reader = session_id.clone();
        let sessions_ref = Arc::clone(&self.sessions);
        thread::spawn(move || {
            let mut buf = [0u8; 4096];
            let mut pending: Vec<u8> = Vec::new();
            loop {
                match reader.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        pending.extend_from_slice(&buf[..n]);
                        let valid_up_to = match std::str::from_utf8(&pending) {
                            Ok(valid) => {
                                if !valid.is_empty() {
                                    on_data(sid_reader.clone(), valid.to_string());
                                }
                                pending.len()
                            }
                            Err(err) => {
                                let valid_end = err.valid_up_to();
                                if valid_end > 0 {
                                    let valid = String::from_utf8_lossy(&pending[..valid_end]).to_string();
                                    on_data(sid_reader.clone(), valid);
                                }
                                if err.error_len().is_some() {
                                    // Replace single invalid byte and advance
                                    on_data(sid_reader.clone(), "\u{FFFD}".to_string());
                                    valid_end + 1
                                } else {
                                    // Incomplete trailing UTF-8 sequence — wait for next packet
                                    valid_end
                                }
                            }
                        };
                        if valid_up_to > 0 {
                            pending.drain(..valid_up_to);
                        }
                    }
                }
            }
            if !pending.is_empty() {
                on_data(sid_reader.clone(), String::from_utf8_lossy(&pending).to_string());
            }
            sessions_ref.lock().remove(&sid_reader);
            on_exit(sid_reader);
        });

        Ok(session_id)
    }

    pub fn write(&self, session_id: &str, data: &str) -> ZeorResult<()> {
        let writer = {
            let guard = self.sessions.lock();
            let session = guard.get(session_id).ok_or_else(|| {
                ZeorError::new("TERMINAL_NOT_FOUND", format!("Terminal '{session_id}' not found"), false)
            })?;
            Arc::clone(&session.writer)
        };
        let mut w = writer.lock();
        w.write_all(data.as_bytes()).map_err(|e| {
            ZeorError::new("PTY_WRITE_ERROR", format!("Failed writing to terminal: {e}"), false)
        })?;
        let _ = w.flush();
        Ok(())
    }

    pub fn resize(&self, session_id: &str, cols: u16, rows: u16) -> ZeorResult<()> {
        let guard = self.sessions.lock();
        let session = guard.get(session_id).ok_or_else(|| {
            ZeorError::new("TERMINAL_NOT_FOUND", format!("Terminal '{session_id}' not found"), false)
        })?;
        session
            .master
            .resize(PtySize {
                rows: rows.max(4),
                cols: cols.max(20),
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|e| ZeorError::new("PTY_RESIZE_ERROR", format!("Resize failed: {e}"), false))?;
        Ok(())
    }

    pub fn close(&self, session_id: &str) -> ZeorResult<()> {
        if let Some(mut session) = self.sessions.lock().remove(session_id) {
            let _ = session.child.kill();
        }
        Ok(())
    }

    pub fn close_all(&self) {
        let drained: Vec<PtySession> = self.sessions.lock().drain().map(|(_, s)| s).collect();
        for mut s in drained {
            let _ = s.child.kill();
        }
    }

    /// Executes a workspace-confined command in Zeor IDE's headless pipe harness and streams output live to `harness_sink` (`zeor-harness` tab).
    pub fn run_harness_command(
        &self,
        workspace_root: &Path,
        cwd: &Path,
        command: &str,
        shell: &str,
        timeout: std::time::Duration,
    ) -> ZeorResult<(i32, String)> {
        use std::io::Read;
        use std::process::{Command, Stdio};

        let sink = self.harness_sink.lock().clone();
        let emit_sink = |chunk: &str| {
            if let Some(ref cb) = sink {
                cb(chunk.to_string());
            }
        };

        let launch_cwd = clean_windows_cwd(cwd);
        let root_clean = clean_windows_cwd(workspace_root);

        let mut cmd: Command = build_harness_process_command(command, shell);
        cmd.current_dir(&launch_cwd)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .env("TERM", "dumb")
            .env("CI", "1")
            .env("NO_COLOR", "1")
            .env("FORCE_COLOR", "0")
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("PYTHONUNBUFFERED", "1")
            .env("PIP_NO_INPUT", "1")
            .env("NPM_CONFIG_YES", "true")
            .env("ZEOR_HARNESS_PTY", "1")
            .env("ZEOR_WORKSPACE_ROOT", root_clean.to_string_lossy().as_ref());

        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }

        emit_sink(&format!(
            "\r\n\x1b[36m[zeor-harness:{}]\x1b[0m $ {}\r\n",
            launch_cwd.display(),
            command
        ));

        let mut child = cmd.spawn().map_err(|e| {
            ZeorError::new(
                "CMD_SPAWN_ERROR",
                format!("Failed spawning harness command: {e}"),
                false,
            )
        })?;

        let (tx, rx) = std::sync::mpsc::channel::<(bool, String)>();

        let out_handle = child.stdout.take().map(|mut stdout| {
            let tx_out = tx.clone();
            thread::spawn(move || {
                let mut buf = [0u8; 4096];
                while let Ok(n) = stdout.read(&mut buf) {
                    if n == 0 {
                        break;
                    }
                    let text = String::from_utf8_lossy(&buf[..n]).to_string();
                    if tx_out.send((false, text)).is_err() {
                        break;
                    }
                }
            })
        });

        let err_handle = child.stderr.take().map(|mut stderr| {
            let tx_err = tx.clone();
            thread::spawn(move || {
                let mut buf = [0u8; 4096];
                while let Ok(n) = stderr.read(&mut buf) {
                    if n == 0 {
                        break;
                    }
                    let text = String::from_utf8_lossy(&buf[..n]).to_string();
                    if tx_err.send((true, text)).is_err() {
                        break;
                    }
                }
            })
        });
        drop(tx);

        let started = std::time::Instant::now();
        let mut raw_output = String::new();
        let exit_code: i32;

        loop {
            while let Ok((is_err, chunk)) = rx.try_recv() {
                let term_chunk = chunk.replace("\r\n", "\n").replace('\n', "\r\n");
                if is_err {
                    emit_sink(&format!("\x1b[33m{term_chunk}\x1b[0m"));
                } else {
                    emit_sink(&term_chunk);
                }
                if raw_output.len() < 48_000 {
                    raw_output.push_str(&chunk);
                }
            }
            if let Ok(Some(status)) = child.try_wait() {
                exit_code = status.code().unwrap_or(-1);
                break;
            }
            if started.elapsed() >= timeout {
                let _ = child.kill();
                let _ = child.wait();
                emit_sink(&format!(
                    "\r\n\x1b[31m[zeor-harness] timed out after {}s\x1b[0m\r\n",
                    timeout.as_secs()
                ));
                return Err(ZeorError::new(
                    "CMD_TIMEOUT",
                    format!(
                        "Command timed out after {} seconds in Zeor harness terminal",
                        timeout.as_secs()
                    ),
                    true,
                ));
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }

        // Drain residual buffered output briefly without hanging if a grandchild inherited stdio.
        let drain_deadline = std::time::Instant::now() + std::time::Duration::from_millis(300);
        while std::time::Instant::now() < drain_deadline {
            let mut got_any = false;
            while let Ok((is_err, chunk)) = rx.try_recv() {
                got_any = true;
                let term_chunk = chunk.replace("\r\n", "\n").replace('\n', "\r\n");
                if is_err {
                    emit_sink(&format!("\x1b[33m{term_chunk}\x1b[0m"));
                } else {
                    emit_sink(&term_chunk);
                }
                if raw_output.len() < 48_000 {
                    raw_output.push_str(&chunk);
                }
            }
            let out_done = out_handle.as_ref().map(|h| h.is_finished()).unwrap_or(true);
            let err_done = err_handle.as_ref().map(|h| h.is_finished()).unwrap_or(true);
            if out_done && err_done && !got_any {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
        if out_handle.as_ref().map(|h| h.is_finished()).unwrap_or(true) {
            if let Some(h) = out_handle {
                let _ = h.join();
            }
        }
        if err_handle.as_ref().map(|h| h.is_finished()).unwrap_or(true) {
            if let Some(h) = err_handle {
                let _ = h.join();
            }
        }

        let clean = strip_ansi_sequences(&raw_output);
        emit_sink(&format!("\r\n\x1b[90m[exit {exit_code}]\x1b[0m\r\n"));
        Ok((exit_code, clean))
    }
}

fn build_harness_process_command(command: &str, shell: &str) -> std::process::Command {
    #[cfg(target_os = "windows")]
    {
        if shell.eq_ignore_ascii_case("linux") {
            let mut c = std::process::Command::new("wsl.exe");
            c.args(["bash", "-lc", command]);
            return c;
        }
        if shell.eq_ignore_ascii_case("cmd") {
            let mut c = std::process::Command::new("cmd.exe");
            c.args(["/D", "/C", command]);
            return c;
        }

        let uses_cmd_chain = (command.contains(" && ") || command.contains(" || "))
            && !looks_like_powershell_script(command);
        let has_pwsh = crate::terminal_pty::profiles::find_profile("pwsh").is_some();

        if has_pwsh {
            let mut c = std::process::Command::new("pwsh.exe");
            let wrapped = wrap_powershell_exit_status(command);
            c.args(["-NoProfile", "-NonInteractive", "-Command", &wrapped]);
            return c;
        }
        if uses_cmd_chain {
            let mut c = std::process::Command::new("cmd.exe");
            c.args(["/D", "/C", command]);
            return c;
        }
        let mut c = std::process::Command::new("powershell.exe");
        let wrapped = wrap_powershell_exit_status(command);
        c.args(["-NoProfile", "-NonInteractive", "-Command", &wrapped]);
        c
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = shell;
        let mut c = std::process::Command::new("sh");
        c.args(["-lc", command]);
        c
    }
}

#[cfg(target_os = "windows")]
fn looks_like_powershell_script(cmd: &str) -> bool {
    let lower = cmd.to_ascii_lowercase();
    [
        "$env:",
        "$psversiontable",
        "get-",
        "set-",
        "new-",
        "remove-",
        "write-",
        "select-",
        "invoke-",
        "test-path",
        "foreach-object",
        "where-object",
    ]
    .iter()
    .any(|tok| lower.contains(tok))
}

#[cfg(target_os = "windows")]
fn wrap_powershell_exit_status(command: &str) -> String {
    format!(
        "$ErrorActionPreference = 'Continue'; $global:LASTEXITCODE = 0; {command}; $ok = $?; $code = if ($LASTEXITCODE -is [int]) {{ $LASTEXITCODE }} else {{ 0 }}; if (-not $ok -and $code -eq 0) {{ $code = 1 }}; exit $code"
    )
}

fn strip_ansi_sequences(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\x1b' {
            if chars.peek() == Some(&'[') {
                chars.next();
                for c in chars.by_ref() {
                    if ('@'..='~').contains(&c) {
                        break;
                    }
                }
            } else if chars.peek() == Some(&']') {
                chars.next();
                while let Some(c) = chars.next() {
                    if c == '\x07' {
                        break;
                    }
                    if c == '\x1b' && chars.peek() == Some(&'\\') {
                        chars.next();
                        break;
                    }
                }
            }
            continue;
        }
        if ch != '\r' {
            out.push(ch);
        }
    }
    out.trim().to_string()
}

/// Strip Windows verbatim `\\?\` UNC prefix from canonicalized paths so PowerShell's
/// prompt displays `PS C:\path>` instead of `PS Microsoft.PowerShell.Core\FileSystem::\\?\C:\path>`.
pub fn clean_windows_cwd(cwd: &Path) -> PathBuf {
    let raw = cwd.to_string_lossy();
    if let Some(stripped) = raw.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{stripped}"))
    } else if let Some(stripped) = raw.strip_prefix(r"\\?\") {
        PathBuf::from(stripped)
    } else {
        cwd.to_path_buf()
    }
}
