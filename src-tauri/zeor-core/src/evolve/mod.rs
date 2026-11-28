use crate::ai_providers::adapters::ToolDefinition;
use crate::error::{ZeorError, ZeorResult};
use crate::mcp::AgentPluginRecord;
use crate::skills::{InstalledDiskSkill, SkillManager};
use chrono::Utc;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

const EMBED_DIM: usize = 256;
const MAX_SKILL_VECTOR_BYTES: usize = 950;
const MAX_TOOL_VECTOR_BYTES: usize = 550;
const MAX_HARNESS_VECTOR_BYTES: usize = 450;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillVectorEntry {
    pub id: String,
    pub name: String,
    pub description: String,
    pub instructions: String,
    #[serde(default)]
    pub path_globs: Vec<String>,
    pub origin: String,
    #[serde(default)]
    pub disk_path: Option<String>,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub usage_count: u32,
    #[serde(default)]
    pub success_count: u32,
    #[serde(default)]
    pub failure_count: u32,
    #[serde(default)]
    pub embedding: Vec<f32>,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolVectorEntry {
    pub id: String,
    pub name: String,
    pub description: String,
    pub parameters: Value,
    #[serde(default)]
    pub is_custom: bool,
    #[serde(default)]
    pub runner_lang: String,
    #[serde(default)]
    pub script_body: String,
    #[serde(default)]
    pub usage_count: u32,
    #[serde(default)]
    pub success_count: u32,
    #[serde(default)]
    pub failure_count: u32,
    #[serde(default)]
    pub avg_latency_ms: u64,
    #[serde(default)]
    pub last_hint: String,
    #[serde(default)]
    pub embedding: Vec<f32>,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HarnessPatternEntry {
    pub id: String,
    pub kind: String,
    pub summary: String,
    #[serde(default = "default_one")]
    pub evidence_count: u32,
    #[serde(default = "default_confidence")]
    pub confidence: f32,
    #[serde(default)]
    pub embedding: Vec<f32>,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct SkillVectorStore {
    entries: Vec<SkillVectorEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct ToolVectorStore {
    entries: Vec<ToolVectorEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct HarnessVectorStore {
    entries: Vec<HarnessPatternEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EvolveSnapshot {
    pub evolve_dir: String,
    pub skill_vector_path: String,
    pub tool_vector_path: String,
    pub harness_vector_path: String,
    pub skills: Vec<SkillVectorEntry>,
    pub custom_tools: Vec<ToolVectorEntry>,
    pub tracked_tools: Vec<ToolVectorEntry>,
    pub harness_patterns: Vec<HarnessPatternEntry>,
}

#[derive(Debug, Clone, Default)]
pub struct TurnEvolutionReport {
    pub evolved_skill_name: Option<String>,
    pub learned_patterns: usize,
}

fn default_true() -> bool {
    true
}

fn default_one() -> u32 {
    1
}

fn default_confidence() -> f32 {
    0.72
}

pub struct EvolveEngine {
    evolve_dir: PathBuf,
    custom_tools_dir: PathBuf,
    skills_path: PathBuf,
    tools_path: PathBuf,
    harness_path: PathBuf,
    skills: Mutex<SkillVectorStore>,
    tools: Mutex<ToolVectorStore>,
    harness: Mutex<HarnessVectorStore>,
}

impl EvolveEngine {
    /// Creates an evolution engine storing separated Skill, Tool, and Harness vectors under `<config_dir>/evolve/`.
    pub fn new(config_dir: &Path) -> Self {
        let evolve_dir = config_dir.join("evolve");
        let custom_tools_dir = evolve_dir.join("custom_tools");
        let _ = fs::create_dir_all(&custom_tools_dir);

        let skills_path = evolve_dir.join("skills_vector.json");
        let tools_path = evolve_dir.join("tools_vector.json");
        let harness_path = evolve_dir.join("harness_vector.json");

        let mut skills: SkillVectorStore = load_json(&skills_path);
        for entry in &mut skills.entries {
            if entry.embedding.len() != EMBED_DIM {
                let txt = format!("{} {} {} {}", entry.name, entry.description, entry.path_globs.join(" "), entry.instructions);
                entry.embedding = embed_text(&txt);
            }
        }

        let mut tools: ToolVectorStore = load_json(&tools_path);
        for entry in &mut tools.entries {
            if entry.embedding.len() != EMBED_DIM {
                let txt = format!("{} {} {}", entry.name, entry.description, entry.last_hint);
                entry.embedding = embed_text(&txt);
            }
        }

        let mut harness: HarnessVectorStore = load_json(&harness_path);
        for entry in &mut harness.entries {
            if entry.embedding.len() != EMBED_DIM {
                let txt = format!("{} {}", entry.kind, entry.summary);
                entry.embedding = embed_text(&txt);
            }
        }

        Self {
            evolve_dir,
            custom_tools_dir,
            skills_path,
            tools_path,
            harness_path,
            skills: Mutex::new(skills),
            tools: Mutex::new(tools),
            harness: Mutex::new(harness),
        }
    }

    pub fn evolve_dir(&self) -> &Path {
        &self.evolve_dir
    }

    /// Synchronizes workspace/global disk skills and enabled marketplace plugins into the separated Skill Vector.
    pub fn sync_skills_from_disk_and_plugins(
        &self,
        disk_skills: &[InstalledDiskSkill],
        plugins: &[AgentPluginRecord],
    ) {
        let now = Utc::now().timestamp();
        let mut store = self.skills.lock();

        let disk_paths: HashSet<String> = disk_skills.iter().map(|s| s.path.clone()).collect();
        store.entries.retain(|entry| {
            if entry.origin == "disk" {
                entry
                    .disk_path
                    .as_ref()
                    .map(|p| disk_paths.contains(p))
                    .unwrap_or(false)
            } else {
                true
            }
        });

        for disk in disk_skills {
            let globs = extract_path_globs(&disk.body);
            let instructions = truncate_chars(disk.body.trim(), 2_200);
            let embed_src = format!("{} {} {} {}", disk.name, disk.description, globs.join(" "), instructions);
            if let Some(existing) = store.entries.iter_mut().find(|e| {
                e.disk_path.as_deref() == Some(disk.path.as_str())
                    || (e.origin == "ai_evolved" && slugify(&e.name) == slugify(&disk.name))
            }) {
                existing.name = disk.name.clone();
                if !disk.description.is_empty() {
                    existing.description = disk.description.clone();
                }
                if !instructions.is_empty() {
                    existing.instructions = instructions;
                }
                if !globs.is_empty() {
                    existing.path_globs = globs;
                }
                existing.disk_path = Some(disk.path.clone());
                existing.enabled = disk.enabled;
                existing.embedding = embed_text(&embed_src);
                existing.updated_at = now;
            } else {
                let id = format!("skill_{}", slugify(&disk.name));
                let origin = if disk.id.starts_with("evolved-") || slugify(&disk.name).starts_with("evolved_") {
                    "ai_evolved".to_string()
                } else {
                    "disk".to_string()
                };
                store.entries.push(SkillVectorEntry {
                    id,
                    name: disk.name.clone(),
                    description: disk.description.clone(),
                    instructions,
                    path_globs: globs,
                    origin,
                    disk_path: Some(disk.path.clone()),
                    enabled: disk.enabled,
                    usage_count: 0,
                    success_count: 0,
                    failure_count: 0,
                    embedding: embed_text(&embed_src),
                    updated_at: now,
                });
            }
        }

        let enabled_store_ids: HashSet<String> = plugins
            .iter()
            .filter(|p| p.enabled)
            .map(|p| format!("store_{}", slugify(&p.id)))
            .collect();
        store
            .entries
            .retain(|entry| entry.origin != "store" || enabled_store_ids.contains(&entry.id));

        for plugin in plugins.iter().filter(|p| p.enabled) {
            let id = format!("store_{}", slugify(&plugin.id));
            let embed_src = format!("{} {} {}", plugin.name, plugin.description, plugin.instructions);
            if let Some(existing) = store.entries.iter_mut().find(|e| e.id == id) {
                existing.name = plugin.name.clone();
                existing.description = plugin.description.clone();
                existing.instructions = truncate_chars(&plugin.instructions, 1_800);
                existing.enabled = true;
                existing.embedding = embed_text(&embed_src);
                existing.updated_at = now;
            } else {
                store.entries.push(SkillVectorEntry {
                    id,
                    name: plugin.name.clone(),
                    description: plugin.description.clone(),
                    instructions: truncate_chars(&plugin.instructions, 1_800),
                    path_globs: Vec::new(),
                    origin: "store".to_string(),
                    disk_path: None,
                    enabled: true,
                    usage_count: 0,
                    success_count: 0,
                    failure_count: 0,
                    embedding: embed_text(&embed_src),
                    updated_at: now,
                });
            }
        }

        let _ = save_json(&self.skills_path, &*store);
    }

    /// Ensures built-in and MCP tools are registered in the Tool Memory Vector for usage/latency learning.
    pub fn seed_tools(&self, defs: &[ToolDefinition]) {
        let now = Utc::now().timestamp();
        let mut store = self.tools.lock();
        let mut changed = false;
        for def in defs {
            if def.name.starts_with("custom__") {
                continue;
            }
            if !store.entries.iter().any(|t| t.name == def.name) {
                let embed_src = format!("{} {}", def.name, def.description);
                store.entries.push(ToolVectorEntry {
                    id: def.name.clone(),
                    name: def.name.clone(),
                    description: def.description.clone(),
                    parameters: def.parameters.clone(),
                    is_custom: false,
                    runner_lang: String::new(),
                    script_body: String::new(),
                    usage_count: 0,
                    success_count: 0,
                    failure_count: 0,
                    avg_latency_ms: 0,
                    last_hint: String::new(),
                    embedding: embed_text(&embed_src),
                    updated_at: now,
                });
                changed = true;
            }
        }
        if changed {
            let _ = save_json(&self.tools_path, &*store);
        }
    }

    pub fn search_skills(
        &self,
        query: &str,
        active_file: Option<&str>,
        limit: usize,
    ) -> Vec<SkillVectorEntry> {
        let store = self.skills.lock();
        let enabled: Vec<&SkillVectorEntry> = store.entries.iter().filter(|s| s.enabled).collect();
        let ranked = rank_entries_hybrid(
            &enabled,
            query,
            limit,
            |s| {
                let glob_bonus = active_file
                    .map(|f| path_glob_bonus(f, &s.path_globs))
                    .unwrap_or(0.0);
                SearchView {
                    searchable: format!("{} {} {} {}", s.name, s.description, s.path_globs.join(" "), s.instructions),
                    embedding: &s.embedding,
                    success_count: s.success_count,
                    failure_count: s.failure_count,
                    updated_at: s.updated_at,
                    extra_boost: glob_bonus + if s.origin == "ai_evolved" { 0.08 } else { 0.0 },
                }
            },
        );
        ranked.into_iter().map(|(_, entry)| (*entry).clone()).collect()
    }

    pub fn upsert_skill(
        &self,
        workspace_root: Option<&Path>,
        skills_mgr: Option<&SkillManager>,
        name: &str,
        description: &str,
        instructions: &str,
        path_globs: Vec<String>,
        origin: &str,
        persist_to_disk: bool,
    ) -> ZeorResult<SkillVectorEntry> {
        let clean_name = name.trim();
        let clean_desc = description.trim();
        let clean_inst = instructions.trim();
        if clean_name.is_empty() || clean_inst.is_empty() {
            return Err(ZeorError::new(
                "INVALID_SKILL_ARGS",
                "Skill name and instructions cannot be empty",
                false,
            ));
        }

        let mut disk_path: Option<String> = None;
        if persist_to_disk {
            if let (Some(root), Some(mgr)) = (workspace_root, skills_mgr) {
                let mut body = clean_inst.to_string();
                if !path_globs.is_empty() && !body.contains("paths:") {
                    body = format!("Applies to paths: `{}`\n\n{}", path_globs.join("`, `"), body);
                }
                let saved = mgr.save_workspace_skill(root, clean_name, clean_desc, &body)?;
                disk_path = Some(saved.path);
            }
        }

        let now = Utc::now().timestamp();
        let slug = slugify(clean_name);
        let id = format!("skill_{slug}");
        let embed_src = format!("{clean_name} {clean_desc} {} {clean_inst}", path_globs.join(" "));

        let mut store = self.skills.lock();
        if let Some(existing) = store
            .entries
            .iter_mut()
            .find(|s| s.id == id || slugify(&s.name) == slug)
        {
            existing.name = clean_name.to_string();
            existing.description = clean_desc.to_string();
            existing.instructions = truncate_chars(clean_inst, 2_200);
            if !path_globs.is_empty() {
                existing.path_globs = path_globs;
            }
            if disk_path.is_some() {
                existing.disk_path = disk_path;
            }
            existing.origin = origin.to_string();
            existing.enabled = true;
            existing.embedding = embed_text(&embed_src);
            existing.updated_at = now;
            let out = existing.clone();
            save_json(&self.skills_path, &*store)?;
            return Ok(out);
        }

        let entry = SkillVectorEntry {
            id,
            name: clean_name.to_string(),
            description: clean_desc.to_string(),
            instructions: truncate_chars(clean_inst, 2_200),
            path_globs,
            origin: origin.to_string(),
            disk_path,
            enabled: true,
            usage_count: 1,
            success_count: 1,
            failure_count: 0,
            embedding: embed_text(&embed_src),
            updated_at: now,
        };
        store.entries.push(entry.clone());
        save_json(&self.skills_path, &*store)?;
        Ok(entry)
    }

    pub fn toggle_skill(
        &self,
        id_or_name: &str,
        enabled: bool,
        workspace_root: Option<&Path>,
        skills_mgr: Option<&SkillManager>,
    ) -> ZeorResult<EvolveSnapshot> {
        let target_slug = slugify(id_or_name);
        let disk_path_opt = {
            let mut store = self.skills.lock();
            let entry = store
                .entries
                .iter_mut()
                .find(|s| s.id == id_or_name || s.name.eq_ignore_ascii_case(id_or_name) || slugify(&s.name) == target_slug)
                .ok_or_else(|| ZeorError::new("SKILL_NOT_FOUND", format!("Skill '{id_or_name}' not found in Skill Memory Vector"), false))?;
            entry.enabled = enabled;
            entry.updated_at = Utc::now().timestamp();
            let dp = entry.disk_path.clone();
            save_json(&self.skills_path, &*store)?;
            dp
        };

        if let (Some(dp), Some(mgr)) = (disk_path_opt, skills_mgr) {
            let _ = mgr.toggle_disk_skill(workspace_root, &dp, enabled);
        }
        Ok(self.snapshot())
    }

    pub fn delete_skill(
        &self,
        id_or_name: &str,
        workspace_root: Option<&Path>,
        skills_mgr: Option<&SkillManager>,
    ) -> ZeorResult<EvolveSnapshot> {
        let target_slug = slugify(id_or_name);
        let disk_path_opt = {
            let mut store = self.skills.lock();
            let idx = store
                .entries
                .iter()
                .position(|s| s.id == id_or_name || s.name.eq_ignore_ascii_case(id_or_name) || slugify(&s.name) == target_slug)
                .ok_or_else(|| ZeorError::new("SKILL_NOT_FOUND", format!("Skill '{id_or_name}' not found in Skill Memory Vector"), false))?;
            let removed = store.entries.remove(idx);
            save_json(&self.skills_path, &*store)?;
            removed.disk_path
        };

        if let (Some(dp), Some(mgr)) = (disk_path_opt, skills_mgr) {
            let _ = mgr.delete_disk_skill(workspace_root, &dp);
        }
        Ok(self.snapshot())
    }

    /// Creates or evolves an AI-forged reusable custom tool (`custom__<slug>`) backed by PowerShell or Python.
    pub fn upsert_custom_tool(
        &self,
        name: &str,
        description: &str,
        parameters: Value,
        runner_lang: &str,
        script_body: &str,
    ) -> ZeorResult<ToolVectorEntry> {
        let raw_slug = name.strip_prefix("custom__").unwrap_or(name);
        let slug = slugify(raw_slug);
        if slug.is_empty() {
            return Err(ZeorError::new("INVALID_TOOL_NAME", "Custom tool name cannot be empty", false));
        }
        let lang = match runner_lang.trim().to_ascii_lowercase().as_str() {
            "python" | "py" => "python",
            "powershell" | "ps1" | "pwsh" | "" => "powershell",
            other => {
                return Err(ZeorError::new(
                    "INVALID_TOOL_LANG",
                    format!("Unsupported custom tool runner '{other}'. Use 'powershell' or 'python'."),
                    false,
                ))
            }
        };
        let clean_body = script_body.trim();
        if clean_body.is_empty() {
            return Err(ZeorError::new("INVALID_TOOL_SCRIPT", "script_body cannot be empty", false));
        }
        let clean_desc = if description.trim().is_empty() {
            format!("Custom evolved {lang} tool for {slug}")
        } else {
            description.trim().to_string()
        };
        let schema = if parameters.is_object() {
            parameters
        } else {
            json!({
                "type": "object",
                "properties": {
                    "input": { "type": "string", "description": "JSON or string payload passed as ZEOR_TOOL_ARGS" }
                }
            })
        };

        let ext = if lang == "python" { "py" } else { "ps1" };
        let script_file = self.custom_tools_dir.join(format!("{slug}.{ext}"));
        fs::write(&script_file, clean_body).map_err(|e| {
            ZeorError::new("TOOL_WRITE_ERROR", format!("Failed writing custom tool script: {e}"), false)
        })?;

        let full_name = format!("custom__{slug}");
        let now = Utc::now().timestamp();
        let embed_src = format!("{full_name} {clean_desc} {lang} {}", truncate_chars(clean_body, 300));

        let mut store = self.tools.lock();
        if let Some(existing) = store.entries.iter_mut().find(|t| t.name == full_name) {
            existing.description = clean_desc;
            existing.parameters = schema;
            existing.is_custom = true;
            existing.runner_lang = lang.to_string();
            existing.script_body = clean_body.to_string();
            existing.embedding = embed_text(&embed_src);
            existing.updated_at = now;
            let out = existing.clone();
            save_json(&self.tools_path, &*store)?;
            return Ok(out);
        }

        let entry = ToolVectorEntry {
            id: full_name.clone(),
            name: full_name,
            description: clean_desc,
            parameters: schema,
            is_custom: true,
            runner_lang: lang.to_string(),
            script_body: clean_body.to_string(),
            usage_count: 0,
            success_count: 0,
            failure_count: 0,
            avg_latency_ms: 0,
            last_hint: format!("Script materialized at {}", script_file.display()),
            embedding: embed_text(&embed_src),
            updated_at: now,
        };
        store.entries.push(entry.clone());
        save_json(&self.tools_path, &*store)?;
        Ok(entry)
    }

    pub fn delete_custom_tool(&self, name: &str) -> ZeorResult<EvolveSnapshot> {
        let normalized = if name.starts_with("custom__") {
            name.to_string()
        } else {
            format!("custom__{}", slugify(name))
        };
        let slug = normalized.strip_prefix("custom__").unwrap_or(&normalized).to_string();
        {
            let mut store = self.tools.lock();
            let before = store.entries.len();
            store.entries.retain(|t| !(t.is_custom && (t.name == normalized || t.id == name)));
            if store.entries.len() == before {
                return Err(ZeorError::new(
                    "CUSTOM_TOOL_NOT_FOUND",
                    format!("Custom tool '{name}' not found"),
                    false,
                ));
            }
            save_json(&self.tools_path, &*store)?;
        }
        for ext in ["ps1", "py"] {
            let p = self.custom_tools_dir.join(format!("{slug}.{ext}"));
            if p.exists() {
                let _ = fs::remove_file(p);
            }
        }
        Ok(self.snapshot())
    }

    pub fn get_custom_tool(&self, name: &str) -> Option<ToolVectorEntry> {
        let store = self.tools.lock();
        store
            .entries
            .iter()
            .find(|t| t.is_custom && t.name == name)
            .cloned()
    }

    pub fn search_tools(&self, query: &str, limit: usize) -> Vec<ToolVectorEntry> {
        let store = self.tools.lock();
        let all: Vec<&ToolVectorEntry> = store.entries.iter().collect();
        let ranked = rank_entries_hybrid(&all, query, limit, |t| SearchView {
            searchable: format!("{} {} {} {}", t.name, t.description, t.runner_lang, t.last_hint),
            embedding: &t.embedding,
            success_count: t.success_count,
            failure_count: t.failure_count,
            updated_at: t.updated_at,
            extra_boost: if t.is_custom { 0.12 } else { 0.0 },
        });
        ranked.into_iter().map(|(_, t)| (*t).clone()).collect()
    }

    /// Selects top relevant custom tool definitions so context never fills with unused schemas.
    pub fn select_relevant_custom_tool_defs(&self, query: &str, limit: usize) -> Vec<ToolDefinition> {
        let store = self.tools.lock();
        let custom: Vec<&ToolVectorEntry> = store.entries.iter().filter(|t| t.is_custom).collect();
        if custom.is_empty() {
            return Vec::new();
        }
        if custom.len() <= limit {
            return custom
                .into_iter()
                .map(|t| ToolDefinition {
                    name: t.name.clone(),
                    description: format!("[Custom Evolved {} Tool] {}", t.runner_lang, t.description),
                    parameters: t.parameters.clone(),
                })
                .collect();
        }
        let ranked = rank_entries_hybrid(&custom, query, limit, |t| SearchView {
            searchable: format!("{} {} {}", t.name, t.description, t.last_hint),
            embedding: &t.embedding,
            success_count: t.success_count,
            failure_count: t.failure_count,
            updated_at: t.updated_at,
            extra_boost: 0.05,
        });
        ranked
            .into_iter()
            .map(|(_, t)| ToolDefinition {
                name: t.name.clone(),
                description: format!("[Custom Evolved {} Tool] {}", t.runner_lang, t.description),
                parameters: t.parameters.clone(),
            })
            .collect()
    }

    pub fn record_tool_outcome(
        &self,
        tool_name: &str,
        description: Option<&str>,
        success: bool,
        latency_ms: u64,
        hint: &str,
    ) {
        let now = Utc::now().timestamp();
        let mut store = self.tools.lock();
        if let Some(entry) = store.entries.iter_mut().find(|t| t.name == tool_name) {
            entry.usage_count += 1;
            if success {
                entry.success_count += 1;
            } else {
                entry.failure_count += 1;
            }
            entry.avg_latency_ms = if entry.usage_count <= 1 {
                latency_ms
            } else {
                ((entry.avg_latency_ms * 3) + latency_ms) / 4
            };
            if !hint.trim().is_empty() {
                entry.last_hint = truncate_chars(hint.trim(), 220);
            }
            entry.updated_at = now;
        } else {
            let desc = description.unwrap_or("Runtime tool").to_string();
            let embed_src = format!("{tool_name} {desc} {hint}");
            store.entries.push(ToolVectorEntry {
                id: tool_name.to_string(),
                name: tool_name.to_string(),
                description: desc,
                parameters: json!({ "type": "object", "properties": {} }),
                is_custom: tool_name.starts_with("custom__"),
                runner_lang: String::new(),
                script_body: String::new(),
                usage_count: 1,
                success_count: if success { 1 } else { 0 },
                failure_count: if success { 0 } else { 1 },
                avg_latency_ms: latency_ms,
                last_hint: truncate_chars(hint.trim(), 220),
                embedding: embed_text(&embed_src),
                updated_at: now,
            });
        }
        let _ = save_json(&self.tools_path, &*store);
    }

    pub fn upsert_harness_pattern(&self, kind: &str, summary: &str) {
        let clean_kind = kind.trim();
        let clean_summary = truncate_chars(summary.trim(), 280);
        if clean_kind.is_empty() || clean_summary.is_empty() {
            return;
        }
        let id = format!("pat_{}_{}", slugify(clean_kind), slugify(&clean_summary).chars().take(28).collect::<String>());
        let now = Utc::now().timestamp();
        let mut store = self.harness.lock();
        if let Some(existing) = store.entries.iter_mut().find(|p| p.id == id || p.summary.eq_ignore_ascii_case(&clean_summary)) {
            existing.evidence_count += 1;
            existing.confidence = (existing.confidence + 0.08).min(0.99);
            existing.updated_at = now;
        } else {
            let embed_src = format!("{clean_kind} {clean_summary}");
            store.entries.push(HarnessPatternEntry {
                id,
                kind: clean_kind.to_string(),
                summary: clean_summary,
                evidence_count: 1,
                confidence: 0.72,
                embedding: embed_text(&embed_src),
                updated_at: now,
            });
            if store.entries.len() > 60 {
                store.entries.sort_by(|a, b| b.evidence_count.cmp(&a.evidence_count).then(b.updated_at.cmp(&a.updated_at)));
                store.entries.truncate(60);
            }
        }
        let _ = save_json(&self.harness_path, &*store);
    }

    pub fn delete_harness_pattern(&self, id: &str) -> ZeorResult<EvolveSnapshot> {
        {
            let mut store = self.harness.lock();
            let before = store.entries.len();
            store.entries.retain(|p| p.id != id);
            if store.entries.len() == before {
                return Err(ZeorError::new("PATTERN_NOT_FOUND", format!("Harness pattern '{id}' not found"), false));
            }
            save_json(&self.harness_path, &*store)?;
        }
        Ok(self.snapshot())
    }

    /// Resets one or all separated vector stores (`"skills"`, `"tools"`, `"harness"`, or `"all"`).
    pub fn reset_store(&self, scope: &str) -> ZeorResult<EvolveSnapshot> {
        let clean = scope.trim().to_ascii_lowercase();
        if matches!(clean.as_str(), "skills" | "all") {
            let mut s = self.skills.lock();
            s.entries.clear();
            save_json(&self.skills_path, &*s)?;
        }
        if matches!(clean.as_str(), "tools" | "all") {
            let mut t = self.tools.lock();
            t.entries.clear();
            save_json(&self.tools_path, &*t)?;
            if self.custom_tools_dir.is_dir() {
                let _ = fs::remove_dir_all(&self.custom_tools_dir);
            }
            let _ = fs::create_dir_all(&self.custom_tools_dir);
        }
        if matches!(clean.as_str(), "harness" | "all") {
            let mut h = self.harness.lock();
            h.entries.clear();
            save_json(&self.harness_path, &*h)?;
        }
        Ok(self.snapshot())
    }

    pub fn search_harness(&self, query: &str, limit: usize) -> Vec<HarnessPatternEntry> {
        let store = self.harness.lock();
        let all: Vec<&HarnessPatternEntry> = store.entries.iter().collect();
        let ranked = rank_entries_hybrid(&all, query, limit, |p| SearchView {
            searchable: format!("{} {}", p.kind, p.summary),
            embedding: &p.embedding,
            success_count: p.evidence_count,
            failure_count: 0,
            updated_at: p.updated_at,
            extra_boost: p.confidence * 0.15,
        });
        ranked.into_iter().map(|(_, p)| (*p).clone()).collect()
    }

    /// Builds separated, strictly budgeted vector RAG context (< 2,000 chars total) for progressive disclosure.
    pub fn format_prompt_context(&self, query: &str, active_file: Option<&str>) -> String {
        let mut sections = Vec::new();

        // 1. Separated Skill Memory Vector (max 3 entries, capped <= 950 chars)
        let skill_hits = self.search_skills(query, active_file, 3);
        if !skill_hits.is_empty() {
            let mut block = String::from("### [1/3] Skill Memory Vector (Top Semantic Matches)\n");
            for s in skill_hits {
                let line = format!(
                    "- **{}** [origin={}, uses={}, ok={}]: {} | Guide: {}\n",
                    s.name,
                    s.origin,
                    s.usage_count,
                    s.success_count,
                    truncate_chars(&s.description, 110),
                    truncate_chars(&s.instructions.replace('\n', " "), 160)
                );
                if block.len() + line.len() <= MAX_SKILL_VECTOR_BYTES {
                    block.push_str(&line);
                }
            }
            sections.push(block.trim_end().to_string());
        }

        // 2. Separated Tool Memory Vector (custom tools & learned reliability, capped <= 550 chars)
        let tool_hits = self.search_tools(query, 5);
        let interesting_tools: Vec<ToolVectorEntry> = tool_hits
            .into_iter()
            .filter(|t| t.is_custom || t.usage_count > 0 || !t.last_hint.is_empty())
            .take(4)
            .collect();
        if !interesting_tools.is_empty() {
            let mut block = String::from("### [2/3] Tool Memory Vector (Evolved Custom Tools & Stats)\n");
            for t in interesting_tools {
                let kind = if t.is_custom {
                    format!("custom/{}", t.runner_lang)
                } else {
                    "tracked".to_string()
                };
                let hint_part = if t.last_hint.is_empty() {
                    String::new()
                } else {
                    format!(" | hint: {}", truncate_chars(&t.last_hint, 70))
                };
                let line = format!(
                    "- `{}` [{} | ok {}/{} | {}ms]: {}{}\n",
                    t.name,
                    kind,
                    t.success_count,
                    t.usage_count,
                    t.avg_latency_ms,
                    truncate_chars(&t.description, 90),
                    hint_part
                );
                if block.len() + line.len() <= MAX_TOOL_VECTOR_BYTES {
                    block.push_str(&line);
                }
            }
            sections.push(block.trim_end().to_string());
        }

        // 3. Separated Harness User Profile Vector (capped <= 450 chars)
        let harness_hits = self.search_harness(query, 4);
        if !harness_hits.is_empty() {
            let mut block = String::from("### [3/3] Harness Evolution Vector (Learned User & Workspace Patterns)\n");
            for p in harness_hits {
                let line = format!(
                    "- [{} x{}] {}\n",
                    p.kind,
                    p.evidence_count,
                    truncate_chars(&p.summary, 110)
                );
                if block.len() + line.len() <= MAX_HARNESS_VECTOR_BYTES {
                    block.push_str(&line);
                }
            }
            sections.push(block.trim_end().to_string());
        }

        let header = "## Separated Self-Evolving Vector RAG Runtime\nQuery deeper details anytime via `recall_memory(store=\"skills|tools|harness|workspace\", query=...)`, evolve skills via `manage_skills`, or forge reusable scripts via `manage_custom_tools`.";
        if sections.is_empty() {
            header.to_string()
        } else {
            format!("{header}\n\n{}", sections.join("\n\n"))
        }
    }

    pub fn recall_store(
        &self,
        store: &str,
        query: &str,
        active_file: Option<&str>,
        limit: usize,
    ) -> ZeorResult<String> {
        let cap = limit.clamp(1, 15);
        match store.trim().to_ascii_lowercase().as_str() {
            "skills" | "skill" => {
                let hits = self.search_skills(query, active_file, cap);
                if hits.is_empty() {
                    return Ok("(no matching entries in Skill Memory Vector)".to_string());
                }
                Ok(hits
                    .iter()
                    .map(|s| {
                        format!(
                            "## {} [id={}, origin={}, enabled={}, uses={}, ok={}/{}]\nGlobs: {}\nDescription: {}\nInstructions:\n{}",
                            s.name,
                            s.id,
                            s.origin,
                            s.enabled,
                            s.usage_count,
                            s.success_count,
                            s.usage_count,
                            if s.path_globs.is_empty() { "(any)".to_string() } else { s.path_globs.join(", ") },
                            s.description,
                            truncate_chars(&s.instructions, 700)
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("\n\n---\n\n"))
            }
            "tools" | "tool" => {
                let hits = self.search_tools(query, cap);
                if hits.is_empty() {
                    return Ok("(no matching entries in Tool Memory Vector)".to_string());
                }
                Ok(hits
                    .iter()
                    .map(|t| {
                        let custom_info = if t.is_custom {
                            format!(" | CUSTOM({})", t.runner_lang)
                        } else {
                            String::new()
                        };
                        format!(
                            "- `{}`{} | uses={}, ok={}, fail={}, avg={}ms\n  {}\n  last_hint: {}",
                            t.name,
                            custom_info,
                            t.usage_count,
                            t.success_count,
                            t.failure_count,
                            t.avg_latency_ms,
                            t.description,
                            if t.last_hint.is_empty() { "(none)" } else { &t.last_hint }
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("\n\n"))
            }
            "harness" | "profile" => {
                let hits = self.search_harness(query, cap);
                if hits.is_empty() {
                    return Ok("(no learned patterns in Harness Evolution Vector yet)".to_string());
                }
                Ok(hits
                    .iter()
                    .map(|p| {
                        format!(
                            "- [{}] {} (id={}, evidence={}, confidence={:.2})",
                            p.kind, p.summary, p.id, p.evidence_count, p.confidence
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("\n"))
            }
            other => Err(ZeorError::new(
                "INVALID_VECTOR_STORE",
                format!("Unknown vector store '{other}'. Expected 'skills', 'tools', 'harness', or 'workspace'."),
                false,
            )),
        }
    }

    /// Post-turn evolution: reinforces Skill metrics, learns Harness Patterns, and distills an AI-evolved skill on hard/repeatable tasks.
    pub fn record_turn_evolution(
        &self,
        workspace_root: &Path,
        user_prompt: &str,
        final_answer: &str,
        files_touched: &[String],
        commands_run: &[String],
        tools_used: &[String],
        had_errors: bool,
        skills_mgr: &SkillManager,
    ) -> TurnEvolutionReport {
        let mut report = TurnEvolutionReport::default();

        // 1. Reinforce top matching enabled skills used during this turn
        let matched_skills = self.search_skills(user_prompt, files_touched.first().map(|s| s.as_str()), 2);
        if !matched_skills.is_empty() && !tools_used.is_empty() {
            let now = Utc::now().timestamp();
            let matched_ids: HashSet<String> = matched_skills.iter().map(|s| s.id.clone()).collect();
            let mut store = self.skills.lock();
            for entry in store.entries.iter_mut() {
                if matched_ids.contains(&entry.id) {
                    entry.usage_count += 1;
                    if !had_errors && !final_answer.trim().is_empty() {
                        entry.success_count += 1;
                    } else if had_errors && final_answer.trim().is_empty() {
                        entry.failure_count += 1;
                    }
                    entry.updated_at = now;
                }
            }
            let _ = save_json(&self.skills_path, &*store);
        }

        // 2. Learn Harness User & Verification Patterns
        for cmd in commands_run {
            let lower = cmd.to_ascii_lowercase();
            let kind = if lower.contains("test") || lower.contains("vitest") || lower.contains("pytest") || lower.contains("cargo check") || lower.contains("typecheck") {
                "verification"
            } else {
                "workflow"
            };
            self.upsert_harness_pattern(
                kind,
                &format!("Preferred command for {} tasks: `{}`", kind, truncate_chars(cmd, 90)),
            );
            report.learned_patterns += 1;
        }
        if !files_touched.is_empty() {
            let mut exts: HashSet<String> = HashSet::new();
            for f in files_touched {
                if let Some(ext) = Path::new(f).extension().and_then(|e| e.to_str()) {
                    exts.insert(ext.to_ascii_lowercase());
                }
            }
            if !exts.is_empty() {
                let mut sorted: Vec<String> = exts.into_iter().collect();
                sorted.sort();
                self.upsert_harness_pattern(
                    "stack",
                    &format!("Workspace active file extensions: .{}", sorted.join(", .")),
                );
                report.learned_patterns += 1;
            }
        }

        // 3. Auto-distill reusable AI-Evolved skill on hard or repeatable multi-step tasks
        let is_hard_or_repeatable = tools_used.len() >= 3
            || files_touched.len() >= 2
            || (had_errors && !final_answer.trim().is_empty() && !tools_used.is_empty());

        if is_hard_or_repeatable && !final_answer.trim().is_empty() {
            let topic = derive_skill_title(user_prompt);
            let full_title = format!("evolved-{topic}");
            let mut globs = Vec::new();
            for f in files_touched {
                if let Some(ext) = Path::new(f).extension().and_then(|e| e.to_str()) {
                    let g = format!("**/*.{ext}");
                    if !globs.contains(&g) {
                        globs.push(g);
                    }
                }
            }
            let mut unique_tools = Vec::new();
            for t in tools_used {
                if !unique_tools.contains(t) {
                    unique_tools.push(t.clone());
                }
            }
            let desc = format!(
                "Auto-evolved reusable workflow learned from multi-step task: {}",
                truncate_chars(&user_prompt.replace('\n', " "), 120)
            );
            let mut guide = format!(
                "## Learned Trigger\n{}\n\n## Verified Tool Sequence\n- Tools: {}\n",
                truncate_chars(&user_prompt.replace('\n', " "), 220),
                unique_tools.join(" -> ")
            );
            if !files_touched.is_empty() {
                guide.push_str(&format!("- Files touched: {}\n", files_touched.iter().take(6).cloned().collect::<Vec<_>>().join(", ")));
            }
            if !commands_run.is_empty() {
                guide.push_str(&format!("- Verification commands: `{}`\n", commands_run.iter().take(3).cloned().collect::<Vec<_>>().join(" && ")));
            }
            guide.push_str(&format!(
                "\n## Outcome Pattern\n{}\n",
                truncate_chars(&final_answer.replace('\n', " "), 420)
            ));

            if let Ok(saved) = self.upsert_skill(
                Some(workspace_root),
                Some(skills_mgr),
                &full_title,
                &desc,
                &guide,
                globs,
                "ai_evolved",
                true,
            ) {
                report.evolved_skill_name = Some(saved.name);
            }
        }

        report
    }

    pub fn snapshot(&self) -> EvolveSnapshot {
        let mut skills = self.skills.lock().entries.clone();
        skills.sort_by(|a, b| {
            b.origin
                .eq("ai_evolved")
                .cmp(&a.origin.eq("ai_evolved"))
                .then(b.usage_count.cmp(&a.usage_count))
                .then(b.updated_at.cmp(&a.updated_at))
        });

        let tools = self.tools.lock().entries.clone();
        let mut custom_tools: Vec<ToolVectorEntry> = tools.iter().filter(|t| t.is_custom).cloned().collect();
        custom_tools.sort_by(|a, b| b.usage_count.cmp(&a.usage_count).then(b.updated_at.cmp(&a.updated_at)));

        let mut tracked_tools: Vec<ToolVectorEntry> = tools.iter().filter(|t| !t.is_custom && t.usage_count > 0).cloned().collect();
        tracked_tools.sort_by(|a, b| b.usage_count.cmp(&a.usage_count));

        let mut harness_patterns = self.harness.lock().entries.clone();
        harness_patterns.sort_by(|a, b| b.evidence_count.cmp(&a.evidence_count).then(b.updated_at.cmp(&a.updated_at)));

        EvolveSnapshot {
            evolve_dir: to_slash(&self.evolve_dir),
            skill_vector_path: to_slash(&self.skills_path),
            tool_vector_path: to_slash(&self.tools_path),
            harness_vector_path: to_slash(&self.harness_path),
            skills,
            custom_tools,
            tracked_tools,
            harness_patterns,
        }
    }
}

struct SearchView<'a> {
    searchable: String,
    embedding: &'a [f32],
    success_count: u32,
    failure_count: u32,
    updated_at: i64,
    extra_boost: f32,
}

/// Shared hybrid vector + lexical + reinforcement scorer reused across Skill, Tool, and Harness stores.
fn rank_entries_hybrid<'a, T>(
    items: &[&'a T],
    query: &str,
    limit: usize,
    extract: impl Fn(&'a T) -> SearchView<'a>,
) -> Vec<(f32, &'a T)> {
    if items.is_empty() || limit == 0 {
        return Vec::new();
    }
    let query_tokens: HashSet<String> = tokenize(query).into_iter().collect();
    let query_vec = embed_text(query);
    let now = Utc::now().timestamp();

    let mut scored: Vec<(f32, &'a T)> = items
        .iter()
        .map(|&item| {
            let view = extract(item);
            let doc_tokens: HashSet<String> = tokenize(&view.searchable).into_iter().collect();
            let overlap = if query_tokens.is_empty() {
                0.0
            } else {
                let hits = query_tokens.iter().filter(|t| doc_tokens.contains(*t)).count() as f32;
                hits / (query_tokens.len() as f32)
            };
            let cosine = if view.embedding.len() == EMBED_DIM {
                dot_slice(&query_vec, view.embedding).max(0.0)
            } else {
                0.0
            };
            let reliability = (view.success_count as f32 + 1.0) / ((view.success_count + view.failure_count) as f32 + 2.0);
            let age_days = ((now - view.updated_at).max(0) as f32) / 86_400.0;
            let recency = 1.0 / (1.0 + age_days * 0.1);
            let score = if query_tokens.is_empty() {
                reliability * 0.55 + recency * 0.30 + view.extra_boost
            } else {
                cosine * 0.50 + overlap * 0.35 + reliability * 0.10 + recency * 0.05 + view.extra_boost
            };
            (score, item)
        })
        .collect();

    scored.sort_by(|a, b| b.0.total_cmp(&a.0));
    scored.truncate(limit);
    scored
}

fn extract_path_globs(markdown: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in markdown.lines().take(25) {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("paths:").or_else(|| trimmed.strip_prefix("Applies to paths:")) {
            for part in rest.split(',') {
                let cleaned = part.trim().trim_matches(|c| c == '`' || c == '"' || c == '\'' || c == '[' || c == ']');
                if !cleaned.is_empty() && !out.contains(&cleaned.to_string()) {
                    out.push(cleaned.to_string());
                }
            }
        }
    }
    out
}

fn path_glob_bonus(active_file: &str, globs: &[String]) -> f32 {
    if globs.is_empty() {
        return 0.0;
    }
    let normalized = active_file.replace('\\', "/").to_ascii_lowercase();
    for glob in globs {
        let g = glob.to_ascii_lowercase();
        if let Some(ext) = g.strip_prefix("**/*.") {
            if normalized.ends_with(&format!(".{ext}")) {
                return 0.25;
            }
        } else if let Some(ext) = g.strip_prefix("*.") {
            if normalized.ends_with(&format!(".{ext}")) {
                return 0.25;
            }
        } else if normalized.contains(g.trim_matches('*')) {
            return 0.20;
        }
    }
    0.0
}

fn derive_skill_title(prompt: &str) -> String {
    let stopwords: HashSet<&str> = ["the", "and", "for", "with", "that", "this", "from", "into", "please", "help", "make", "create", "build", "fix", "also", "then", "have", "your", "when", "what", "will"]
        .into_iter()
        .collect();
    let words: Vec<String> = tokenize(prompt)
        .into_iter()
        .filter(|w| w.len() >= 3 && !stopwords.contains(w.as_str()))
        .take(4)
        .collect();
    if words.is_empty() {
        "workflow-pattern".to_string()
    } else {
        words.join("-")
    }
}

pub fn slugify(raw: &str) -> String {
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
            ZeorError::new("EVOLVE_DIR_ERROR", format!("Failed creating evolve dir: {e}"), false)
        })?;
    }
    let content = serde_json::to_string_pretty(value).map_err(|e| {
        ZeorError::new("EVOLVE_SER_ERROR", format!("Failed serializing vector store: {e}"), false)
    })?;
    fs::write(path, content).map_err(|e| {
        ZeorError::new("EVOLVE_WRITE_ERROR", format!("Failed writing vector store: {e}"), false)
    })
}

#[cfg(test)]
mod tests;
