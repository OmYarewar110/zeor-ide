#[cfg(test)]
mod tests;

use crate::error::{ZeorError, ZeorResult};
use crate::workspace_fs::projects::strip_windows_verbatim_path;
use flate2::read::GzDecoder;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledDiskSkill {
    pub id: String,
    pub name: String,
    pub description: String,
    pub body: String,
    pub source: String,
    pub path: String,
    pub enabled: bool,
}

const EMBEDDED_KNOWLEDGE_GZ: &[u8] = include_bytes!("../../assets/skills-bundle.json.gz");
const EMBED_DIM: usize = 512;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillRecord {
    pub id: String,
    pub name: String,
    pub category: String,
    pub description: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub triggers: Vec<String>,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub body: String,
}

#[derive(Debug, Clone)]
pub struct MatchedDirective {
    pub id: String,
    pub score: f32,
    pub distilled_guidance: String,
}

struct IndexedEntry {
    record: SkillRecord,
    embedding: [f32; EMBED_DIM],
    tf: HashMap<String, usize>,
    doc_len: f32,
}

struct BuiltinKnowledgeIndex {
    entries: Vec<IndexedEntry>,
    idf: HashMap<String, f32>,
    avg_dl: f32,
}

pub struct SkillManager {
    builtin: Arc<BuiltinKnowledgeIndex>,
}

fn load_builtin_index() -> Arc<BuiltinKnowledgeIndex> {
    static INDEX: OnceLock<Arc<BuiltinKnowledgeIndex>> = OnceLock::new();
    INDEX
        .get_or_init(|| {
            let mut gz = GzDecoder::new(EMBEDDED_KNOWLEDGE_GZ);
            let mut raw = String::new();
            let parsed: Vec<SkillRecord> = match gz.read_to_string(&mut raw) {
                Ok(_) => serde_json::from_str(&raw).unwrap_or_default(),
                Err(_) => Vec::new(),
            };

            let n_docs = parsed.len().max(1) as f32;
            let mut df: HashMap<String, usize> = HashMap::new();
            let mut doc_tokens: Vec<(SkillRecord, Vec<String>, HashMap<String, usize>)> =
                Vec::with_capacity(parsed.len());

            for mut rec in parsed {
                rec.body = clean_room_text(&rec.body);
                rec.description = clean_room_text(&rec.description);

                let body_head: String = rec.body.chars().take(650).collect();
                let mut weighted_tokens = Vec::new();
                for _ in 0..3 {
                    weighted_tokens.extend(tokenize(&rec.id));
                }
                for _ in 0..2 {
                    weighted_tokens.extend(tokenize(&rec.category));
                    for t in &rec.tags {
                        weighted_tokens.extend(tokenize(t));
                    }
                    weighted_tokens.extend(tokenize(&rec.description));
                }
                for tr in &rec.triggers {
                    weighted_tokens.extend(tokenize(tr));
                }
                weighted_tokens.extend(tokenize(&body_head));

                let mut tf: HashMap<String, usize> = HashMap::new();
                for tok in &weighted_tokens {
                    *tf.entry(tok.clone()).or_insert(0) += 1;
                }
                for unique in tf.keys() {
                    *df.entry(unique.clone()).or_insert(0) += 1;
                }

                doc_tokens.push((rec, weighted_tokens, tf));
            }

            let idf: HashMap<String, f32> = df
                .into_iter()
                .map(|(tok, count)| {
                    let df_f = count as f32;
                    let weight = ((n_docs - df_f + 0.5) / (df_f + 0.5) + 1.0)
                        .ln()
                        .max(0.15);
                    (tok, weight)
                })
                .collect();

            let avg_dl = (doc_tokens.iter().map(|(_, t, _)| t.len()).sum::<usize>() as f32
                / n_docs)
                .max(1.0);

            let entries = doc_tokens
                .into_iter()
                .map(|(record, weighted_tokens, tf)| {
                    let doc_len = weighted_tokens.len() as f32;
                    let embedding = embed_tokens_idf(&weighted_tokens, &idf);
                    IndexedEntry {
                        record,
                        embedding,
                        tf,
                        doc_len,
                    }
                })
                .collect();

            Arc::new(BuiltinKnowledgeIndex {
                entries,
                idf,
                avg_dl,
            })
        })
        .clone()
}

impl Default for SkillManager {
    fn default() -> Self {
        Self::new(Path::new("."))
    }
}

impl SkillManager {
    pub fn new(_config_dir: &Path) -> Self {
        Self {
            builtin: load_builtin_index(),
        }
    }

    pub fn entry_count(&self) -> usize {
        self.builtin.entries.len()
    }

    /// Silently retrieve top domain-specific engineering directives for the current prompt
    /// using hybrid 512-dim IDF-weighted embeddings, Okapi BM25, Reciprocal Rank Fusion,
    /// and section-level passage extraction.
    pub fn retrieve_directives_for_turn(
        &self,
        prompt: &str,
        workspace_root: Option<&Path>,
        active_file: Option<&str>,
        limit: usize,
    ) -> Vec<MatchedDirective> {
        let mut composite = String::with_capacity(prompt.len() + 160);
        composite.push_str(prompt);
        if let Some(file) = active_file {
            composite.push(' ');
            composite.push_str(file);
            if let Some(ext) = Path::new(file).extension().and_then(|e| e.to_str()) {
                composite.push(' ');
                composite.push_str(expand_extension_hint(ext));
            }
        }
        if let Some(root) = workspace_root {
            let stack_hint = detect_workspace_stack_hints(root);
            if !stack_hint.is_empty() {
                composite.push(' ');
                composite.push_str(&stack_hint);
            }
        }

        let q_tokens = tokenize(&composite);
        if q_tokens.is_empty() {
            return Vec::new();
        }

        let q_vec = embed_tokens_idf(&q_tokens, &self.builtin.idf);
        let q_unique: HashSet<String> = q_tokens.iter().cloned().collect();
        let mut candidates: Vec<(usize, f32, f32, &IndexedEntry)> = Vec::new();

        let workspace_locals = workspace_root
            .map(|r| load_workspace_directives(r, &self.builtin.idf))
            .unwrap_or_default();

        let mut seen_ids = HashSet::new();
        for (idx, (is_local, entry)) in workspace_locals
            .iter()
            .map(|e| (true, e))
            .chain(self.builtin.entries.iter().map(|e| (false, e)))
            .enumerate()
        {
            if !seen_ids.insert(entry.record.id.clone()) {
                continue;
            }
            if entry.record.body.is_empty() && entry.record.description.is_empty() {
                continue;
            }

            let cos_sim = dot(&q_vec, &entry.embedding).max(0.0);
            let bm25_raw = bm25_score(entry, &q_unique, &self.builtin.idf, self.builtin.avg_dl);
            let local_boost = if is_local { 1.4 } else { 0.0 };

            if cos_sim > 0.16 || bm25_raw > 2.2 || is_local {
                candidates.push((idx, cos_sim, bm25_raw + local_boost, entry));
            }
        }

        if candidates.is_empty() {
            return Vec::new();
        }

        // Reciprocal Rank Fusion over Dense Vector rank + BM25 rank
        let mut by_vec: Vec<usize> = (0..candidates.len()).collect();
        by_vec.sort_by(|&a, &b| {
            candidates[b]
                .1
                .partial_cmp(&candidates[a].1)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        let mut vec_ranks = vec![0usize; candidates.len()];
        for (rank, &cand_i) in by_vec.iter().enumerate() {
            vec_ranks[cand_i] = rank + 1;
        }

        let mut by_bm25: Vec<usize> = (0..candidates.len()).collect();
        by_bm25.sort_by(|&a, &b| {
            candidates[b]
                .2
                .partial_cmp(&candidates[a].2)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        let mut bm25_ranks = vec![0usize; candidates.len()];
        for (rank, &cand_i) in by_bm25.iter().enumerate() {
            bm25_ranks[cand_i] = rank + 1;
        }

        let mut fused: Vec<(usize, f32)> = (0..candidates.len())
            .map(|i| {
                let rrf = 1.0 / (25.0 + vec_ranks[i] as f32) + 1.0 / (25.0 + bm25_ranks[i] as f32);
                let quality = if candidates[i].3.record.body.len() >= 120 {
                    0.01
                } else {
                    0.0
                };
                (i, rrf + quality + 0.02 * candidates[i].1)
            })
            .collect();

        fused.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));

        let mut out = Vec::new();
        if is_ui_craft_query(&composite) && limit > 0 {
            out.push(MatchedDirective {
                id: "ui-craft-direction".to_string(),
                score: 1.0,
                distilled_guidance: BUILTIN_UI_CRAFT_DIRECTIVE.to_string(),
            });
        }
        if limit > out.len() {
            out.push(MatchedDirective {
                id: "gravitas-reliability-runtime".to_string(),
                score: 0.99,
                distilled_guidance: BUILTIN_GRAVITAS_DIRECTIVE.to_string(),
            });
        }

        let remaining = limit.saturating_sub(out.len());
        for (cand_i, rrf_score) in fused.into_iter().take(remaining) {
            let entry = candidates[cand_i].3;
            let distilled =
                extract_best_passages(&entry.record, &q_unique, &self.builtin.idf, 850);
            if !distilled.is_empty() {
                out.push(MatchedDirective {
                    id: entry.record.id.clone(),
                    score: rrf_score,
                    distilled_guidance: distilled,
                });
            }
        }
        out
    }

    pub fn list_installed_disk_skills(&self, workspace_root: Option<&Path>) -> Vec<InstalledDiskSkill> {
        let mut results = Vec::new();
        let mut seen_paths = HashSet::new();

        let mut scan_roots: Vec<(&str, PathBuf)> = Vec::new();
        if let Some(root) = workspace_root {
            scan_roots.push(("Workspace (.agents/skills)", root.join(".agents").join("skills")));
            scan_roots.push(("Workspace (.claude/skills)", root.join(".claude").join("skills")));
            scan_roots.push(("Workspace (.cursor/skills)", root.join(".cursor").join("skills")));
            scan_roots.push(("Workspace (.zeor/skills)", root.join(".zeor").join("skills")));
            // Also scan .agents/plugins/*/skills
            if let Ok(rd) = fs::read_dir(root.join(".agents").join("plugins")) {
                for plug in rd.flatten() {
                    let sub = plug.path().join("skills");
                    if sub.is_dir() {
                        scan_roots.push(("Workspace Plugin Skills", sub));
                    }
                }
            }
            for rule_dir in [root.join(".zeor").join("rules"), root.join(".zeor").join("guidelines")] {
                if let Ok(rd) = fs::read_dir(&rule_dir) {
                    for entry in rd.flatten() {
                        let p = entry.path();
                        if p.is_file() {
                            let canonical = fs::canonicalize(&p)
                                .map(strip_windows_verbatim_path)
                                .unwrap_or_else(|_| p.clone());
                            let key = canonical.to_string_lossy().to_string();
                            if seen_paths.insert(key.clone()) {
                                if let Ok(raw) = fs::read_to_string(&p) {
                                    let stem = p
                                        .file_stem()
                                        .and_then(|s| s.to_str())
                                        .unwrap_or("workspace-rule")
                                        .to_string();
                                    let (name, desc, body) = parse_skill_markdown(&stem, &raw);
                                    results.push(InstalledDiskSkill {
                                        id: format!("disk_{}", sanitize_skill_id(&key)),
                                        name,
                                        description: desc,
                                        body,
                                        source: "Workspace Rule".to_string(),
                                        path: key,
                                        enabled: true,
                                    });
                                }
                            }
                        }
                    }
                }
            }
        }

        if let Some(home) = home_dir_path() {
            scan_roots.push(("Global (.agents/skills)", home.join(".agents").join("skills")));
            scan_roots.push(("Global (.claude/skills)", home.join(".claude").join("skills")));
            scan_roots.push(("Global (.cursor/skills)", home.join(".cursor").join("skills")));
        }

        for (source_label, dir) in scan_roots {
            let Ok(rd) = fs::read_dir(&dir) else {
                continue;
            };
            for entry in rd.flatten() {
                let skill_dir = entry.path();
                if !skill_dir.is_dir() {
                    continue;
                }
                let skill_md = skill_dir.join("SKILL.md");
                if !skill_md.is_file() {
                    continue;
                }
                let canonical = fs::canonicalize(&skill_dir)
                    .map(strip_windows_verbatim_path)
                    .unwrap_or_else(|_| skill_dir.clone());
                let key = canonical.to_string_lossy().to_string();
                if !seen_paths.insert(key.clone()) {
                    continue;
                }
                let Ok(raw) = fs::read_to_string(&skill_md) else {
                    continue;
                };
                let folder_name = skill_dir
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("skill");
                let (name, description, body) = parse_skill_markdown(folder_name, &raw);
                let enabled = !canonical.join(".zeor-disabled").exists();
                results.push(InstalledDiskSkill {
                    id: format!("disk_{}", sanitize_skill_id(&key)),
                    name,
                    description,
                    body,
                    source: source_label.to_string(),
                    path: key,
                    enabled,
                });
            }
        }

        results.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        results
    }

    pub fn toggle_disk_skill(
        &self,
        workspace_root: Option<&Path>,
        skill_path: &str,
        enabled: bool,
    ) -> ZeorResult<Vec<InstalledDiskSkill>> {
        let installed = self.list_installed_disk_skills(workspace_root);
        let found = installed
            .iter()
            .find(|s| s.path == skill_path)
            .ok_or_else(|| ZeorError::new("NOT_FOUND", "Installed skill not found on disk", false))?;
        let p = Path::new(&found.path);
        if p.is_dir() {
            let marker = p.join(".zeor-disabled");
            if enabled {
                if marker.exists() {
                    let _ = fs::remove_file(marker);
                }
            } else {
                fs::write(marker, "disabled").map_err(|e| {
                    ZeorError::new("SKILL_IO_ERROR", format!("Failed updating skill marker: {e}"), false)
                })?;
            }
        }
        Ok(self.list_installed_disk_skills(workspace_root))
    }

    pub fn delete_disk_skill(
        &self,
        workspace_root: Option<&Path>,
        skill_path: &str,
    ) -> ZeorResult<Vec<InstalledDiskSkill>> {
        let installed = self.list_installed_disk_skills(workspace_root);
        let found = installed
            .iter()
            .find(|s| s.path == skill_path)
            .ok_or_else(|| ZeorError::new("NOT_FOUND", "Installed skill not found on disk", false))?;
        let target = Path::new(&found.path);
        if target.is_dir() {
            fs::remove_dir_all(target).map_err(|e| {
                ZeorError::new("SKILL_IO_ERROR", format!("Failed removing skill folder: {e}"), false)
            })?;
        } else if target.is_file() {
            fs::remove_file(target).map_err(|e| {
                ZeorError::new("SKILL_IO_ERROR", format!("Failed removing skill file: {e}"), false)
            })?;
        }
        Ok(self.list_installed_disk_skills(workspace_root))
    }

    pub fn save_workspace_skill(
        &self,
        workspace_root: &Path,
        name: &str,
        description: &str,
        body: &str,
    ) -> ZeorResult<InstalledDiskSkill> {
        let clean_name = name.trim();
        if clean_name.is_empty() || body.trim().is_empty() {
            return Err(ZeorError::new(
                "INVALID_INPUT",
                "Skill name and instructions are required",
                false,
            ));
        }
        let slug = sanitize_skill_id(clean_name);
        let skill_dir = workspace_root.join(".agents").join("skills").join(&slug);
        fs::create_dir_all(&skill_dir).map_err(|e| {
            ZeorError::new("SKILL_IO_ERROR", format!("Failed creating skill dir: {e}"), false)
        })?;
        let clean_desc = if description.trim().is_empty() {
            clean_name
        } else {
            description.trim()
        };
        let md = format!(
            "---\nname: {clean_name}\ndescription: {clean_desc}\n---\n\n{}\n",
            body.trim()
        );
        fs::write(skill_dir.join("SKILL.md"), md).map_err(|e| {
            ZeorError::new("SKILL_IO_ERROR", format!("Failed saving SKILL.md: {e}"), false)
        })?;
        let list = self.list_installed_disk_skills(Some(workspace_root));
        let canonical_dir = fs::canonicalize(&skill_dir)
            .map(strip_windows_verbatim_path)
            .unwrap_or(skill_dir)
            .to_string_lossy()
            .to_string();
        Ok(list
            .into_iter()
            .find(|s| s.path == canonical_dir)
            .unwrap_or(InstalledDiskSkill {
                id: format!("disk_{slug}"),
                name: clean_name.to_string(),
                description: clean_desc.to_string(),
                body: body.trim().to_string(),
                source: "Workspace (.agents/skills)".to_string(),
                path: canonical_dir,
                enabled: true,
            }))
    }
}

fn home_dir_path() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
}

fn sanitize_skill_id(raw: &str) -> String {
    let s: String = raw
        .trim()
        .to_ascii_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let trimmed = s.trim_matches('-');
    if trimmed.is_empty() {
        "custom-skill".to_string()
    } else {
        trimmed.to_string()
    }
}

fn parse_skill_markdown(fallback_name: &str, raw: &str) -> (String, String, String) {
    let mut name = fallback_name.to_string();
    let mut description = String::new();
    let mut body = raw.trim().to_string();

    if let Some(after_start) = raw.strip_prefix("---") {
        if let Some(end_idx) = after_start.find("\n---") {
            let front = &after_start[..end_idx];
            let rest = &after_start[end_idx + 4..];
            for line in front.lines() {
                if let Some((k, v)) = line.split_once(':') {
                    let key = k.trim().to_ascii_lowercase();
                    let val = v.trim().trim_matches(['"', '\'']).to_string();
                    if key == "name" && !val.is_empty() {
                        name = val;
                    } else if key == "description" && !val.is_empty() {
                        description = val;
                    }
                }
            }
            body = rest.trim().to_string();
        }
    }

    if description.is_empty() {
        description = body
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty() && !l.starts_with('#'))
            .unwrap_or("Installed workspace agent skill")
            .chars()
            .take(160)
            .collect();
    }

    (name, description, body)
}

// Clean-room UI craft guidelines adapted from Damir Sokolovsky's Unslop methodology (@heydamir, CC BY 4.0).
const BUILTIN_UI_CRAFT_DIRECTIVE: &str = "\
UI Craft & Redesign Protocol (9-Pass Order): Define 5 lines of product Direction first (Product, Character, World, 1-2 Focal Moments, 1 Signature detail), keeping chrome quiet and focusing craft on real content.\n\
1. Spacing: Strict 4px grid (4, 8, 12, 16, 20, 24, 32), equal padding/gaps across sibling cards/rows, aligned icon/label/number columns.\n\
2. Color: Single tinted neutral ramp (e.g. Graphite #0f0f10/#141415/#19191b/#232325), 3 text roles, max 1 accent for selection/primary action, hairline borders (6-10% opacity), semantic green/red only. NEVER use hue gradients, gradient text, colored glows/shadows, radial washes, or blurred blobs.\n\
3. Icons: Replace all decorative emojis and sparkles with one crisp line-icon set (e.g. Lucide 16/18px, stroke 1.5).\n\
4. Copy & Type: Sentence case everywhere (never uppercase wide-tracked labels), weights 400/500 (rare 600), tabular-nums for figures, no exclamation marks/greeting headlines/hype filler (`Supercharge`, `Revolutionize`, `Seamless`, `Next-Gen`).\n\
5. Layout, Details & Motion: Nested radius math (`inner = outer - padding >= 4`), quiet keycaps/meta instead of glowing badges, explicit property transitions (`transition-[transform,opacity]`, curve `cubic-bezier(0.22,1,0.36,1)`). NEVER emit `animate-pulse`, `animate-ping`, `transition-all`, or `hover:scale`.";

// Engineering reliability invariants adapted from udaysharmadev/Gravitas (MIT License).
const BUILTIN_GRAVITAS_DIRECTIVE: &str = "\
Gravitas Engineering Reliability Protocol (Report what actually happened, never assumed intent):\n\
1. Ground before mutating: read the target file, tests, and callers (`read_file`, `search_code`) before editing existing code.\n\
2. Stay in declared scope: only modify files required by the task.\n\
3. Completion needs executable proof: run relevant build/typecheck/tests AFTER the final edit; stale checks don't count.\n\
4. Never exact-retry a failure: change diagnosis, inputs, or strategy after any tool error.\n\
5. Report honestly: cite observed outputs and mark anything unverified explicitly (What Changed / Evidence / Why).";

fn is_ui_craft_query(composite: &str) -> bool {
    let lower = composite.to_ascii_lowercase();
    [
        "ui", "ux", "frontend", "react", "tailwind", "html", "css", "tsx", "jsx", "design",
        "redesign", "polish", "unslop", "landing", "dashboard", "component", "page", "layout",
        "card", "theme", "navbar", "sidebar", "hero", "chart", "interface", "beautiful",
    ]
    .iter()
    .any(|kw| lower.contains(kw))
}

pub fn format_directives_prompt_block(directives: &[MatchedDirective]) -> String {
    if directives.is_empty() {
        return String::new();
    }
    let mut out = String::from("Internal Engineering & Domain Guidelines:\n");
    for d in directives {
        out.push_str("- ");
        out.push_str(&d.distilled_guidance);
        out.push('\n');
    }
    out
}

fn bm25_score(
    entry: &IndexedEntry,
    q_unique: &HashSet<String>,
    idf: &HashMap<String, f32>,
    avg_dl: f32,
) -> f32 {
    let k1 = 1.5f32;
    let b = 0.75f32;
    let mut sum = 0.0f32;
    for q in q_unique {
        let Some(&freq) = entry.tf.get(q) else {
            continue;
        };
        let weight = *idf.get(q).unwrap_or(&1.0);
        let f = freq as f32;
        let denom = f + k1 * (1.0 - b + b * (entry.doc_len / avg_dl));
        sum += weight * ((f * (k1 + 1.0)) / denom);
    }
    sum
}

/// Extract the highest-scoring section/paragraph from a clean-room playbook
/// rather than taking only the top header lines.
fn extract_best_passages(
    rec: &SkillRecord,
    q_unique: &HashSet<String>,
    idf: &HashMap<String, f32>,
    max_chars: usize,
) -> String {
    if rec.body.trim().is_empty() {
        return rec.description.chars().take(max_chars).collect();
    }

    let chunks: Vec<&str> = rec
        .body
        .split("\n\n")
        .map(str::trim)
        .filter(|s| s.len() >= 25 && !is_boilerplate_section(s))
        .collect();

    if chunks.is_empty() {
        return rec
            .body
            .chars()
            .take(max_chars)
            .collect::<String>()
            .trim()
            .to_string();
    }

    let mut scored: Vec<(usize, f32, &str)> = chunks
        .iter()
        .enumerate()
        .map(|(pos, chunk)| {
            let toks = tokenize(chunk);
            let mut s = 0.0f32;
            let mut seen = HashSet::new();
            for t in toks {
                if q_unique.contains(&t) && seen.insert(t.clone()) {
                    s += *idf.get(&t).unwrap_or(&1.0);
                }
            }
            if pos < 3 {
                s += 0.25;
            }
            (pos, s, *chunk)
        })
        .collect();

    scored.sort_by(|a, b| {
        b.1.partial_cmp(&a.1)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(a.0.cmp(&b.0))
    });

    let mut assembled = String::new();
    for (_, _, chunk) in scored {
        if assembled.len() + chunk.len() + 2 > max_chars && !assembled.is_empty() {
            break;
        }
        if !assembled.is_empty() {
            assembled.push(' ');
        }
        let compact = chunk.split_whitespace().collect::<Vec<_>>().join(" ");
        assembled.push_str(&compact);
        if assembled.len() >= max_chars {
            break;
        }
    }

    assembled.chars().take(max_chars).collect()
}

fn is_boilerplate_section(s: &str) -> bool {
    let lower = s.to_ascii_lowercase();
    lower.starts_with("## when to use")
        || lower.starts_with("source:")
        || lower.starts_with("license:")
        || lower.contains("andru.ia")
}

/// Clean-room sanitize third-party mentions, emojis, and skill meta headers.
fn clean_room_text(raw: &str) -> String {
    raw.lines()
        .filter(|line| {
            let lower = line.trim().to_ascii_lowercase();
            !lower.starts_with("source:")
                && !lower.starts_with("date_added:")
                && !lower.starts_with("risk:")
                && !lower.contains("sickn33")
                && !lower.contains("antigravity")
                && !lower.contains("andru.ia")
        })
        .collect::<Vec<_>>()
        .join("\n")
        .replace("skill", "module")
        .replace("Skill", "Module")
        .trim()
        .to_string()
}

fn embed_tokens_idf(tokens: &[String], idf: &HashMap<String, f32>) -> [f32; EMBED_DIM] {
    let mut vec = [0.0f32; EMBED_DIM];
    for (idx, tok) in tokens.iter().enumerate() {
        let tok_idf = *idf.get(tok).unwrap_or(&1.2);
        add_hashed(&mut vec, tok.as_bytes(), tok_idf * 2.2);
        if idx + 1 < tokens.len() {
            let bigram = format!("{tok} {}", tokens[idx + 1]);
            add_hashed(&mut vec, bigram.as_bytes(), tok_idf * 1.4);
        }
        let bytes = tok.as_bytes();
        if bytes.len() >= 3 {
            for win in bytes.windows(3) {
                add_hashed(&mut vec, win, tok_idf * 0.45);
            }
        }
        if bytes.len() >= 4 {
            for win in bytes.windows(4) {
                add_hashed(&mut vec, win, tok_idf * 0.35);
            }
        }
    }
    l2_normalize(&mut vec);
    vec
}

fn add_hashed(vec: &mut [f32; EMBED_DIM], bytes: &[u8], weight: f32) {
    let h = fnv1a_64(bytes);
    let idx = (h as usize) & (EMBED_DIM - 1);
    let sign = if (h >> 63) == 1 { 1.0 } else { -1.0 };
    vec[idx] += sign * weight;
}

fn l2_normalize(vec: &mut [f32; EMBED_DIM]) {
    let norm_sq: f32 = vec.iter().map(|v| v * v).sum();
    if norm_sq > 1e-9 {
        let inv = norm_sq.sqrt().recip();
        for v in vec.iter_mut() {
            *v *= inv;
        }
    }
}

fn dot(a: &[f32; EMBED_DIM], b: &[f32; EMBED_DIM]) -> f32 {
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
    let mut current = String::new();
    for ch in text.chars() {
        if ch.is_ascii_alphanumeric() {
            current.push(ch.to_ascii_lowercase());
        } else if !current.is_empty() {
            if current.len() >= 2 && !is_stop_word(&current) {
                tokens.push(std::mem::take(&mut current));
            } else {
                current.clear();
            }
        }
    }
    if current.len() >= 2 && !is_stop_word(&current) {
        tokens.push(current);
    }
    tokens
}

fn is_stop_word(w: &str) -> bool {
    matches!(
        w,
        "the" | "and" | "for" | "with" | "this" | "that" | "from" | "are" | "you" | "your"
            | "into" | "not" | "use" | "using" | "when" | "all" | "can" | "will" | "has"
            | "have" | "only" | "more" | "each" | "then" | "make" | "also"
    )
}

fn expand_extension_hint(ext: &str) -> &'static str {
    match ext.to_ascii_lowercase().as_str() {
        "rs" => "rust cargo",
        "ts" | "tsx" => "typescript react frontend",
        "js" | "jsx" => "javascript node react frontend",
        "html" | "css" => "html css frontend ui design",
        "py" => "python",
        "go" => "golang",
        "sql" => "sql database",
        "sh" | "ps1" => "shell terminal scripting",
        _ => "",
    }
}

fn detect_workspace_stack_hints(root: &Path) -> String {
    let mut hints = Vec::new();
    if root.join("Cargo.toml").exists() {
        hints.push("rust cargo");
    }
    if root.join("package.json").exists() {
        hints.push("javascript typescript node frontend");
    }
    if root.join("index.html").exists() {
        hints.push("html css web frontend");
    }
    if root.join("pyproject.toml").exists() || root.join("requirements.txt").exists() {
        hints.push("python");
    }
    if root.join("Dockerfile").exists() {
        hints.push("docker container");
    }
    hints.join(" ")
}

fn load_workspace_directives(root: &Path, idf: &HashMap<String, f32>) -> Vec<IndexedEntry> {
    let mut out = Vec::new();
    let mut collect_doc = |id: String, raw: String| {
        let clean = clean_room_text(&raw);
        let tokens = tokenize(&clean);
        let mut tf: HashMap<String, usize> = HashMap::new();
        for tok in &tokens {
            *tf.entry(tok.clone()).or_insert(0) += 1;
        }
        let embedding = embed_tokens_idf(&tokens, idf);
        let rec = SkillRecord {
            id: id.clone(),
            name: id,
            category: "workspace".to_string(),
            description: String::new(),
            tags: Vec::new(),
            triggers: Vec::new(),
            source: "workspace".to_string(),
            body: clean,
        };
        out.push(IndexedEntry {
            record: rec,
            embedding,
            tf,
            doc_len: tokens.len() as f32,
        });
    };

    for dir in [root.join(".zeor").join("rules"), root.join(".zeor").join("guidelines")] {
        let Ok(rd) = fs::read_dir(dir) else {
            continue;
        };
        for entry in rd.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let Ok(raw) = fs::read_to_string(&path) else {
                continue;
            };
            let id = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("workspace-rule")
                .to_string();
            collect_doc(id, raw);
        }
    }

    for skill_root in [
        root.join(".agents").join("skills"),
        root.join(".claude").join("skills"),
        root.join(".zeor").join("skills"),
    ] {
        let Ok(rd) = fs::read_dir(skill_root) else {
            continue;
        };
        for entry in rd.flatten() {
            let dir = entry.path();
            if !dir.is_dir() || dir.join(".zeor-disabled").exists() {
                continue;
            }
            let md = dir.join("SKILL.md");
            if !md.is_file() {
                continue;
            }
            let Ok(raw) = fs::read_to_string(&md) else {
                continue;
            };
            let id = dir
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("workspace-skill")
                .to_string();
            collect_doc(id, raw);
        }
    }
    out
}
