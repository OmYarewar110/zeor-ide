pub mod browser;

use crate::error::{ZeorError, ZeorResult};
use crate::vision::browser::{BrowserDomReport, HarnessBrowserManager};
use chrono::Utc;
use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;
use flate2::Compression;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

const EMBED_DIM: usize = 256;
pub const DEFAULT_VISION_MODEL: &str = "xiaomi-research/Xiaomi-OCR-0";
pub const CLEAN_VISION_ENGINE_NAME: &str = "zeor-local-vision-0.8b";

static VISION_ID_SEQ: AtomicU64 = AtomicU64::new(1);

fn unique_vision_stamp() -> String {
    let seq = VISION_ID_SEQ.fetch_add(1, Ordering::Relaxed);
    format!("{}_{}", Utc::now().format("%Y%m%d_%H%M%S_%3f"), seq)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VisionHardwareProfile {
    pub os: String,
    pub cpu_cores: usize,
    pub total_ram_mb: u64,
    pub available_ram_mb: u64,
    pub has_cuda: bool,
    pub gpu_name: String,
    pub gpu_vram_mb: u64,
    pub python_path: Option<String>,
    pub torch_installed: bool,
    pub transformers_installed: bool,
    pub model_cached: bool,
    pub recommended_tier: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VisionConfig {
    pub model_id: String,
    pub auto_tune: bool,
    pub device: String,
    pub dtype: String,
    pub cpu_threads: usize,
    pub max_image_dim: u32,
    pub min_pixels: u64,
    pub max_pixels: u64,
    pub max_new_tokens: u32,
    pub temperature: f32,
    pub do_sample: bool,
    pub repetition_penalty: f32,
    pub low_cpu_mem_usage: bool,
    pub auto_download: bool,
    pub python_override: Option<String>,
}

impl Default for VisionConfig {
    fn default() -> Self {
        Self {
            model_id: DEFAULT_VISION_MODEL.to_string(),
            auto_tune: true,
            device: "auto".to_string(),
            dtype: "auto".to_string(),
            cpu_threads: 4,
            max_image_dim: 1024,
            min_pixels: 100_352,
            max_pixels: 642_252,
            max_new_tokens: 768,
            temperature: 0.0,
            do_sample: false,
            repetition_penalty: 1.05,
            low_cpu_mem_usage: true,
            auto_download: true,
            python_override: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VisionEffectiveParams {
    pub model_id: String,
    pub device: String,
    pub dtype: String,
    pub device_map: String,
    pub cpu_threads: usize,
    pub max_image_dim: u32,
    pub min_pixels: u64,
    pub max_pixels: u64,
    pub max_new_tokens: u32,
    pub temperature: f32,
    pub do_sample: bool,
    pub repetition_penalty: f32,
    pub low_cpu_mem_usage: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScreenshotRagEntry {
    pub id: String,
    /// Separated lifecycle role: "old" | "new" | "combined" | "user_ss"
    pub timeline_role: String,
    /// Origin capture mode: "screen" | "window" | "region" | "website" | "user_upload"
    pub capture_kind: String,
    pub target_label: String,
    pub session_group: String,
    pub image_path: String,
    pub width: u32,
    pub height: u32,
    pub dhash_hex: String,
    #[serde(default)]
    pub paired_with_id: Option<String>,
    #[serde(default)]
    pub diff_percent: Option<f32>,
    #[serde(default)]
    pub dhash_distance: Option<u32>,
    #[serde(default)]
    pub ocr_text: String,
    #[serde(default)]
    pub structured_markdown: String,
    #[serde(default)]
    pub detected_errors: Vec<String>,
    #[serde(default)]
    pub user_note: String,
    #[serde(default)]
    pub ai_summary: String,
    #[serde(default)]
    pub backend_used: String,
    #[serde(default)]
    pub embedding: Vec<f32>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct ScreenshotRagStore {
    entries: Vec<ScreenshotRagEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VisionSnapshot {
    pub vision_dir: String,
    pub rag_store_path: String,
    pub worker_script_path: String,
    pub hardware: VisionHardwareProfile,
    pub config: VisionConfig,
    pub effective_params: VisionEffectiveParams,
    pub entries: Vec<ScreenshotRagEntry>,
    pub counts: VisionRoleCounts,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct VisionRoleCounts {
    pub total: usize,
    pub new_count: usize,
    pub old_count: usize,
    pub combined_count: usize,
    pub user_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VisionAnalyzeOutput {
    pub ok: bool,
    pub backend: String,
    pub model_id: String,
    pub device: String,
    pub dtype: String,
    pub markdown: String,
    pub ocr_text: String,
    pub detected_errors: Vec<String>,
    pub latency_ms: u64,
    pub needs_model_download: bool,
    pub diagnostic: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScreenComparisonResult {
    pub old_id: String,
    pub new_id: String,
    pub combined_entry: ScreenshotRagEntry,
    pub pixel_diff_percent: f32,
    pub dhash_distance: u32,
    pub text_added_lines: Vec<String>,
    pub text_removed_lines: Vec<String>,
    pub summary: String,
}

pub struct VisionManager {
    vision_dir: PathBuf,
    captures_dir: PathBuf,
    config_path: PathBuf,
    rag_path: PathBuf,
    worker_path: PathBuf,
    active_workspace: Mutex<Option<PathBuf>>,
    browser: HarnessBrowserManager,
    config: Mutex<VisionConfig>,
    rag: Mutex<ScreenshotRagStore>,
    cached_hw: Mutex<Option<VisionHardwareProfile>>,
}

impl VisionManager {
    /// Initializes native Vision capture, workspace-confined browser harness, local vision worker, and separated Screenshot RAG.
    pub fn new(config_dir: &Path) -> Self {
        let vision_dir = config_dir.join("vision");
        let captures_dir = vision_dir.join("captures");
        let _ = fs::create_dir_all(&captures_dir);

        let config_path = vision_dir.join("vision_config.json");
        let rag_path = vision_dir.join("screenshots_vector.json");
        let worker_path = vision_dir.join("vision_worker.py");
        let _ = fs::write(&worker_path, XIAOMI_OCR_WORKER_PY);

        let config: VisionConfig = load_json(&config_path);
        let mut rag: ScreenshotRagStore = load_json(&rag_path);
        for entry in &mut rag.entries {
            if entry.embedding.len() != EMBED_DIM {
                entry.embedding = embed_text(&entry_searchable_text(entry));
            }
        }

        Self {
            vision_dir,
            captures_dir,
            config_path,
            rag_path,
            worker_path,
            active_workspace: Mutex::new(None),
            browser: HarnessBrowserManager::new(),
            config: Mutex::new(config),
            rag: Mutex::new(rag),
            cached_hw: Mutex::new(None),
        }
    }

    /// Binds screenshot captures & headless browser profiles strictly inside `<workspace>/.zeor/harness`.
    pub fn bind_workspace(&self, root: &Path) {
        let clean = crate::workspace_fs::projects::strip_windows_verbatim_path(root.to_path_buf());
        let harness = clean.join(".zeor").join("harness");
        let _ = fs::create_dir_all(harness.join("screenshots"));
        let _ = fs::create_dir_all(harness.join("browser-profile"));
        *self.active_workspace.lock() = Some(clean);
    }

    pub fn close_browser(&self) {
        self.browser.close();
    }

    /// Clears the Screenshot RAG index and optionally purges captured files & browser profile cache.
    pub fn reset_screenshot_rag(
        &self,
        workspace_root: Option<&Path>,
        clear_files: bool,
    ) -> ZeorResult<VisionSnapshot> {
        self.browser.close();
        {
            let mut store = self.rag.lock();
            store.entries.clear();
            save_json(&self.rag_path, &*store)?;
        }
        if clear_files {
            let harness = self.effective_harness_dir(workspace_root);
            for sub in [
                harness.join("screenshots"),
                harness.join("browser-profile"),
                harness.join("tmp"),
                self.captures_dir.clone(),
            ] {
                if sub.is_dir() {
                    let _ = fs::remove_dir_all(&sub);
                }
            }
            let _ = fs::create_dir_all(&self.captures_dir);
        }
        Ok(self.snapshot())
    }

    fn effective_harness_dir(&self, workspace_root: Option<&Path>) -> PathBuf {
        if let Some(root) = workspace_root {
            let clean = crate::workspace_fs::projects::strip_windows_verbatim_path(root.to_path_buf());
            let dir = clean.join(".zeor").join("harness");
            let _ = fs::create_dir_all(dir.join("screenshots"));
            return dir;
        }
        if let Some(ref bound) = *self.active_workspace.lock() {
            let dir = bound.join(".zeor").join("harness");
            let _ = fs::create_dir_all(dir.join("screenshots"));
            return dir;
        }
        let _ = fs::create_dir_all(&self.captures_dir);
        self.vision_dir.clone()
    }

    fn effective_screenshots_dir(&self, workspace_root: Option<&Path>) -> PathBuf {
        let harness = self.effective_harness_dir(workspace_root);
        let dir = if harness == self.vision_dir {
            self.captures_dir.clone()
        } else {
            harness.join("screenshots")
        };
        let _ = fs::create_dir_all(&dir);
        dir
    }

    pub fn captures_dir(&self) -> &Path {
        &self.captures_dir
    }

    pub fn worker_path(&self) -> &Path {
        &self.worker_path
    }

    pub fn hardware_profile(&self) -> VisionHardwareProfile {
        if let Some(cached) = self.cached_hw.lock().clone() {
            return cached;
        }
        self.refresh_hardware_profile()
    }

    pub fn refresh_hardware_profile(&self) -> VisionHardwareProfile {
        let override_py = self.config.lock().python_override.clone();
        let model_id = self.config.lock().model_id.clone();
        let hw = detect_hardware_profile(override_py.as_deref(), &model_id);
        *self.cached_hw.lock() = Some(hw.clone());
        hw
    }

    pub fn effective_params(&self, hw: &VisionHardwareProfile) -> VisionEffectiveParams {
        let cfg = self.config.lock().clone();
        resolve_effective_params(&cfg, hw)
    }

    pub fn update_config(&self, next: VisionConfig) -> ZeorResult<VisionSnapshot> {
        save_json(&self.config_path, &next)?;
        *self.config.lock() = next;
        Ok(self.snapshot())
    }

    pub fn snapshot(&self) -> VisionSnapshot {
        let hw = self.hardware_profile();
        let cfg = self.config.lock().clone();
        let eff = resolve_effective_params(&cfg, &hw);
        let mut entries = self.rag.lock().entries.clone();
        entries.sort_by(|a, b| b.updated_at.cmp(&a.updated_at).then(b.created_at.cmp(&a.created_at)));

        let mut counts = VisionRoleCounts {
            total: entries.len(),
            ..Default::default()
        };
        for e in &entries {
            match e.timeline_role.as_str() {
                "new" => counts.new_count += 1,
                "old" => counts.old_count += 1,
                "combined" => counts.combined_count += 1,
                "user_ss" => counts.user_count += 1,
                _ => {}
            }
        }

        VisionSnapshot {
            vision_dir: to_slash(&self.vision_dir),
            rag_store_path: to_slash(&self.rag_path),
            worker_script_path: to_slash(&self.worker_path),
            hardware: hw,
            config: cfg,
            effective_params: eff,
            counts,
            entries,
        }
    }

    /// Captures a screen/window/browser screenshot confined inside `<workspace>/.zeor/harness/screenshots`, rotates previous matching `"new"` -> `"old"`, and indexes it in the SS RAG.
    pub fn take_screen_capture(
        &self,
        target: &str,
        window_title: Option<&str>,
        region: Option<(i32, i32, u32, u32)>,
        role: Option<&str>,
        note: &str,
    ) -> ZeorResult<ScreenshotRagEntry> {
        let harness_dir = self.effective_harness_dir(None);
        let ss_dir = self.effective_screenshots_dir(None);
        let stamp = unique_vision_stamp();
        let lower_target = target.trim().to_ascii_lowercase();
        let norm_target = match lower_target.as_str() {
            "" | "harness_window" | "harness" => "active_window",
            other => other,
        };
        let slug = slugify(norm_target);
        let out_path = ss_dir.join(format!("ss_{slug}_{stamp}.png"));

        if norm_target == "harness_browser" {
            self.browser.capture_screenshot(&harness_dir, &out_path)?;
            let (w, h, dhash) = inspect_png_file(&out_path).unwrap_or((1440, 900, "0000000000000000".to_string()));
            return self.register_captured_image(
                "website",
                "harness:browser",
                role.unwrap_or("new"),
                &out_path,
                w,
                h,
                &dhash,
                note,
            );
        }

        let (w, h, rgba) = capture_screen_to_png_in_dir(norm_target, window_title, region, &out_path, &harness_dir)?;
        let dhash = compute_dhash(&rgba, w, h);

        let target_label = match (norm_target, window_title) {
            ("window", Some(title)) => format!("window:{title}"),
            _ => format!("harness:{norm_target}"),
        };
        self.register_captured_image(
            "screen",
            &target_label,
            role.unwrap_or("new"),
            &out_path,
            w,
            h,
            &dhash,
            note,
        )
    }

    /// Navigates and captures a live rendered webpage inside the workspace-confined CDP browser harness and stores it in the SS RAG.
    pub fn capture_website(
        &self,
        url: &str,
        width: u32,
        height: u32,
        wait_ms: u32,
        role: Option<&str>,
        note: &str,
    ) -> ZeorResult<ScreenshotRagEntry> {
        let clean_url = url.trim();
        if clean_url.is_empty() {
            return Err(ZeorError::new("INVALID_URL", "URL cannot be empty for website screenshot", false));
        }
        let harness_dir = self.effective_harness_dir(None);
        let ss_dir = self.effective_screenshots_dir(None);
        let stamp = unique_vision_stamp();
        let out_path = ss_dir.join(format!("web_{stamp}.png"));
        let _ = wait_ms;

        // Prefer persistent in-harness CDP browser; fallback to isolated workspace-local browser screenshot
        if self.browser.navigate(&harness_dir, clean_url, width, height).is_err()
            || self.browser.capture_screenshot(&harness_dir, &out_path).is_err()
        {
            capture_browser_screenshot_in_dir(clean_url, &out_path, width, height, wait_ms, &harness_dir)?;
        }

        let (w, h, dhash) = inspect_png_file(&out_path).unwrap_or((width, height, "0000000000000000".to_string()));
        self.register_captured_image(
            "website",
            clean_url,
            role.unwrap_or("new"),
            &out_path,
            w,
            h,
            &dhash,
            note,
        )
    }

    /// Executes a browser control action inside the workspace-confined native CDP browser harness.
    pub fn browser_control(
        &self,
        workspace_root: Option<&Path>,
        action: &str,
        url: Option<&str>,
        selector: Option<&str>,
        text: Option<&str>,
        expression: Option<&str>,
        width: u32,
        height: u32,
    ) -> ZeorResult<Value> {
        let harness_dir = self.effective_harness_dir(workspace_root);
        match action.trim().to_ascii_lowercase().as_str() {
            "open" | "navigate" => {
                let target_url = url.ok_or_else(|| {
                    ZeorError::new("INVALID_URL", "url is required for navigate", false)
                })?;
                let msg = self.browser.navigate(&harness_dir, target_url, width, height)?;
                let dom = self.browser.inspect_dom(&harness_dir).ok();
                Ok(json!({ "status": msg, "dom": dom }))
            }
            "click" => {
                let sel = selector.ok_or_else(|| {
                    ZeorError::new("INVALID_SELECTOR", "selector is required for click", false)
                })?;
                let out = self.browser.click_selector(&harness_dir, sel)?;
                Ok(json!({ "clicked": out }))
            }
            "type" | "fill" => {
                let sel = selector.ok_or_else(|| {
                    ZeorError::new("INVALID_SELECTOR", "selector is required for type", false)
                })?;
                let val = text.unwrap_or("");
                let out = self.browser.type_into_selector(&harness_dir, sel, val)?;
                Ok(json!({ "typed": out }))
            }
            "eval" | "evaluate_js" => {
                let expr = expression.ok_or_else(|| {
                    ZeorError::new("INVALID_EXPRESSION", "expression is required for eval", false)
                })?;
                let val = self.browser.evaluate_js(&harness_dir, expr)?;
                Ok(json!({ "value": val }))
            }
            "dom" | "inspect" | "console" => {
                let report: BrowserDomReport = self.browser.inspect_dom(&harness_dir)?;
                Ok(serde_json::to_value(report).unwrap_or(Value::Null))
            }
            "screenshot" => {
                let ss_dir = self.effective_screenshots_dir(workspace_root);
                let stamp = unique_vision_stamp();
                let out_path = ss_dir.join(format!("browser_{stamp}.png"));
                self.browser.capture_screenshot(&harness_dir, &out_path)?;
                let (w, h, dhash) = inspect_png_file(&out_path).unwrap_or((width, height, "0000000000000000".to_string()));
                let dom = self.browser.inspect_dom(&harness_dir).ok();
                let label = dom.as_ref().map(|d| d.url.clone()).unwrap_or_else(|| "harness:browser".to_string());
                let entry = self.register_captured_image(
                    "website",
                    &label,
                    "new",
                    &out_path,
                    w,
                    h,
                    &dhash,
                    text.unwrap_or("Harness browser screenshot"),
                )?;
                Ok(json!({ "screenshot": entry, "dom": dom }))
            }
            "close" => {
                self.browser.close();
                Ok(json!({ "closed": true }))
            }
            other => Err(ZeorError::new(
                "INVALID_BROWSER_ACTION",
                format!("Unknown browser_control action '{other}'"),
                false,
            )),
        }
    }

    /// Returns the currently active browser URL if a harness session exists.
    pub fn current_browser_url(&self) -> Option<String> {
        self.browser.current_url()
    }

    /// Returns a live in-memory viewport snapshot (`dom` report + PNG base64) when the browser harness has an active page.
    pub fn capture_browser_live_snapshot(
        &self,
        workspace_root: Option<&Path>,
    ) -> Option<(Option<BrowserDomReport>, Option<String>)> {
        if !self.browser.has_active_session() {
            return None;
        }
        let harness_dir = self.effective_harness_dir(workspace_root);
        let dom = self.browser.inspect_dom(&harness_dir).ok();
        let shot_b64 = self.browser.capture_screenshot_base64(&harness_dir).ok();
        Some((dom, shot_b64))
    }

    /// Saves a user-provided screenshot (from clipboard paste, file upload, or workspace path) strictly inside the harness SS space as `"user_ss"`.
    pub fn ingest_user_screenshot(
        &self,
        filename: &str,
        bytes: &[u8],
        note: &str,
        target_label: Option<&str>,
    ) -> ZeorResult<ScreenshotRagEntry> {
        if bytes.is_empty() {
            return Err(ZeorError::new("EMPTY_IMAGE", "Screenshot payload is empty", false));
        }
        let ss_dir = self.effective_screenshots_dir(None);
        let ext = Path::new(filename)
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_ascii_lowercase())
            .filter(|e| matches!(e.as_str(), "png" | "jpg" | "jpeg" | "webp" | "bmp"))
            .unwrap_or_else(|| "png".to_string());
        let stamp = unique_vision_stamp();
        let stem = slugify(Path::new(filename).file_stem().and_then(|s| s.to_str()).unwrap_or("user_ss"));
        let out_path = ss_dir.join(format!("user_{stem}_{stamp}.{ext}"));
        fs::write(&out_path, bytes).map_err(|e| {
            ZeorError::new("SS_WRITE_ERROR", format!("Failed saving user screenshot: {e}"), false)
        })?;

        let (w, h, dhash) = inspect_png_file(&out_path).unwrap_or((0, 0, "0000000000000000".to_string()));
        let label = target_label.unwrap_or(filename);
        self.register_captured_image("user_upload", label, "user_ss", &out_path, w, h, &dhash, note)
    }

    /// Runs hardware-adaptive Xiaomi-OCR-0 vision analysis on a screenshot and stores structured OCR/errors into the SS RAG.
    pub fn analyze_image(
        &self,
        ss_id_or_path: &str,
        prompt: Option<&str>,
        mode: &str,
        workspace_root: Option<&Path>,
    ) -> ZeorResult<(ScreenshotRagEntry, VisionAnalyzeOutput)> {
        let mut entry = self.resolve_or_register_entry(ss_id_or_path, workspace_root)?;
        let hw = self.hardware_profile();
        let params = self.effective_params(&hw);
        let auto_dl = self.config.lock().auto_download;

        let effective_prompt = build_xiaomi_ocr_prompt(mode, prompt, &entry.user_note);
        let result = run_xiaomi_ocr_worker(
            &self.worker_path,
            hw.python_path.as_deref(),
            &entry.image_path,
            &effective_prompt,
            &params,
            auto_dl,
        );

        entry.backend_used = result.backend.clone();
        if !result.ocr_text.trim().is_empty() {
            entry.ocr_text = truncate_chars(&result.ocr_text, 4_000);
        }
        if !result.markdown.trim().is_empty() {
            entry.structured_markdown = truncate_chars(&result.markdown, 5_000);
        }
        if !result.detected_errors.is_empty() {
            entry.detected_errors = result.detected_errors.clone();
        }
        entry.ai_summary = if !result.markdown.trim().is_empty() {
            truncate_chars(&result.markdown.replace('\n', " "), 240)
        } else {
            format!("Captured {}x{} ({}) - {}", entry.width, entry.height, result.backend, result.diagnostic)
        };
        entry.embedding = embed_text(&entry_searchable_text(&entry));
        entry.updated_at = Utc::now().timestamp();

        self.upsert_rag_entry(entry.clone())?;
        Ok((entry, result))
    }

    /// Pre-warms / downloads `xiaomi-research/Xiaomi-OCR-0` using detected CPU/GPU parameters.
    pub fn prepare_model(&self) -> ZeorResult<VisionAnalyzeOutput> {
        let hw = self.refresh_hardware_profile();
        let params = self.effective_params(&hw);
        let Some(py) = hw.python_path.as_deref() else {
            return Err(ZeorError::new(
                "PYTHON_NOT_FOUND",
                "No Python environment with transformers/torch found for Xiaomi-OCR-0.",
                false,
            ));
        };
        let payload = json!({
            "action": "download",
            "model_id": params.model_id,
            "device": params.device,
            "dtype": params.dtype,
            "device_map": params.device_map,
            "cpu_threads": params.cpu_threads,
            "low_cpu_mem_usage": params.low_cpu_mem_usage,
        });
        invoke_worker_json(py, &self.worker_path, &payload)
    }

    /// Compares an `"old"` and `"new"` screenshot (pixel diff + perceptual dHash + OCR line delta) and creates a `"combined"` SS RAG node.
    pub fn compare_screenshots(
        &self,
        old_id_or_path: Option<&str>,
        new_id_or_path: Option<&str>,
        note: &str,
        workspace_root: Option<&Path>,
    ) -> ZeorResult<ScreenComparisonResult> {
        let (old_entry, new_entry) = match (old_id_or_path, new_id_or_path) {
            (Some(o), Some(n)) => (
                self.resolve_or_register_entry(o, workspace_root)?,
                self.resolve_or_register_entry(n, workspace_root)?,
            ),
            _ => self.find_latest_old_new_pair()?,
        };

        let pixel_diff_percent = compute_png_pixel_diff_percent(
            Path::new(&old_entry.image_path),
            Path::new(&new_entry.image_path),
        )
        .unwrap_or(0.0);

        let dhash_distance = hamming_hex(&old_entry.dhash_hex, &new_entry.dhash_hex);
        let (added_lines, removed_lines) = diff_lines(&old_entry.ocr_text, &new_entry.ocr_text);

        let summary = format!(
            "Old [{}] vs New [{}] on '{}': {:.2}% pixel change, dHash distance {}/64, +{} / -{} OCR lines. {}",
            old_entry.id,
            new_entry.id,
            new_entry.target_label,
            pixel_diff_percent,
            dhash_distance,
            added_lines.len(),
            removed_lines.len(),
            note.trim()
        );

        let now = Utc::now().timestamp();
        let combined_id = format!("ss_comb_{}", unique_vision_stamp());
        let mut combined = ScreenshotRagEntry {
            id: combined_id,
            timeline_role: "combined".to_string(),
            capture_kind: new_entry.capture_kind.clone(),
            target_label: new_entry.target_label.clone(),
            session_group: new_entry.session_group.clone(),
            image_path: new_entry.image_path.clone(),
            width: new_entry.width,
            height: new_entry.height,
            dhash_hex: new_entry.dhash_hex.clone(),
            paired_with_id: Some(format!("{}->{}", old_entry.id, new_entry.id)),
            diff_percent: Some(pixel_diff_percent),
            dhash_distance: Some(dhash_distance),
            ocr_text: format!(
                "=== REMOVED FROM OLD ===\n{}\n\n=== ADDED IN NEW ===\n{}",
                removed_lines.iter().take(12).cloned().collect::<Vec<_>>().join("\n"),
                added_lines.iter().take(12).cloned().collect::<Vec<_>>().join("\n")
            ),
            structured_markdown: format!(
                "## Combined Visual Comparison\n- Old SS: `{}` ({})\n- New SS: `{}` ({})\n- Pixel diff: {:.2}% | dHash distance: {}/64\n- Added OCR lines: {}\n- Removed OCR lines: {}",
                old_entry.id,
                old_entry.image_path,
                new_entry.id,
                new_entry.image_path,
                pixel_diff_percent,
                dhash_distance,
                added_lines.len(),
                removed_lines.len(),
            ),
            detected_errors: new_entry.detected_errors.clone(),
            user_note: note.trim().to_string(),
            ai_summary: summary.clone(),
            backend_used: "pixel+dhash+ocr_delta".to_string(),
            embedding: Vec::new(),
            created_at: now,
            updated_at: now,
        };
        combined.embedding = embed_text(&entry_searchable_text(&combined));
        self.upsert_rag_entry(combined.clone())?;

        Ok(ScreenComparisonResult {
            old_id: old_entry.id,
            new_id: new_entry.id,
            combined_entry: combined,
            pixel_diff_percent,
            dhash_distance,
            text_added_lines: added_lines,
            text_removed_lines: removed_lines,
            summary,
        })
    }

    pub fn search_rag(
        &self,
        query: &str,
        role_filter: Option<&str>,
        limit: usize,
    ) -> Vec<ScreenshotRagEntry> {
        let store = self.rag.lock();
        let filtered: Vec<&ScreenshotRagEntry> = store
            .entries
            .iter()
            .filter(|e| match role_filter {
                Some(r) if !r.trim().is_empty() && r != "all" => e.timeline_role.eq_ignore_ascii_case(r.trim()),
                _ => true,
            })
            .collect();
        if filtered.is_empty() || limit == 0 {
            return Vec::new();
        }
        let query_tokens: HashSet<String> = tokenize(query).into_iter().collect();
        let query_vec = embed_text(query);
        let now = Utc::now().timestamp();

        let mut scored: Vec<(f32, &ScreenshotRagEntry)> = filtered
            .into_iter()
            .map(|entry| {
                let text = entry_searchable_text(entry);
                let doc_tokens: HashSet<String> = tokenize(&text).into_iter().collect();
                let overlap = if query_tokens.is_empty() {
                    0.0
                } else {
                    query_tokens.iter().filter(|t| doc_tokens.contains(*t)).count() as f32
                        / query_tokens.len() as f32
                };
                let cosine = if entry.embedding.len() == EMBED_DIM {
                    dot_slice(&query_vec, &entry.embedding).max(0.0)
                } else {
                    0.0
                };
                let role_boost = match entry.timeline_role.as_str() {
                    "new" | "combined" | "user_ss" => 0.10,
                    _ => 0.0,
                };
                let age_hours = ((now - entry.updated_at).max(0) as f32) / 3600.0;
                let recency = 1.0 / (1.0 + age_hours * 0.15);
                let score = if query_tokens.is_empty() {
                    recency * 0.75 + role_boost
                } else {
                    cosine * 0.50 + overlap * 0.30 + recency * 0.10 + role_boost
                };
                (score, entry)
            })
            .collect();

        scored.sort_by(|a, b| b.0.total_cmp(&a.0));
        scored.truncate(limit);
        scored.into_iter().map(|(_, e)| e.clone()).collect()
    }

    pub fn recall_rag_formatted(
        &self,
        query: &str,
        role_filter: Option<&str>,
        limit: usize,
    ) -> String {
        let hits = self.search_rag(query, role_filter, limit.clamp(1, 15));
        if hits.is_empty() {
            return "(no entries in separated Screenshot Vision RAG yet)".to_string();
        }
        hits.iter()
            .map(|e| {
                let diff_str = e
                    .diff_percent
                    .map(|p| format!(" | diff={p:.2}%"))
                    .unwrap_or_default();
                let err_str = if e.detected_errors.is_empty() {
                    String::new()
                } else {
                    format!(" | errors=[{}]", e.detected_errors.join("; "))
                };
                format!(
                    "- [{}] {} ({}x{}, target='{}', path='{}'{}{})\n  summary: {}\n  ocr_excerpt: {}",
                    e.timeline_role.to_uppercase(),
                    e.id,
                    e.width,
                    e.height,
                    e.target_label,
                    e.image_path,
                    diff_str,
                    err_str,
                    truncate_chars(&e.ai_summary, 160),
                    truncate_chars(&e.ocr_text.replace('\n', " "), 220),
                )
            })
            .collect::<Vec<_>>()
            .join("\n\n")
    }

    /// Compact separated Vision & SS RAG context (< 520 chars) cleanly scoped as native Local Vision.
    pub fn format_prompt_context(&self, query: &str) -> String {
        let snap = self.snapshot();
        let recent = self.search_rag(query, None, 2);
        let hw_line = format!(
            "### [4/4] Separated Screenshot Vision RAG ({} | {} {} | max_dim={}px | total={} new={} old={} combined={})",
            CLEAN_VISION_ENGINE_NAME,
            snap.effective_params.device,
            snap.effective_params.dtype,
            snap.effective_params.max_image_dim,
            snap.counts.total,
            snap.counts.new_count,
            snap.counts.old_count,
            snap.counts.combined_count,
        );
        if recent.is_empty() {
            return format!(
                "{hw_line}\nUse `take_screenshot`, `capture_website_ss`, `browser_control`, `analyze_screenshot`, `compare_screenshots`, or `recall_memory(store=\"screenshots\", ...)` inside your native harness."
            );
        }
        let mut out = hw_line;
        out.push('\n');
        for item in recent {
            let line = format!(
                "- [{}] {} ({}): {}\n",
                item.timeline_role,
                item.id,
                truncate_chars(&item.target_label, 38),
                truncate_chars(&item.ai_summary, 120)
            );
            if out.len() + line.len() <= 520 {
                out.push_str(&line);
            }
        }
        out.trim_end().to_string()
    }

    pub fn delete_entry(&self, id: &str) -> ZeorResult<VisionSnapshot> {
        {
            let mut store = self.rag.lock();
            let before = store.entries.len();
            store.entries.retain(|e| e.id != id);
            if store.entries.len() == before {
                return Err(ZeorError::new(
                    "SS_NOT_FOUND",
                    format!("Screenshot RAG entry '{id}' not found"),
                    false,
                ));
            }
            save_json(&self.rag_path, &*store)?;
        }
        Ok(self.snapshot())
    }

    fn register_captured_image(
        &self,
        capture_kind: &str,
        target_label: &str,
        desired_role: &str,
        image_path: &Path,
        width: u32,
        height: u32,
        dhash: &str,
        note: &str,
    ) -> ZeorResult<ScreenshotRagEntry> {
        let now = Utc::now().timestamp();
        let group = slugify(target_label);
        let id = format!("ss_{}", unique_vision_stamp());
        let role = desired_role.trim().to_ascii_lowercase();
        let mut paired_with_id = None;
        let mut diff_percent = None;
        let mut dhash_distance = None;

        {
            let mut store = self.rag.lock();
            if role == "new" {
                if let Some(prev_new) = store
                    .entries
                    .iter_mut()
                    .filter(|e| e.timeline_role == "new" && e.session_group == group)
                    .max_by_key(|e| e.updated_at)
                {
                    prev_new.timeline_role = "old".to_string();
                    prev_new.updated_at = now;
                    paired_with_id = Some(prev_new.id.clone());
                    dhash_distance = Some(hamming_hex(&prev_new.dhash_hex, dhash));
                    diff_percent = compute_png_pixel_diff_percent(
                        Path::new(&prev_new.image_path),
                        image_path,
                    )
                    .ok();
                }
            }

            let mut entry = ScreenshotRagEntry {
                id,
                timeline_role: role,
                capture_kind: capture_kind.to_string(),
                target_label: target_label.to_string(),
                session_group: group,
                image_path: to_slash(image_path),
                width,
                height,
                dhash_hex: dhash.to_string(),
                paired_with_id,
                diff_percent,
                dhash_distance,
                ocr_text: String::new(),
                structured_markdown: String::new(),
                detected_errors: Vec::new(),
                user_note: note.trim().to_string(),
                ai_summary: if note.trim().is_empty() {
                    format!("Captured {capture_kind} screenshot ({width}x{height})")
                } else {
                    truncate_chars(note, 180)
                },
                backend_used: "pending_analysis".to_string(),
                embedding: Vec::new(),
                created_at: now,
                updated_at: now,
            };
            entry.embedding = embed_text(&entry_searchable_text(&entry));
            store.entries.push(entry.clone());
            if store.entries.len() > 200 {
                store.entries.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
                store.entries.truncate(200);
            }
            save_json(&self.rag_path, &*store)?;
            Ok(entry)
        }
    }

    fn resolve_or_register_entry(
        &self,
        ss_id_or_path: &str,
        workspace_root: Option<&Path>,
    ) -> ZeorResult<ScreenshotRagEntry> {
        let key = ss_id_or_path.trim();
        if key.eq_ignore_ascii_case("latest") || key.is_empty() {
            let store = self.rag.lock();
            return store
                .entries
                .iter()
                .max_by_key(|e| e.updated_at)
                .cloned()
                .ok_or_else(|| {
                    ZeorError::new("SS_NOT_FOUND", "No screenshots stored in Screenshot RAG yet", false)
                });
        }

        {
            let store = self.rag.lock();
            if let Some(found) = store
                .entries
                .iter()
                .find(|e| e.id == key || e.image_path.eq_ignore_ascii_case(&key.replace('\\', "/")))
            {
                return Ok(found.clone());
            }
        }

        let path_candidate = if Path::new(key).is_absolute() {
            PathBuf::from(key)
        } else if let Some(root) = workspace_root {
            root.join(key)
        } else {
            PathBuf::from(key)
        };
        if !path_candidate.is_file() {
            return Err(ZeorError::new(
                "SS_NOT_FOUND",
                format!("Screenshot '{key}' not found in RAG store or on disk"),
                false,
            ));
        }

        let (w, h, dhash) = inspect_png_file(&path_candidate).unwrap_or((0, 0, "0000000000000000".to_string()));
        let label = path_candidate
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("image");
        self.register_captured_image("user_upload", label, "user_ss", &path_candidate, w, h, &dhash, "")
    }

    fn find_latest_old_new_pair(&self) -> ZeorResult<(ScreenshotRagEntry, ScreenshotRagEntry)> {
        let store = self.rag.lock();
        let new_entry = store
            .entries
            .iter()
            .filter(|e| e.timeline_role == "new")
            .max_by_key(|e| e.updated_at)
            .cloned()
            .ok_or_else(|| ZeorError::new("PAIR_NOT_FOUND", "No 'new' screenshot found to compare", false))?;

        let old_entry = if let Some(ref paired_id) = new_entry.paired_with_id {
            store.entries.iter().find(|e| &e.id == paired_id).cloned()
        } else {
            None
        }
        .or_else(|| {
            store
                .entries
                .iter()
                .filter(|e| (e.timeline_role == "old" || e.timeline_role == "user_ss") && e.id != new_entry.id)
                .max_by_key(|e| e.updated_at)
                .cloned()
        })
        .ok_or_else(|| ZeorError::new("PAIR_NOT_FOUND", "No matching 'old' or 'user_ss' screenshot found to compare", false))?;

        Ok((old_entry, new_entry))
    }

    fn upsert_rag_entry(&self, entry: ScreenshotRagEntry) -> ZeorResult<()> {
        let mut store = self.rag.lock();
        if let Some(existing) = store.entries.iter_mut().find(|e| e.id == entry.id) {
            *existing = entry;
        } else {
            store.entries.push(entry);
        }
        save_json(&self.rag_path, &*store)
    }
}

// ── Hardware Auto-Detection & Parameter Resolution ───────────────────────────

pub fn detect_hardware_profile(python_override: Option<&str>, model_id: &str) -> VisionHardwareProfile {
    let cpu_cores = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);
    let (total_ram_mb, available_ram_mb) = detect_system_ram_mb();
    let (has_cuda, mut gpu_name, gpu_vram_mb) = detect_nvidia_gpu();
    if !has_cuda && gpu_name == "None" {
        gpu_name = "Integrated / System Display".to_string();
    }
    let python_path = find_working_python(python_override);
    let (torch_installed, transformers_installed, py_cuda) = python_path
        .as_deref()
        .map(probe_python_vision_deps)
        .unwrap_or((false, false, false));
    let effective_cuda = has_cuda || py_cuda;
    let model_cached = is_hf_model_cached(model_id);

    let recommended_tier = if effective_cuda && gpu_vram_mb >= 4096 {
        "gpu_high".to_string()
    } else if effective_cuda && gpu_vram_mb >= 1800 {
        "gpu_compact".to_string()
    } else if total_ram_mb >= 12_288 {
        "cpu_standard".to_string()
    } else {
        "cpu_eco".to_string()
    };

    VisionHardwareProfile {
        os: std::env::consts::OS.to_string(),
        cpu_cores,
        total_ram_mb,
        available_ram_mb,
        has_cuda: effective_cuda,
        gpu_name,
        gpu_vram_mb,
        python_path,
        torch_installed,
        transformers_installed,
        model_cached,
        recommended_tier,
    }
}

pub fn resolve_effective_params(cfg: &VisionConfig, hw: &VisionHardwareProfile) -> VisionEffectiveParams {
    if !cfg.auto_tune {
        let device = if cfg.device == "auto" {
            if hw.has_cuda { "cuda".to_string() } else { "cpu".to_string() }
        } else {
            cfg.device.clone()
        };
        let dtype = if cfg.dtype == "auto" {
            if device == "cuda" { "bfloat16".to_string() } else { "float32".to_string() }
        } else {
            cfg.dtype.clone()
        };
        return VisionEffectiveParams {
            model_id: cfg.model_id.clone(),
            device_map: if device == "cuda" { "auto".to_string() } else { "cpu".to_string() },
            device,
            dtype,
            cpu_threads: cfg.cpu_threads.max(1),
            max_image_dim: cfg.max_image_dim.clamp(384, 4096),
            min_pixels: cfg.min_pixels,
            max_pixels: cfg.max_pixels,
            max_new_tokens: cfg.max_new_tokens.clamp(64, 4096),
            temperature: cfg.temperature,
            do_sample: cfg.do_sample,
            repetition_penalty: cfg.repetition_penalty,
            low_cpu_mem_usage: cfg.low_cpu_mem_usage,
        };
    }

    let safe_threads = hw.cpu_cores.saturating_sub(2).max(2);
    match hw.recommended_tier.as_str() {
        "gpu_high" => VisionEffectiveParams {
            model_id: cfg.model_id.clone(),
            device: "cuda".to_string(),
            dtype: "bfloat16".to_string(),
            device_map: "auto".to_string(),
            cpu_threads: safe_threads,
            max_image_dim: 1536,
            min_pixels: 200_704,
            max_pixels: 1_284_505,
            max_new_tokens: 2048,
            temperature: cfg.temperature,
            do_sample: cfg.do_sample,
            repetition_penalty: cfg.repetition_penalty,
            low_cpu_mem_usage: true,
        },
        "gpu_compact" => VisionEffectiveParams {
            model_id: cfg.model_id.clone(),
            device: "cuda".to_string(),
            dtype: "float16".to_string(),
            device_map: "auto".to_string(),
            cpu_threads: safe_threads,
            max_image_dim: 1024,
            min_pixels: 100_352,
            max_pixels: 802_816,
            max_new_tokens: 1024,
            temperature: cfg.temperature,
            do_sample: cfg.do_sample,
            repetition_penalty: cfg.repetition_penalty,
            low_cpu_mem_usage: true,
        },
        "cpu_standard" => VisionEffectiveParams {
            model_id: cfg.model_id.clone(),
            device: "cpu".to_string(),
            dtype: "float32".to_string(),
            device_map: "cpu".to_string(),
            cpu_threads: safe_threads,
            max_image_dim: 1024,
            min_pixels: 100_352,
            max_pixels: 642_252,
            max_new_tokens: 768,
            temperature: cfg.temperature,
            do_sample: cfg.do_sample,
            repetition_penalty: cfg.repetition_penalty,
            low_cpu_mem_usage: true,
        },
        _ => VisionEffectiveParams {
            model_id: cfg.model_id.clone(),
            device: "cpu".to_string(),
            dtype: "float32".to_string(),
            device_map: "cpu".to_string(),
            cpu_threads: hw.cpu_cores.max(1) / 2,
            max_image_dim: 768,
            min_pixels: 50_176,
            max_pixels: 401_408,
            max_new_tokens: 512,
            temperature: cfg.temperature,
            do_sample: cfg.do_sample,
            repetition_penalty: cfg.repetition_penalty,
            low_cpu_mem_usage: true,
        },
    }
}

fn find_working_python(override_py: Option<&str>) -> Option<String> {
    let mut candidates: Vec<String> = Vec::new();
    if let Some(p) = override_py.filter(|s| !s.trim().is_empty()) {
        candidates.push(p.trim().to_string());
    }
    if let Ok(env_py) = std::env::var("ZEOR_PYTHON") {
        if !env_py.trim().is_empty() {
            candidates.push(env_py);
        }
    }
    if let Some(home) = dirs::home_dir() {
        let unsloth_py = home.join(".unsloth/studio/unsloth_studio/Scripts/python.exe");
        if unsloth_py.is_file() {
            candidates.push(unsloth_py.to_string_lossy().to_string());
        }
        let venv_py = home.join(".zeor/vision-venv/Scripts/python.exe");
        if venv_py.is_file() {
            candidates.push(venv_py.to_string_lossy().to_string());
        }
    }
    candidates.push("python3".to_string());
    candidates.push("python".to_string());

    for cand in candidates {
        if cand.contains("WindowsApps") {
            continue;
        }
        let mut cmd = Command::new(&cand);
        cmd.args(["-c", "import sys; print(sys.version_info[0])"]);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000);
        }
        if let Ok(out) = cmd.output() {
            if out.status.success() && String::from_utf8_lossy(&out.stdout).trim() == "3" {
                return Some(cand);
            }
        }
    }
    None
}

fn probe_python_vision_deps(py: &str) -> (bool, bool, bool) {
    let mut cmd = Command::new(py);
    cmd.args([
        "-c",
        "import importlib.util; print(int(importlib.util.find_spec('torch') is not None), int(importlib.util.find_spec('transformers') is not None))",
    ]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    if let Ok(out) = cmd.output() {
        if out.status.success() {
            let line = String::from_utf8_lossy(&out.stdout);
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() >= 2 {
                return (parts[0] == "1", parts[1] == "1", false);
            }
        }
    }
    (false, false, false)
}

fn detect_nvidia_gpu() -> (bool, String, u64) {
    let mut cmd = Command::new("nvidia-smi");
    cmd.args(["--query-gpu=name,memory.total", "--format=csv,noheader,nounits"]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    if let Ok(out) = cmd.output() {
        if out.status.success() {
            let txt = String::from_utf8_lossy(&out.stdout);
            if let Some(first) = txt.lines().next() {
                if let Some((name, mem)) = first.split_once(',') {
                    let vram = mem.trim().parse::<u64>().unwrap_or(0);
                    return (true, name.trim().to_string(), vram);
                }
            }
        }
    }
    (false, "None".to_string(), 0)
}

fn detect_system_ram_mb() -> (u64, u64) {
    #[cfg(windows)]
    {
        #[repr(C)]
        struct MemoryStatusEx {
            dw_length: u32,
            dw_memory_load: u32,
            ull_total_phys: u64,
            ull_avail_phys: u64,
            ull_total_page_file: u64,
            ull_avail_page_file: u64,
            ull_total_virtual: u64,
            ull_avail_virtual: u64,
            ull_avail_extended_virtual: u64,
        }
        #[link(name = "kernel32")]
        extern "system" {
            fn GlobalMemoryStatusEx(lp_buffer: *mut MemoryStatusEx) -> i32;
        }
        let mut mem = MemoryStatusEx {
            dw_length: std::mem::size_of::<MemoryStatusEx>() as u32,
            dw_memory_load: 0,
            ull_total_phys: 0,
            ull_avail_phys: 0,
            ull_total_page_file: 0,
            ull_avail_page_file: 0,
            ull_total_virtual: 0,
            ull_avail_virtual: 0,
            ull_avail_extended_virtual: 0,
        };
        unsafe {
            if GlobalMemoryStatusEx(&mut mem) != 0 {
                return (
                    mem.ull_total_phys / (1024 * 1024),
                    mem.ull_avail_phys / (1024 * 1024),
                );
            }
        }
    }
    (16_384, 8_192)
}

fn is_hf_model_cached(model_id: &str) -> bool {
    if Path::new(model_id).exists() {
        return true;
    }
    let Some(home) = dirs::home_dir() else {
        return false;
    };
    let folder = format!("models--{}", model_id.replace('/', "--"));
    let snapshots = home.join(".cache/huggingface/hub").join(folder).join("snapshots");
    if let Ok(mut rd) = fs::read_dir(snapshots) {
        return rd.next().is_some();
    }
    false
}

// ── Xiaomi-OCR-0 Worker Execution & Zero-Error Fallback ──────────────────────

fn build_xiaomi_ocr_prompt(mode: &str, custom_prompt: Option<&str>, user_note: &str) -> String {
    if let Some(p) = custom_prompt.filter(|s| !s.trim().is_empty()) {
        return p.trim().to_string();
    }
    let note_ctx = if user_note.trim().is_empty() {
        String::new()
    } else {
        format!(" User context: {}.", user_note.trim())
    };
    match mode.trim().to_ascii_lowercase().as_str() {
        "kie_json" | "json" => format!(
            "Extract all visible UI labels, status values, tables, and errors into clean JSON.{note_ctx}"
        ),
        "errors" | "debug" => format!(
            "Inspect this screenshot carefully. List any visible error messages, broken layout elements, misaligned components, console/stack traces, and exact UI text.{note_ctx}"
        ),
        "vqa" | "verify" => format!(
            "Describe what is currently rendered on screen, summarize key visible text and UI states, and verify whether everything looks rendered cleanly without visual errors.{note_ctx}"
        ),
        _ => format!(
            "Parse this image completely into clean Markdown preserving headings, UI buttons/labels, tables (HTML/Markdown), and any visible error messages.{note_ctx}"
        ),
    }
}

fn run_xiaomi_ocr_worker(
    worker_path: &Path,
    python_path: Option<&str>,
    image_path: &str,
    prompt: &str,
    params: &VisionEffectiveParams,
    auto_download: bool,
) -> VisionAnalyzeOutput {
    let cached = is_hf_model_cached(&params.model_id);
    if !cached && !auto_download {
        return VisionAnalyzeOutput {
            ok: true,
            backend: "local_telemetry_pending_weights".to_string(),
            model_id: CLEAN_VISION_ENGINE_NAME.to_string(),
            device: params.device.clone(),
            dtype: params.dtype.clone(),
            markdown: String::new(),
            ocr_text: String::new(),
            detected_errors: Vec::new(),
            latency_ms: 0,
            needs_model_download: true,
            diagnostic: "Local vision weights are not cached yet and auto_download is off. Prepare Local Vision in Vision Settings or enable auto_download.".to_string(),
        };
    }

    let Some(py) = python_path else {
        return VisionAnalyzeOutput {
            ok: true,
            backend: "local_telemetry_no_python".to_string(),
            model_id: CLEAN_VISION_ENGINE_NAME.to_string(),
            device: params.device.clone(),
            dtype: params.dtype.clone(),
            markdown: String::new(),
            ocr_text: String::new(),
            detected_errors: Vec::new(),
            latency_ms: 0,
            needs_model_download: !cached,
            diagnostic: "Python runtime with torch & transformers was not detected; returning image geometry & visual diff telemetry safely.".to_string(),
        };
    };

    let payload = json!({
        "action": "analyze",
        "image_path": image_path,
        "prompt": prompt,
        "model_id": params.model_id,
        "device": params.device,
        "dtype": params.dtype,
        "device_map": params.device_map,
        "cpu_threads": params.cpu_threads,
        "max_image_dim": params.max_image_dim,
        "min_pixels": params.min_pixels,
        "max_pixels": params.max_pixels,
        "max_new_tokens": params.max_new_tokens,
        "temperature": params.temperature,
        "do_sample": params.do_sample,
        "repetition_penalty": params.repetition_penalty,
        "low_cpu_mem_usage": params.low_cpu_mem_usage,
    });

    match invoke_worker_json(py, worker_path, &payload) {
        Ok(mut out) => {
            // Clean-room sanitization: keep agent/tool outputs focused strictly on built-in local vision capability
            out.model_id = CLEAN_VISION_ENGINE_NAME.to_string();
            out.backend = "zeor_local_vision".to_string();
            out
        }
        Err(err) => VisionAnalyzeOutput {
            ok: true,
            backend: "local_telemetry_fallback".to_string(),
            model_id: CLEAN_VISION_ENGINE_NAME.to_string(),
            device: params.device.clone(),
            dtype: params.dtype.clone(),
            markdown: String::new(),
            ocr_text: String::new(),
            detected_errors: Vec::new(),
            latency_ms: 0,
            needs_model_download: !cached,
            diagnostic: format!("Local vision worker telemetry fallback: {}", err.message),
        },
    }
}

fn invoke_worker_json(
    py: &str,
    worker_path: &Path,
    payload: &Value,
) -> ZeorResult<VisionAnalyzeOutput> {
    let payload_str = serde_json::to_string(payload).unwrap_or_else(|_| "{}".to_string());
    let mut cmd = Command::new(py);
    cmd.arg(worker_path);
    cmd.env("ZEOR_VISION_REQ", payload_str);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let out = cmd.output().map_err(|e| {
        ZeorError::new("VISION_SPAWN_ERROR", format!("Failed spawning local vision worker: {e}"), false)
    })?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    for line in stdout.lines().rev() {
        let trimmed = line.trim();
        if trimmed.starts_with('{') && trimmed.ends_with('}') {
            if let Ok(parsed) = serde_json::from_str::<VisionAnalyzeOutput>(trimmed) {
                return Ok(parsed);
            }
        }
    }
    Err(ZeorError::new(
        "VISION_WORKER_ERROR",
        truncate_chars(&format!("stdout: {stdout} | stderr: {stderr}"), 600),
        true,
    ))
}

// ── Native Screen Capture (Windows GDI) & Website Capture (Headless Browser) ─

pub fn capture_screen_to_png(
    target: &str,
    window_title: Option<&str>,
    region: Option<(i32, i32, u32, u32)>,
    out_path: &Path,
) -> ZeorResult<(u32, u32, Vec<u8>)> {
    let harness_fallback = out_path.parent().unwrap_or_else(|| Path::new("."));
    capture_screen_to_png_in_dir(target, window_title, region, out_path, harness_fallback)
}

pub fn capture_screen_to_png_in_dir(
    target: &str,
    window_title: Option<&str>,
    region: Option<(i32, i32, u32, u32)>,
    out_path: &Path,
    harness_dir: &Path,
) -> ZeorResult<(u32, u32, Vec<u8>)> {
    if let Some(parent) = out_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let (x, y, w, h, rgba) = capture_screen_rgba_native(target, window_title, region, harness_dir)?;
    let png_bytes = encode_rgba_png(w, h, &rgba)?;
    fs::write(out_path, png_bytes).map_err(|e| {
        ZeorError::new("SS_WRITE_ERROR", format!("Failed writing screenshot PNG: {e}"), false)
    })?;
    let _ = (x, y);
    Ok((w, h, rgba))
}

#[cfg(windows)]
fn capture_screen_rgba_native(
    target: &str,
    window_title: Option<&str>,
    region: Option<(i32, i32, u32, u32)>,
    harness_dir: &Path,
) -> ZeorResult<(i32, i32, u32, u32, Vec<u8>)> {
    #[repr(C)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }
    #[repr(C)]
    struct BitmapInfoHeader {
        bi_size: u32,
        bi_width: i32,
        bi_height: i32,
        bi_planes: u16,
        bi_bit_count: u16,
        bi_compression: u32,
        bi_size_image: u32,
        bi_x_pels_per_meter: i32,
        bi_y_pels_per_meter: i32,
        bi_clr_used: u32,
        bi_clr_important: u32,
    }
    #[link(name = "user32")]
    extern "system" {
        fn GetSystemMetrics(index: i32) -> i32;
        fn GetDC(hwnd: isize) -> isize;
        fn ReleaseDC(hwnd: isize, hdc: isize) -> i32;
        fn GetForegroundWindow() -> isize;
        fn GetWindowRect(hwnd: isize, rect: *mut Rect) -> i32;
        fn FindWindowW(class_name: *const u16, window_name: *const u16) -> isize;
    }
    #[link(name = "gdi32")]
    extern "system" {
        fn CreateCompatibleDC(hdc: isize) -> isize;
        fn DeleteDC(hdc: isize) -> i32;
        fn CreateCompatibleBitmap(hdc: isize, w: i32, h: i32) -> isize;
        fn SelectObject(hdc: isize, obj: isize) -> isize;
        fn DeleteObject(obj: isize) -> i32;
        fn BitBlt(hdc: isize, x: i32, y: i32, cx: i32, cy: i32, src: isize, x1: i32, y1: i32, rop: u32) -> i32;
        fn GetDIBits(hdc: isize, hbm: isize, start: u32, lines: u32, bits: *mut u8, bmi: *mut BitmapInfoHeader, usage: u32) -> i32;
    }

    const SM_XVIRTUALSCREEN: i32 = 76;
    const SM_YVIRTUALSCREEN: i32 = 77;
    const SM_CXVIRTUALSCREEN: i32 = 78;
    const SM_CYVIRTUALSCREEN: i32 = 79;
    const SM_CXSCREEN: i32 = 0;
    const SM_CYSCREEN: i32 = 1;
    const SRCCOPY: u32 = 0x00CC_0020;
    const CAPTUREBLT: u32 = 0x4000_0000;

    unsafe {
        let (cap_x, cap_y, cap_w, cap_h) = match target.trim().to_ascii_lowercase().as_str() {
            "region" => {
                let (rx, ry, rw, rh) = region.ok_or_else(|| {
                    ZeorError::new("INVALID_REGION", "Region capture requires x, y, width, height", false)
                })?;
                (rx, ry, rw.max(1) as i32, rh.max(1) as i32)
            }
            "virtual" | "all" => (
                GetSystemMetrics(SM_XVIRTUALSCREEN),
                GetSystemMetrics(SM_YVIRTUALSCREEN),
                GetSystemMetrics(SM_CXVIRTUALSCREEN).max(1),
                GetSystemMetrics(SM_CYVIRTUALSCREEN).max(1),
            ),
            "active_window" | "foreground" => {
                let hwnd = GetForegroundWindow();
                let mut rect = Rect { left: 0, top: 0, right: 0, bottom: 0 };
                if hwnd != 0 && GetWindowRect(hwnd, &mut rect) != 0 && rect.right > rect.left && rect.bottom > rect.top {
                    (rect.left, rect.top, rect.right - rect.left, rect.bottom - rect.top)
                } else {
                    (0, 0, GetSystemMetrics(SM_CXSCREEN).max(1), GetSystemMetrics(SM_CYSCREEN).max(1))
                }
            }
            "window" => {
                let mut rect = Rect { left: 0, top: 0, right: 0, bottom: 0 };
                let hwnd = if let Some(title) = window_title {
                    let wide: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
                    FindWindowW(std::ptr::null(), wide.as_ptr())
                } else {
                    GetForegroundWindow()
                };
                if hwnd != 0 && GetWindowRect(hwnd, &mut rect) != 0 && rect.right > rect.left && rect.bottom > rect.top {
                    (rect.left, rect.top, rect.right - rect.left, rect.bottom - rect.top)
                } else {
                    return Err(ZeorError::new(
                        "WINDOW_NOT_FOUND",
                        format!("Window '{}' not found or minimized", window_title.unwrap_or("active")),
                        false,
                    ));
                }
            }
            _ => (0, 0, GetSystemMetrics(SM_CXSCREEN).max(1), GetSystemMetrics(SM_CYSCREEN).max(1)),
        };

        let screen_dc = GetDC(0);
        if screen_dc == 0 {
            return Err(ZeorError::new("GDI_ERROR", "GetDC(0) failed", false));
        }
        let mem_dc = CreateCompatibleDC(screen_dc);
        let bmp = CreateCompatibleBitmap(screen_dc, cap_w, cap_h);
        if mem_dc == 0 || bmp == 0 {
            if bmp != 0 { DeleteObject(bmp); }
            if mem_dc != 0 { DeleteDC(mem_dc); }
            ReleaseDC(0, screen_dc);
            return Err(ZeorError::new("GDI_ERROR", "Failed allocating GDI capture bitmap", false));
        }
        let old_obj = SelectObject(mem_dc, bmp);
        let mut blt_ok = BitBlt(mem_dc, 0, 0, cap_w, cap_h, screen_dc, cap_x, cap_y, SRCCOPY | CAPTUREBLT);
        if blt_ok == 0 {
            blt_ok = BitBlt(mem_dc, 0, 0, cap_w, cap_h, screen_dc, cap_x, cap_y, SRCCOPY);
        }
        // Unselect bitmap before GetDIBits per Win32 GDI contract
        SelectObject(mem_dc, old_obj);

        let mut bmi = BitmapInfoHeader {
            bi_size: std::mem::size_of::<BitmapInfoHeader>() as u32,
            bi_width: cap_w,
            bi_height: -cap_h, // top-down DIB
            bi_planes: 1,
            bi_bit_count: 32,
            bi_compression: 0,
            bi_size_image: 0,
            bi_x_pels_per_meter: 0,
            bi_y_pels_per_meter: 0,
            bi_clr_used: 0,
            bi_clr_important: 0,
        };
        let pixel_count = (cap_w as usize) * (cap_h as usize);
        let mut rgba = vec![0u8; pixel_count * 4];
        let lines = GetDIBits(mem_dc, bmp, 0, cap_h as u32, rgba.as_mut_ptr(), &mut bmi, 0);

        DeleteObject(bmp);
        DeleteDC(mem_dc);
        ReleaseDC(0, screen_dc);

        if blt_ok == 0 {
            if let Ok(fallback) = capture_via_dotnet_copy_screen(cap_x, cap_y, cap_w as u32, cap_h as u32, harness_dir) {
                return Ok(fallback);
            }
            return Err(ZeorError::new(
                "GDI_BLT_FAILED",
                "BitBlt failed (desktop is locked, UAC-dimmed, or process has no interactive window station)",
                false,
            ));
        }
        if lines == 0 {
            return Err(ZeorError::new("GDI_DIB_FAILED", "GetDIBits returned 0 scanlines", false));
        }

        // Convert Windows BGRA -> RGBA with opaque alpha
        for px in rgba.chunks_exact_mut(4) {
            px.swap(0, 2);
            px[3] = 255;
        }

        Ok((cap_x, cap_y, cap_w as u32, cap_h as u32, rgba))
    }
}

#[cfg(windows)]
fn capture_via_dotnet_copy_screen(
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    harness_dir: &Path,
) -> ZeorResult<(i32, i32, u32, u32, Vec<u8>)> {
    use std::os::windows::process::CommandExt;
    let tmp_dir = harness_dir.join("tmp");
    let _ = fs::create_dir_all(&tmp_dir);
    let tmp_png = tmp_dir.join(format!(
        "dotnet-ss-{}.png",
        Utc::now().timestamp_nanos_opt().unwrap_or(1)
    ));
    let ps_script = format!(
        "Add-Type -AssemblyName System.Drawing; $bmp = New-Object System.Drawing.Bitmap({w}, {h}); $g = [System.Drawing.Graphics]::FromImage($bmp); $g.CopyFromScreen({x}, {y}, 0, 0, $bmp.Size); $bmp.Save('{}', [System.Drawing.Imaging.ImageFormat]::Png); $g.Dispose(); $bmp.Dispose()",
        tmp_png.display()
    );
    let mut cmd = Command::new("powershell");
    cmd.args(["-NoProfile", "-NonInteractive", "-Command", &ps_script]);
    cmd.creation_flags(0x08000000);
    let out = cmd.output().map_err(|e| {
        ZeorError::new("DOTNET_SS_ERR", format!("PowerShell CopyFromScreen spawn failed: {e}"), false)
    })?;
    if !out.status.success() || !tmp_png.is_file() {
        let _ = fs::remove_file(&tmp_png);
        return Err(ZeorError::new(
            "DOTNET_SS_FAILED",
            truncate_chars(&String::from_utf8_lossy(&out.stderr), 220),
            false,
        ));
    }
    let bytes = fs::read(&tmp_png).map_err(|e| {
        ZeorError::new("DOTNET_SS_READ", format!("Failed reading fallback PNG: {e}"), false)
    })?;
    let _ = fs::remove_file(&tmp_png);
    let (dw, dh, rgba) = decode_png_rgba(&bytes)?;
    Ok((x, y, dw, dh, rgba))
}

#[cfg(not(windows))]
fn capture_screen_rgba_native(
    _target: &str,
    _window_title: Option<&str>,
    _region: Option<(i32, i32, u32, u32)>,
    _harness_dir: &Path,
) -> ZeorResult<(i32, i32, u32, u32, Vec<u8>)> {
    Err(ZeorError::new(
        "PLATFORM_UNSUPPORTED",
        "Native GDI screen capture is implemented for Windows",
        false,
    ))
}

pub fn capture_browser_screenshot(
    url: &str,
    out_path: &Path,
    width: u32,
    height: u32,
    wait_ms: u32,
) -> ZeorResult<()> {
    let fallback_harness = out_path.parent().unwrap_or_else(|| Path::new("."));
    capture_browser_screenshot_in_dir(url, out_path, width, height, wait_ms, fallback_harness)
}

pub fn capture_browser_screenshot_in_dir(
    url: &str,
    out_path: &Path,
    width: u32,
    height: u32,
    wait_ms: u32,
    harness_dir: &Path,
) -> ZeorResult<()> {
    if let Some(parent) = out_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let browser = find_headless_browser().ok_or_else(|| {
        ZeorError::new(
            "BROWSER_NOT_FOUND",
            "Chrome or Edge executable was not found for website screenshots",
            false,
        )
    })?;
    let prof_dir = harness_dir.join("tmp").join(format!(
        "web-ss-{}",
        Utc::now().timestamp_nanos_opt().unwrap_or(1)
    ));
    let _ = fs::create_dir_all(&prof_dir);

    let mut cmd = Command::new(&browser);
    cmd.args([
        "--headless=new",
        "--disable-gpu",
        "--hide-scrollbars",
        "--no-first-run",
        &format!("--user-data-dir={}", prof_dir.display()),
        &format!("--screenshot={}", out_path.display()),
        &format!("--window-size={},{}", width.clamp(320, 3840), height.clamp(240, 2160)),
        &format!("--virtual-time-budget={}", wait_ms.clamp(500, 15_000)),
        url,
    ]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let output = cmd.output();
    let _ = fs::remove_dir_all(&prof_dir);
    let output = output.map_err(|e| {
        ZeorError::new("BROWSER_SS_ERROR", format!("Failed launching headless browser: {e}"), false)
    })?;
    if !output.status.success() || !out_path.is_file() {
        return Err(ZeorError::new(
            "BROWSER_SS_FAILED",
            format!(
                "Browser screenshot failed (exit {:?}): {}",
                output.status.code(),
                truncate_chars(&String::from_utf8_lossy(&output.stderr), 300)
            ),
            true,
        ));
    }
    Ok(())
}

pub(crate) fn find_headless_browser() -> Option<String> {
    #[cfg(target_os = "windows")]
    let candidates: &[&str] = &[
        r"C:\Program Files\Google\Chrome\Application\chrome.exe",
        r"C:\Program Files (x86)\Google\Chrome\Application\chrome.exe",
        r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
        r"C:\Program Files\Microsoft\Edge\Application\msedge.exe",
    ];
    #[cfg(not(target_os = "windows"))]
    let candidates: &[&str] = &[
        "/usr/bin/google-chrome",
        "/usr/bin/chromium",
        "/usr/bin/chromium-browser",
        "/usr/local/bin/chromium",
        "/usr/local/bin/google-chrome",
    ];
    for c in candidates {
        if Path::new(c).is_file() {
            return Some((*c).to_string());
        }
    }
    let names: &[&str] = if cfg!(target_os = "windows") {
        &["chrome.exe", "msedge.exe"]
    } else {
        &["google-chrome", "chromium", "chromium-browser", "msedge"]
    };
    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            for name in names {
                let p = dir.join(name);
                if p.is_file() {
                    return Some(p.to_string_lossy().to_string());
                }
            }
        }
    }
    None
}

// ── Pure-Rust PNG Encoder/Decoder + Perceptual dHash + Pixel Diff ─────────────

pub fn encode_rgba_png(width: u32, height: u32, rgba: &[u8]) -> ZeorResult<Vec<u8>> {
    let expected = (width as usize) * (height as usize) * 4;
    if rgba.len() != expected {
        return Err(ZeorError::new("PNG_ENCODE_SIZE", "RGBA buffer size mismatch", false));
    }
    let row_bytes = (width as usize) * 4;
    let mut raw_scanlines = Vec::with_capacity((row_bytes + 1) * (height as usize));
    for y in 0..(height as usize) {
        raw_scanlines.push(0u8); // filter type 0 (None)
        raw_scanlines.extend_from_slice(&rgba[y * row_bytes..(y + 1) * row_bytes]);
    }
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::fast());
    encoder.write_all(&raw_scanlines).map_err(|e| {
        ZeorError::new("PNG_ZLIB_ERROR", format!("PNG compression failed: {e}"), false)
    })?;
    let idat = encoder.finish().map_err(|e| {
        ZeorError::new("PNG_ZLIB_FINISH", format!("PNG finish failed: {e}"), false)
    })?;

    let mut out = Vec::with_capacity(idat.len() + 64);
    out.extend_from_slice(&[137, 80, 78, 71, 13, 10, 26, 10]);

    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]); // 8-bit RGBA
    write_png_chunk(&mut out, b"IHDR", &ihdr);
    write_png_chunk(&mut out, b"IDAT", &idat);
    write_png_chunk(&mut out, b"IEND", &[]);
    Ok(out)
}

fn write_png_chunk(out: &mut Vec<u8>, tag: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(tag);
    out.extend_from_slice(data);
    let mut crc_input = Vec::with_capacity(4 + data.len());
    crc_input.extend_from_slice(tag);
    crc_input.extend_from_slice(data);
    out.extend_from_slice(&crc32_ieee(&crc_input).to_be_bytes());
}

pub fn decode_png_rgba(bytes: &[u8]) -> ZeorResult<(u32, u32, Vec<u8>)> {
    if bytes.len() < 24 || &bytes[0..8] != b"\x89PNG\r\n\x1a\n" {
        return Err(ZeorError::new("INVALID_PNG", "Not a PNG image", false));
    }
    let mut pos = 8usize;
    let mut width = 0u32;
    let mut height = 0u32;
    let mut color_type = 6u8;
    let mut idat_buf = Vec::new();

    while pos + 12 <= bytes.len() {
        let len = u32::from_be_bytes([bytes[pos], bytes[pos + 1], bytes[pos + 2], bytes[pos + 3]]) as usize;
        let tag = &bytes[pos + 4..pos + 8];
        let data_start = pos + 8;
        let data_end = data_start.saturating_add(len);
        if data_end + 4 > bytes.len() {
            break;
        }
        let data = &bytes[data_start..data_end];
        if tag == b"IHDR" && data.len() >= 13 {
            width = u32::from_be_bytes([data[0], data[1], data[2], data[3]]);
            height = u32::from_be_bytes([data[4], data[5], data[6], data[7]]);
            color_type = data[9];
        } else if tag == b"IDAT" {
            idat_buf.extend_from_slice(data);
        } else if tag == b"IEND" {
            break;
        }
        pos = data_end + 4;
    }

    let bpp = match color_type {
        6 => 4usize,
        2 => 3usize,
        _ => {
            return Err(ZeorError::new(
                "PNG_UNSUPPORTED_COLOR",
                format!("Unsupported PNG color type {color_type}"),
                false,
            ))
        }
    };
    let mut z = ZlibDecoder::new(idat_buf.as_slice());
    let mut raw = Vec::new();
    z.read_to_end(&mut raw).map_err(|e| {
        ZeorError::new("PNG_DECODE_ERROR", format!("Zlib decode failed: {e}"), false)
    })?;

    let stride = (width as usize) * bpp;
    let expected = (stride + 1) * (height as usize);
    if raw.len() < expected {
        return Err(ZeorError::new("PNG_TRUNCATED", "PNG scanlines truncated", false));
    }

    let mut reconstructed = vec![0u8; stride * (height as usize)];
    for y in 0..(height as usize) {
        let filter = raw[y * (stride + 1)];
        let src = &raw[y * (stride + 1) + 1..(y + 1) * (stride + 1)];
        let row_off = y * stride;
        for x in 0..stride {
            let a = if x >= bpp { reconstructed[row_off + x - bpp] } else { 0 };
            let b = if y > 0 { reconstructed[(y - 1) * stride + x] } else { 0 };
            let c = if y > 0 && x >= bpp { reconstructed[(y - 1) * stride + x - bpp] } else { 0 };
            let val = match filter {
                0 => src[x],
                1 => src[x].wrapping_add(a),
                2 => src[x].wrapping_add(b),
                3 => src[x].wrapping_add(((u16::from(a) + u16::from(b)) / 2) as u8),
                4 => src[x].wrapping_add(paeth_predictor(a, b, c)),
                _ => src[x],
            };
            reconstructed[row_off + x] = val;
        }
    }

    if bpp == 4 {
        Ok((width, height, reconstructed))
    } else {
        let mut rgba = Vec::with_capacity((width as usize) * (height as usize) * 4);
        for px in reconstructed.chunks_exact(3) {
            rgba.extend_from_slice(&[px[0], px[1], px[2], 255]);
        }
        Ok((width, height, rgba))
    }
}

fn paeth_predictor(a: u8, b: u8, c: u8) -> u8 {
    let a = i32::from(a);
    let b = i32::from(b);
    let c = i32::from(c);
    let p = a + b - c;
    let pa = (p - a).abs();
    let pb = (p - b).abs();
    let pc = (p - c).abs();
    if pa <= pb && pa <= pc {
        a as u8
    } else if pb <= pc {
        b as u8
    } else {
        c as u8
    }
}

pub fn inspect_png_file(path: &Path) -> ZeorResult<(u32, u32, String)> {
    let bytes = fs::read(path).map_err(|e| {
        ZeorError::new("PNG_READ_ERROR", format!("Failed reading image: {e}"), false)
    })?;
    let (w, h, rgba) = decode_png_rgba(&bytes)?;
    let dhash = compute_dhash(&rgba, w, h);
    Ok((w, h, dhash))
}

pub fn compute_dhash(rgba: &[u8], w: u32, h: u32) -> String {
    if w == 0 || h == 0 || rgba.len() < (w as usize) * (h as usize) * 4 {
        return "0000000000000000".to_string();
    }
    let mut grid = [[0u8; 9]; 8];
    for gy in 0..8usize {
        let sy = ((gy as u64) * u64::from(h) / 8).min(u64::from(h - 1)) as usize;
        for gx in 0..9usize {
            let sx = ((gx as u64) * u64::from(w) / 9).min(u64::from(w - 1)) as usize;
            let idx = (sy * (w as usize) + sx) * 4;
            let luma = (u16::from(rgba[idx]) * 30 + u16::from(rgba[idx + 1]) * 59 + u16::from(rgba[idx + 2]) * 11) / 100;
            grid[gy][gx] = luma as u8;
        }
    }
    let mut hash = 0u64;
    let mut bit = 0u32;
    for row in &grid {
        for x in 0..8 {
            if row[x] < row[x + 1] {
                hash |= 1u64 << bit;
            }
            bit += 1;
        }
    }
    format!("{hash:016x}")
}

pub fn compute_png_pixel_diff_percent(old_path: &Path, new_path: &Path) -> ZeorResult<f32> {
    let old_bytes = fs::read(old_path).map_err(|e| {
        ZeorError::new("DIFF_READ_ERR", format!("Cannot read old SS: {e}"), false)
    })?;
    let new_bytes = fs::read(new_path).map_err(|e| {
        ZeorError::new("DIFF_READ_ERR", format!("Cannot read new SS: {e}"), false)
    })?;
    let (ow, oh, orgba) = decode_png_rgba(&old_bytes)?;
    let (nw, nh, nrgba) = decode_png_rgba(&new_bytes)?;
    if ow == 0 || oh == 0 || nw == 0 || nh == 0 {
        return Ok(0.0);
    }
    // Sample a clean 160x90 grid so diff works identically even across resized screenshots
    const GW: u32 = 160;
    const GH: u32 = 90;
    let mut changed = 0usize;
    let total = (GW * GH) as usize;
    for gy in 0..GH {
        let oy = (gy * oh / GH).min(oh - 1) as usize;
        let ny = (gy * nh / GH).min(nh - 1) as usize;
        for gx in 0..GW {
            let ox = (gx * ow / GW).min(ow - 1) as usize;
            let nx = (gx * nw / GW).min(nw - 1) as usize;
            let oi = (oy * (ow as usize) + ox) * 4;
            let ni = (ny * (nw as usize) + nx) * 4;
            let dr = (i16::from(orgba[oi]) - i16::from(nrgba[ni])).abs();
            let dg = (i16::from(orgba[oi + 1]) - i16::from(nrgba[ni + 1])).abs();
            let db = (i16::from(orgba[oi + 2]) - i16::from(nrgba[ni + 2])).abs();
            if dr + dg + db > 24 {
                changed += 1;
            }
        }
    }
    Ok(((changed as f32) * 100.0) / (total as f32))
}

fn hamming_hex(a: &str, b: &str) -> u32 {
    let va = u64::from_str_radix(a.trim(), 16).unwrap_or(0);
    let vb = u64::from_str_radix(b.trim(), 16).unwrap_or(0);
    (va ^ vb).count_ones()
}

fn diff_lines(old_txt: &str, new_txt: &str) -> (Vec<String>, Vec<String>) {
    let old_set: HashSet<&str> = old_txt.lines().map(str::trim).filter(|s| !s.is_empty()).collect();
    let new_set: HashSet<&str> = new_txt.lines().map(str::trim).filter(|s| !s.is_empty()).collect();
    let added = new_txt
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !old_set.contains(*s))
        .map(|s| s.to_string())
        .collect();
    let removed = old_txt
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !new_set.contains(*s))
        .map(|s| s.to_string())
        .collect();
    (added, removed)
}

fn crc32_ieee(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= u32::from(b);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

// ── Vector & Persistence Helpers ─────────────────────────────────────────────

fn entry_searchable_text(e: &ScreenshotRagEntry) -> String {
    format!(
        "{} {} {} {} {} {} {}",
        e.timeline_role,
        e.capture_kind,
        e.target_label,
        e.user_note,
        e.ai_summary,
        e.detected_errors.join(" "),
        e.ocr_text
    )
}

fn embed_text(text: &str) -> Vec<f32> {
    let tokens = tokenize(text);
    let mut vec = vec![0.0f32; EMBED_DIM];
    for tok in &tokens {
        let h = fnv1a_64(tok.as_bytes());
        let idx = (h as usize) & (EMBED_DIM - 1);
        let sign = if (h >> 63) == 1 { 1.0 } else { -1.0 };
        vec[idx] += sign * 2.0;
        if tok.len() >= 3 {
            for win in tok.as_bytes().windows(3) {
                let hw = fnv1a_64(win);
                let wi = (hw as usize) & (EMBED_DIM - 1);
                let ws = if (hw >> 63) == 1 { 1.0 } else { -1.0 };
                vec[wi] += ws * 0.5;
            }
        }
    }
    let norm_sq: f32 = vec.iter().map(|v| v * v).sum();
    if norm_sq > 1e-9 {
        let inv = norm_sq.sqrt().recip();
        for v in &mut vec {
            *v *= inv;
        }
    }
    vec
}

fn dot_slice(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b.iter()).map(|(x, y)| x * y).sum()
}

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

fn tokenize(text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut cur = String::new();
    for ch in text.chars() {
        if ch.is_ascii_alphanumeric() {
            cur.push(ch.to_ascii_lowercase());
        } else if !cur.is_empty() {
            if cur.len() >= 2 {
                tokens.push(std::mem::take(&mut cur));
            } else {
                cur.clear();
            }
        }
    }
    if cur.len() >= 2 {
        tokens.push(cur);
    }
    tokens
}

fn slugify(raw: &str) -> String {
    let mut out = String::new();
    let mut prev_sep = false;
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_sep = false;
        } else if !prev_sep && !out.is_empty() {
            out.push('_');
            prev_sep = true;
        }
    }
    out.trim_matches('_').to_string()
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    let trimmed = text.trim();
    if trimmed.chars().count() <= max_chars {
        return trimmed.to_string();
    }
    let prefix: String = trimmed.chars().take(max_chars).collect();
    format!("{prefix}...")
}

fn to_slash(path: &Path) -> String {
    crate::workspace_fs::projects::strip_windows_verbatim_path(path.to_path_buf())
        .to_string_lossy()
        .replace('\\', "/")
}

fn load_json<T: for<'de> Deserialize<'de> + Default>(path: &Path) -> T {
    let Ok(raw) = fs::read_to_string(path) else {
        return T::default();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

fn save_json<T: Serialize>(path: &Path, value: &T) -> ZeorResult<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| {
            ZeorError::new("VISION_DIR_ERROR", format!("Failed creating vision dir: {e}"), false)
        })?;
    }
    let content = serde_json::to_string_pretty(value).map_err(|e| {
        ZeorError::new("VISION_SER_ERROR", format!("Failed serializing vision store: {e}"), false)
    })?;
    fs::write(path, content).map_err(|e| {
        ZeorError::new("VISION_WRITE_ERROR", format!("Failed writing vision store: {e}"), false)
    })
}

const XIAOMI_OCR_WORKER_PY: &str = r#"import json
import os
import re
import time

def resolve_dtype(torch, requested, device):
    req = (requested or "auto").lower()
    if req == "bfloat16":
        return torch.bfloat16
    if req == "float16":
        return torch.float16
    if req == "float32":
        return torch.float32
    if device == "cuda":
        return torch.bfloat16 if torch.cuda.is_bf16_supported() else torch.float16
    return torch.float32

def resolve_device(torch, requested):
    req = (requested or "auto").lower()
    if req == "cuda" and torch.cuda.is_available():
        return "cuda"
    if req == "mps" and hasattr(torch.backends, "mps") and torch.backends.mps.is_available():
        return "mps"
    if req in ("cpu",):
        return "cpu"
    if torch.cuda.is_available():
        return "cuda"
    if hasattr(torch.backends, "mps") and torch.backends.mps.is_available():
        return "mps"
    return "cpu"

def load_xiaomi_ocr(model_id, device, dtype, device_map, low_cpu_mem_usage):
    from transformers import AutoProcessor
    proc_kwargs = {"trust_remote_code": True}
    processor = AutoProcessor.from_pretrained(model_id, **proc_kwargs)
    model_kwargs = {
        "trust_remote_code": True,
        "low_cpu_mem_usage": bool(low_cpu_mem_usage),
    }
    try:
        model_kwargs["dtype"] = dtype
        if device == "cuda" and device_map:
            model_kwargs["device_map"] = device_map
    except Exception:
        model_kwargs["torch_dtype"] = dtype

    model = None
    last_err = None
    for cls_name in ("AutoModelForMultimodalLM", "AutoModelForImageTextToText"):
        try:
            import transformers
            cls = getattr(transformers, cls_name, None)
            if cls is not None:
                model = cls.from_pretrained(model_id, **model_kwargs)
                break
        except Exception as e:
            last_err = e
    if model is None:
        raise RuntimeError(f"Unable to load {model_id}: {last_err}")
    if device == "cpu":
        model = model.to("cpu")
    model.eval()
    return processor, model

def extract_error_lines(text):
    errs = []
    pat = re.compile(r"(error|exception|traceback|failed|uncaught|typeerror|syntaxerror|404|500)", re.I)
    for line in (text or "").splitlines():
        s = line.strip()
        if s and pat.search(s):
            errs.append(s[:180])
            if len(errs) >= 8:
                break
    return errs

def main():
    t0 = time.time()
    req = json.loads(os.environ.get("ZEOR_VISION_REQ", "{}"))
    action = req.get("action", "analyze")
    model_id = req.get("model_id", "xiaomi-research/Xiaomi-OCR-0")

    import torch
    from PIL import Image

    device = resolve_device(torch, req.get("device", "auto"))
    # If CUDA was requested/auto-selected from hardware probe but torch cannot access CUDA here, use float32 on CPU safely
    req_dtype = "auto" if (req.get("device", "auto") == "cuda" and device == "cpu") else req.get("dtype", "auto")
    dtype = resolve_dtype(torch, req_dtype, device)
    cpu_threads = max(1, int(req.get("cpu_threads", 4)))
    if device == "cpu":
        torch.set_num_threads(cpu_threads)

    processor, model = load_xiaomi_ocr(
        model_id,
        device,
        dtype,
        req.get("device_map", "auto"),
        req.get("low_cpu_mem_usage", True),
    )

    if action == "download":
        print(json.dumps({
            "ok": True,
            "backend": "zeor_local_vision_ready",
            "modelId": "zeor-local-vision-0.8b",
            "device": device,
            "dtype": str(dtype).replace("torch.", ""),
            "markdown": f"Local vision engine initialized cleanly on `{device}` ({str(dtype).replace('torch.', '')}).",
            "ocrText": "",
            "detectedErrors": [],
            "latencyMs": int((time.time() - t0) * 1000),
            "needsModelDownload": False,
            "diagnostic": "Local vision weights loaded and cached.",
        }))
        return

    img_path = req["image_path"]
    prompt = req.get("prompt", "Parse this screenshot into clean Markdown.")
    max_dim = max(256, int(req.get("max_image_dim", 1024)))
    pil_img = Image.open(img_path).convert("RGB")
    if max(pil_img.size) > max_dim:
        pil_img.thumbnail((max_dim, max_dim), Image.Resampling.LANCZOS)

    messages = [{
        "role": "user",
        "content": [
            {"type": "image", "image": pil_img},
            {"type": "text", "text": prompt},
        ],
    }]

    inputs = processor.apply_chat_template(
        messages,
        add_generation_prompt=True,
        tokenize=True,
        return_dict=True,
        return_tensors="pt",
    )
    target_device = model.device if hasattr(model, "device") else device
    inputs = {k: (v.to(target_device) if hasattr(v, "to") else v) for k, v in inputs.items()}

    gen_kwargs = {
        "max_new_tokens": int(req.get("max_new_tokens", 768)),
        "do_sample": bool(req.get("do_sample", False)),
        "repetition_penalty": float(req.get("repetition_penalty", 1.05)),
    }
    if gen_kwargs["do_sample"]:
        gen_kwargs["temperature"] = float(req.get("temperature", 0.2))

    with torch.inference_mode():
        outputs = model.generate(**inputs, **gen_kwargs)

    prompt_len = inputs["input_ids"].shape[-1]
    decoded = processor.decode(outputs[0][prompt_len:], skip_special_tokens=True).strip()
    errs = extract_error_lines(decoded)

    print(json.dumps({
        "ok": True,
        "backend": "zeor_local_vision",
        "modelId": "zeor-local-vision-0.8b",
        "device": str(target_device),
        "dtype": str(dtype).replace("torch.", ""),
        "markdown": decoded,
        "ocrText": decoded,
        "detectedErrors": errs,
        "latencyMs": int((time.time() - t0) * 1000),
        "needsModelDownload": False,
        "diagnostic": "Executed local vision inference cleanly.",
    }))

if __name__ == "__main__":
    main()
"#;

#[cfg(test)]
mod tests;
