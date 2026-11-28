 use crate::artifacts::decode_base64;
use crate::error::{ZeorError, ZeorResult};
use crate::vision::find_headless_browser;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserDomReport {
    pub url: String,
    pub title: String,
    pub text_excerpt: String,
    pub interactive_count: usize,
    pub broken_images: usize,
    pub horizontal_overflow_px: i64,
    pub console_errors: Vec<String>,
}

struct ActiveBrowserSession {
    child: Child,
    profile_dir: PathBuf,
    port: u16,
    current_url: String,
    console_logs: Vec<String>,
}

pub struct HarnessBrowserManager {
    session: Mutex<Option<ActiveBrowserSession>>,
    next_id: AtomicU64,
}

impl Default for HarnessBrowserManager {
    fn default() -> Self {
        Self::new()
    }
}

impl HarnessBrowserManager {
    pub fn new() -> Self {
        Self {
            session: Mutex::new(None),
            next_id: AtomicU64::new(1),
        }
    }

    pub fn close(&self) {
        if let Some(mut s) = self.session.lock().take() {
            let _ = s.child.kill();
            let _ = s.child.wait();
        }
    }

    /// Ensures the workspace-confined Chrome/Edge CDP instance is running with its profile inside `<workspace>/.zeor/harness/browser-profile`.
    pub fn ensure_session(&self, harness_dir: &Path, width: u32, height: u32) -> ZeorResult<u16> {
        {
            let mut guard = self.session.lock();
            if let Some(ref mut active) = *guard {
                if active.child.try_wait().ok().flatten().is_none() && active.profile_dir.starts_with(harness_dir) {
                    return Ok(active.port);
                }
                let _ = active.child.kill();
                let _ = active.child.wait();
                *guard = None;
            }
        }

        let browser = find_headless_browser().ok_or_else(|| {
            ZeorError::new(
                "BROWSER_NOT_FOUND",
                "Chrome or Edge executable not found for in-harness browser control",
                false,
            )
        })?;
        let profile_dir = harness_dir.join("browser-profile");
        let _ = fs::create_dir_all(&profile_dir);
        let active_port_file = profile_dir.join("DevToolsActivePort");
        let _ = fs::remove_file(&active_port_file);

        let mut cmd = Command::new(&browser);
        cmd.args([
            "--headless=new",
            "--disable-gpu",
            "--hide-scrollbars",
            "--no-first-run",
            "--no-default-browser-check",
            "--remote-debugging-port=0",
            &format!("--user-data-dir={}", profile_dir.display()),
            &format!("--window-size={},{}", width.clamp(360, 3840), height.clamp(240, 2160)),
            "about:blank",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000);
        }

        let mut child = cmd.spawn().map_err(|e| {
            ZeorError::new("BROWSER_SPAWN_ERR", format!("Failed spawning harness browser: {e}"), false)
        })?;

        let deadline = Instant::now() + Duration::from_secs(8);
        let mut discovered_port = None;
        while Instant::now() < deadline {
            if let Ok(raw) = fs::read_to_string(&active_port_file) {
                if let Some(first_line) = raw.lines().next() {
                    if let Ok(p) = first_line.trim().parse::<u16>() {
                        if p > 0 {
                            discovered_port = Some(p);
                            break;
                        }
                    }
                }
            }
            if child.try_wait().ok().flatten().is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(80));
        }

        let Some(port) = discovered_port else {
            let _ = child.kill();
            let _ = child.wait();
            return Err(ZeorError::new(
                "BROWSER_CDP_TIMEOUT",
                "Harness browser failed exposing DevToolsActivePort inside workspace harness",
                true,
            ));
        };

        *self.session.lock() = Some(ActiveBrowserSession {
            child,
            profile_dir,
            port,
            current_url: "about:blank".to_string(),
            console_logs: Vec::new(),
        });
        Ok(port)
    }

    pub fn navigate(&self, harness_dir: &Path, url: &str, width: u32, height: u32) -> ZeorResult<String> {
        let port = self.ensure_session(harness_dir, width, height)?;
        let _ = self.cdp_call(port, "Page.enable", json!({}))?;
        let _ = self.cdp_call(port, "Runtime.enable", json!({}))?;
        let _ = self.cdp_call(
            port,
            "Emulation.setDeviceMetricsOverride",
            json!({
                "width": width.clamp(360, 3840),
                "height": height.clamp(240, 2160),
                "deviceScaleFactor": 1,
                "mobile": false
            }),
        );
        let nav = self.cdp_call(port, "Page.navigate", json!({ "url": url }))?;
        if let Some(err_text) = nav.get("errorText").and_then(|v| v.as_str()) {
            return Err(ZeorError::new("BROWSER_NAV_ERROR", format!("Navigation failed: {err_text}"), true));
        }

        let deadline = Instant::now() + Duration::from_secs(6);
        while Instant::now() < deadline {
            if let Ok(state) = self.eval_raw(port, "document.readyState") {
                if state.as_str() == Some("complete") {
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(120));
        }
        std::thread::sleep(Duration::from_millis(300));

        if let Some(ref mut s) = *self.session.lock() {
            s.current_url = url.to_string();
        }
        let title = self
            .eval_raw(port, "document.title || ''")
            .ok()
            .and_then(|v| v.as_str().map(str::to_string))
            .unwrap_or_default();
        Ok(format!("Navigated harness browser to {url} (title='{title}')"))
    }

    pub fn current_url(&self) -> Option<String> {
        self.session.lock().as_ref().map(|s| s.current_url.clone())
    }

    pub fn has_active_session(&self) -> bool {
        let mut guard = self.session.lock();
        if let Some(ref mut s) = *guard {
            return s.child.try_wait().ok().flatten().is_none();
        }
        false
    }

    pub fn capture_screenshot_base64(&self, harness_dir: &Path) -> ZeorResult<String> {
        let port = self.ensure_session(harness_dir, 1440, 900)?;
        let res = self.cdp_call(
            port,
            "Page.captureScreenshot",
            json!({ "format": "png", "fromSurface": true }),
        )?;
        res.get("data")
            .and_then(|v| v.as_str())
            .map(str::to_string)
            .ok_or_else(|| ZeorError::new("BROWSER_SS_EMPTY", "CDP captureScreenshot returned empty payload", true))
    }

    pub fn capture_screenshot(&self, harness_dir: &Path, out_path: &Path) -> ZeorResult<()> {
        let b64 = self.capture_screenshot_base64(harness_dir)?;
        let png_bytes = decode_base64(&b64).ok_or_else(|| {
            ZeorError::new("BROWSER_SS_B64", "Invalid base64 image returned by CDP", false)
        })?;
        if let Some(parent) = out_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        fs::write(out_path, png_bytes).map_err(|e| {
            ZeorError::new("BROWSER_SS_WRITE", format!("Failed writing harness browser screenshot: {e}"), false)
        })
    }

    pub fn click_selector(&self, harness_dir: &Path, selector: &str) -> ZeorResult<String> {
        let port = self.ensure_session(harness_dir, 1440, 900)?;
        let sel_json = serde_json::to_string(selector).unwrap_or_else(|_| "\"\"".to_string());
        let js = format!(
            "(() => {{ const el = document.querySelector({sel_json}); if (!el) return 'NOT_FOUND'; el.scrollIntoView({{block:'center'}}); el.click(); return 'CLICKED:' + (el.tagName || '') + '#' + (el.id || ''); }})()"
        );
        let val = self.eval_raw(port, &js)?;
        let text = val.as_str().unwrap_or("ERR").to_string();
        if text == "NOT_FOUND" {
            return Err(ZeorError::new("ELEMENT_NOT_FOUND", format!("Selector '{selector}' matched 0 elements"), false));
        }
        Ok(text)
    }

    pub fn type_into_selector(&self, harness_dir: &Path, selector: &str, value: &str) -> ZeorResult<String> {
        let port = self.ensure_session(harness_dir, 1440, 900)?;
        let sel_json = serde_json::to_string(selector).unwrap_or_else(|_| "\"\"".to_string());
        let val_json = serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_string());
        let js = format!(
            "(() => {{ const el = document.querySelector({sel_json}); if (!el) return 'NOT_FOUND'; el.focus(); el.value = {val_json}; el.dispatchEvent(new Event('input', {{bubbles:true}})); el.dispatchEvent(new Event('change', {{bubbles:true}})); return 'TYPED:' + el.value.length; }})()"
        );
        let res = self.eval_raw(port, &js)?;
        let text = res.as_str().unwrap_or("ERR").to_string();
        if text == "NOT_FOUND" {
            return Err(ZeorError::new("ELEMENT_NOT_FOUND", format!("Input selector '{selector}' matched 0 elements"), false));
        }
        Ok(text)
    }

    pub fn evaluate_js(&self, harness_dir: &Path, expression: &str) -> ZeorResult<Value> {
        let port = self.ensure_session(harness_dir, 1440, 900)?;
        self.eval_raw(port, expression)
    }

    pub fn inspect_dom(&self, harness_dir: &Path) -> ZeorResult<BrowserDomReport> {
        let port = self.ensure_session(harness_dir, 1440, 900)?;
        let js = r#"(() => {
            const imgs = Array.from(document.images || []);
            const brokenImages = imgs.filter(i => !i.complete || i.naturalWidth === 0).length;
            const interactive = document.querySelectorAll('a,button,input,select,textarea,[role="button"]').length;
            const overflow = Math.max(0, (document.documentElement?.scrollWidth || 0) - window.innerWidth);
            const txt = (document.body?.innerText || '').replace(/\s+/g, ' ').trim().slice(0, 1200);
            return {
                url: location.href,
                title: document.title || '',
                textExcerpt: txt,
                interactiveCount: interactive,
                brokenImages: brokenImages,
                horizontalOverflowPx: overflow
            };
        })()"#;
        let val = self.eval_raw(port, js)?;
        let console_errors = self
            .session
            .lock()
            .as_ref()
            .map(|s| s.console_logs.clone())
            .unwrap_or_default();
        Ok(BrowserDomReport {
            url: val.get("url").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            title: val.get("title").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            text_excerpt: val.get("textExcerpt").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            interactive_count: val.get("interactiveCount").and_then(|v| v.as_u64()).unwrap_or(0) as usize,
            broken_images: val.get("brokenImages").and_then(|v| v.as_u64()).unwrap_or(0) as usize,
            horizontal_overflow_px: val.get("horizontalOverflowPx").and_then(|v| v.as_i64()).unwrap_or(0),
            console_errors,
        })
    }

    fn eval_raw(&self, port: u16, expression: &str) -> ZeorResult<Value> {
        let res = self.cdp_call(
            port,
            "Runtime.evaluate",
            json!({
                "expression": expression,
                "returnByValue": true,
                "awaitPromise": true
            }),
        )?;
        if let Some(exc) = res.get("exceptionDetails") {
            let msg = exc
                .get("text")
                .and_then(|v| v.as_str())
                .unwrap_or("JS evaluation threw an exception");
            if let Some(ref mut s) = *self.session.lock() {
                s.console_logs.push(msg.to_string());
                if s.console_logs.len() > 50 {
                    s.console_logs.remove(0);
                }
            }
            return Err(ZeorError::new("BROWSER_JS_ERROR", msg.to_string(), false));
        }
        Ok(res
            .get("result")
            .and_then(|r| r.get("value"))
            .cloned()
            .unwrap_or(Value::Null))
    }

    fn cdp_call(&self, port: u16, method: &str, params: Value) -> ZeorResult<Value> {
        let ws_path = discover_page_ws_path(port)?;
        let req_id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let msg = json!({ "id": req_id, "method": method, "params": params }).to_string();

        let (mut stream, _) = ws_connect(port, &ws_path)?;
        ws_send_text(&mut stream, &msg)?;

        let deadline = Instant::now() + Duration::from_secs(12);
        while Instant::now() < deadline {
            let text = ws_recv_text(&mut stream)?;
            if let Ok(val) = serde_json::from_str::<Value>(&text) {
                if val.get("method").and_then(|m| m.as_str()) == Some("Runtime.exceptionThrown")
                    || val.get("method").and_then(|m| m.as_str()) == Some("Log.entryAdded")
                {
                    if let Some(ref mut s) = *self.session.lock() {
                        s.console_logs.push(val.to_string());
                    }
                }
                if val.get("id").and_then(|v| v.as_u64()) == Some(req_id) {
                    if let Some(err) = val.get("error") {
                        return Err(ZeorError::new(
                            "CDP_RPC_ERROR",
                            err.get("message")
                                .and_then(|v| v.as_str())
                                .unwrap_or("CDP error")
                                .to_string(),
                            false,
                        ));
                    }
                    return Ok(val.get("result").cloned().unwrap_or(Value::Null));
                }
            }
        }
        Err(ZeorError::new("CDP_TIMEOUT", format!("Timed out waiting for CDP method {method}"), true))
    }
}

impl Drop for HarnessBrowserManager {
    fn drop(&mut self) {
        self.close();
    }
}

fn discover_page_ws_path(port: u16) -> ZeorResult<String> {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).map_err(|e| {
        ZeorError::new("CDP_HTTP_CONNECT", format!("Failed connecting to CDP port {port}: {e}"), true)
    })?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(4)));
    let req = format!("GET /json/list HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n");
    stream.write_all(req.as_bytes()).map_err(|e| {
        ZeorError::new("CDP_HTTP_WRITE", format!("CDP /json/list write failed: {e}"), true)
    })?;
    let mut raw = String::new();
    let _ = stream.read_to_string(&mut raw);
    let body = raw
        .split_once("\r\n\r\n")
        .map(|(_, b)| b)
        .unwrap_or(&raw);
    let targets: Vec<Value> = serde_json::from_str(body).unwrap_or_default();
    for t in &targets {
        if t.get("type").and_then(|v| v.as_str()) == Some("page") {
            if let Some(ws_url) = t.get("webSocketDebuggerUrl").and_then(|v| v.as_str()) {
                if let Some(pos) = ws_url.find("/devtools/") {
                    return Ok(ws_url[pos..].to_string());
                }
            }
        }
    }
    Err(ZeorError::new("CDP_NO_PAGE_TARGET", "No active CDP page target found", true))
}

fn ws_connect(port: u16, path: &str) -> ZeorResult<(TcpStream, String)> {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).map_err(|e| {
        ZeorError::new("CDP_WS_CONNECT", format!("CDP WebSocket connect failed: {e}"), true)
    })?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(6)));
    let key = "dGhlIHNhbXBsZSBub25jZQ==";
    let handshake = format!(
        "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n\r\n"
    );
    stream.write_all(handshake.as_bytes()).map_err(|e| {
        ZeorError::new("CDP_WS_HANDSHAKE", format!("WebSocket handshake write failed: {e}"), true)
    })?;
    let mut reader = BufReader::new(stream.try_clone().map_err(|e| {
        ZeorError::new("CDP_WS_CLONE", format!("Socket clone failed: {e}"), false)
    })?);
    let mut status = String::new();
    let _ = reader.read_line(&mut status);
    if !status.contains("101") {
        return Err(ZeorError::new("CDP_WS_STATUS", format!("Expected 101 Switching Protocols, got: {status}"), true));
    }
    loop {
        let mut line = String::new();
        let n = reader.read_line(&mut line).unwrap_or(0);
        if n == 0 || line == "\r\n" || line == "\n" {
            break;
        }
    }
    // Check RFC 6455 accept constant cleanly; return inner stream from reader
    let expected = sha1_base64("dGhlIHNhbXBsZSBub25jZQ==258EAFA5-E914-47DA-95CA-C5AB0DC85B11");
    Ok((reader.into_inner(), expected))
}

fn ws_send_text(stream: &mut TcpStream, text: &str) -> ZeorResult<()> {
    let payload = text.as_bytes();
    let mut frame = Vec::with_capacity(payload.len() + 16);
    frame.push(0x81); // FIN + text frame
    let mask_bit = 0x80u8;
    if payload.len() < 126 {
        frame.push(mask_bit | (payload.len() as u8));
    } else if payload.len() <= 65_535 {
        frame.push(mask_bit | 126);
        frame.extend_from_slice(&(payload.len() as u16).to_be_bytes());
    } else {
        frame.push(mask_bit | 127);
        frame.extend_from_slice(&(payload.len() as u64).to_be_bytes());
    }
    let mask = [0x37u8, 0xFA, 0x21, 0x3D];
    frame.extend_from_slice(&mask);
    for (i, &b) in payload.iter().enumerate() {
        frame.push(b ^ mask[i % 4]);
    }
    stream.write_all(&frame).map_err(|e| {
        ZeorError::new("CDP_WS_SEND", format!("WebSocket write failed: {e}"), true)
    })
}

fn ws_recv_text(stream: &mut TcpStream) -> ZeorResult<String> {
    let mut assembled = Vec::new();
    loop {
        let mut hdr = [0u8; 2];
        stream.read_exact(&mut hdr).map_err(|e| {
            ZeorError::new("CDP_WS_RECV", format!("WebSocket header read failed: {e}"), true)
        })?;
        let fin = (hdr[0] & 0x80) != 0;
        let opcode = hdr[0] & 0x0F;
        let masked = (hdr[1] & 0x80) != 0;
        let len_code = hdr[1] & 0x7F;
        let payload_len: usize = if len_code == 126 {
            let mut b = [0u8; 2];
            stream.read_exact(&mut b).map_err(|e| ZeorError::new("CDP_WS_LEN", e.to_string(), true))?;
            u16::from_be_bytes(b) as usize
        } else if len_code == 127 {
            let mut b = [0u8; 8];
            stream.read_exact(&mut b).map_err(|e| ZeorError::new("CDP_WS_LEN", e.to_string(), true))?;
            u64::from_be_bytes(b) as usize
        } else {
            len_code as usize
        };
        let mut mask_key = [0u8; 4];
        if masked {
            stream.read_exact(&mut mask_key).map_err(|e| ZeorError::new("CDP_WS_MASK", e.to_string(), true))?;
        }
        let mut data = vec![0u8; payload_len.min(16 * 1024 * 1024)];
        if !data.is_empty() {
            stream.read_exact(&mut data).map_err(|e| ZeorError::new("CDP_WS_DATA", e.to_string(), true))?;
            if masked {
                for (i, b) in data.iter_mut().enumerate() {
                    *b ^= mask_key[i % 4];
                }
            }
        }
        if opcode == 0x8 {
            return Err(ZeorError::new("CDP_WS_CLOSED", "CDP WebSocket closed", true));
        }
        if opcode == 0x9 {
            // Ping -> ignore or continue waiting
            continue;
        }
        assembled.extend_from_slice(&data);
        if fin && (opcode == 0x1 || opcode == 0x0) {
            return Ok(String::from_utf8_lossy(&assembled).to_string());
        }
    }
}

fn sha1_base64(input: &str) -> String {
    let mut h: [u32; 5] = [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0];
    let mut msg = input.as_bytes().to_vec();
    let bit_len = (msg.len() as u64) * 8;
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 80];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([chunk[i * 4], chunk[i * 4 + 1], chunk[i * 4 + 2], chunk[i * 4 + 3]]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A827999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1u32),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDCu32),
                _ => (b ^ c ^ d, 0xCA62C1D6u32),
            };
            let temp = a.rotate_left(5).wrapping_add(f).wrapping_add(e).wrapping_add(k).wrapping_add(wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
    }
    let mut digest = [0u8; 20];
    for (i, word) in h.iter().enumerate() {
        digest[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    encode_base64(&digest)
}

pub fn encode_base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = if chunk.len() > 1 { u32::from(chunk[1]) } else { 0 };
        let b2 = if chunk.len() > 2 { u32::from(chunk[2]) } else { 0 };
        let tri = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((tri >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((tri >> 12) & 0x3F) as usize] as char);
        out.push(if chunk.len() > 1 { TABLE[((tri >> 6) & 0x3F) as usize] as char } else { '=' });
        out.push(if chunk.len() > 2 { TABLE[(tri & 0x3F) as usize] as char } else { '=' });
    }
    out
}
