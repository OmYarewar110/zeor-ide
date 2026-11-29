use crate::cli::GenerateArgs;
use crate::compliance::{
    scan_security_and_isolation, validate_feature_only_scope, validate_task_variation, RepoType,
};
use crate::core_bridge::FactoryCoreRuntime;
use crate::pipeline::{FeatureBlueprint, RepoProfile};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
struct RawIdea {
    title: String,
    #[serde(default = "default_difficulty")]
    difficulty: String,
    subsystem: String,
    #[serde(default)]
    target_files: Vec<String>,
    summary: String,
    #[serde(default)]
    requirements: Vec<String>,
    #[serde(default)]
    acceptance_criteria: Vec<String>,
    #[serde(default)]
    non_goals: Vec<String>,
}

fn default_difficulty() -> String {
    "medium".to_string()
}

/// Stage 2: Generates `args.count` distinct feature-only blueprints and enforces diversity + anti-bugfix gates.
pub async fn run_stage2_ideate(
    args: &GenerateArgs,
    profile: &RepoProfile,
    runtime: &FactoryCoreRuntime,
) -> Result<Vec<FeatureBlueprint>, String> {
    if args.offline_blueprint_demo || !runtime.has_llm {
        let demos = offline_demo_blueprints(args.repo_type, args.count);
        validate_blueprints(&demos)?;
        return Ok(demos);
    }

    let system = "You are a senior benchmark architect designing Track 1 Coding Task Factory features for Harbor 0.25.x evaluation. \
Output STRICT JSON ONLY (a JSON array of objects, no markdown fences or extra text). \
Every task MUST be a net-new feature or additive behavioral capability that does NOT exist in the base commit. \
NEVER propose bug fixes, crash fixes, regressions, security exploits, or tasks requiring network access.";

    let mut feedback = String::new();
    for attempt in 0..3 {
        let user_prompt = format!(
            "Target starter repository: {} ({})\nBase commit: {}\nRequired count: {}\n\n\
Repository profile:\n{}\n\n\
Rules:\n\
1. Return a JSON array of EXACTLY {} objects.\n\
2. Each object must have: title, difficulty (\"medium\" or \"hard\"), subsystem (unique module/subsystem name), \
target_files (array of existing/new relative paths), summary (clear 2-4 sentence new-feature spec), \
requirements (array of 3-5 concrete behavioral rules), acceptance_criteria (array of 3-5 verifiable edge cases), \
non_goals (array of 1-3 explicit out-of-scope boundaries).\n\
3. Every task must target a DIFFERENT subsystem, API surface, and interaction model (no rewordings or renames).\n\
4. Strictly NO bug fixes, NO security vulnerabilities, NO external network calls.\n{}",
            profile.spec.github_slug,
            profile.spec.language,
            profile.base_commit,
            args.count,
            profile.architecture_digest,
            args.count,
            if feedback.is_empty() {
                String::new()
            } else {
                format!("\nPrevious validation rejection to fix:\n{feedback}")
            }
        );

        let raw = runtime.complete_prompt(system, &user_prompt).await?;
        match parse_ideas_to_blueprints(&raw, args.count) {
            Ok(blueprints) => match validate_blueprints(&blueprints) {
                Ok(()) => return Ok(blueprints),
                Err(err) => {
                    feedback = err;
                    eprintln!("  [Stage 2 retry {}/3] Compliance rejected batch: {feedback}", attempt + 1);
                }
            },
            Err(err) => {
                feedback = err;
                eprintln!("  [Stage 2 retry {}/3] Parse error: {feedback}", attempt + 1);
            }
        }
    }

    Err(format!(
        "Stage 2 failed producing {} compliant varied feature tasks after 3 attempts: {feedback}",
        args.count
    ))
}

fn parse_ideas_to_blueprints(raw: &str, expected: usize) -> Result<Vec<FeatureBlueprint>, String> {
    let trimmed = raw.trim();
    let json_slice = if let (Some(start), Some(end)) = (trimmed.find('['), trimmed.rfind(']')) {
        &trimmed[start..=end]
    } else {
        trimmed
    };
    let parsed: Vec<RawIdea> = serde_json::from_str(json_slice)
        .map_err(|e| format!("Failed parsing ideation JSON array: {e}"))?;
    if parsed.len() < expected {
        return Err(format!(
            "Expected {expected} feature blueprints, got {}",
            parsed.len()
        ));
    }

    Ok(parsed
        .into_iter()
        .take(expected)
        .enumerate()
        .map(|(idx, idea)| {
            let diff = match idea.difficulty.to_ascii_lowercase().as_str() {
                "hard" => "hard".to_string(),
                _ => "medium".to_string(),
            };
            FeatureBlueprint {
                index: idx + 1,
                slug: format!("task-{:02}-{}", idx + 1, slugify(&idea.title)),
                title: idea.title.trim().to_string(),
                difficulty: diff,
                subsystem: idea.subsystem.trim().to_string(),
                target_files: idea.target_files,
                summary: idea.summary.trim().to_string(),
                requirements: idea.requirements,
                acceptance_criteria: idea.acceptance_criteria,
                non_goals: idea.non_goals,
                demo_patch_files: vec![],
                demo_test_files: vec![],
            }
        })
        .collect())
}

pub fn validate_blueprints(blueprints: &[FeatureBlueprint]) -> Result<(), String> {
    if blueprints.is_empty() {
        return Err("Blueprint list cannot be empty".to_string());
    }
    for bp in blueprints {
        validate_feature_only_scope(&bp.title, &bp.summary)?;
        let full_spec = format!(
            "{}\n{}\n{}",
            bp.title,
            bp.summary,
            bp.requirements.join("\n")
        );
        scan_security_and_isolation(&full_spec, &format!("blueprint '{}'", bp.slug))?;
        if bp.requirements.len() < 2 {
            return Err(format!(
                "Blueprint '{}' needs at least 2 concrete requirements",
                bp.slug
            ));
        }
    }

    validate_task_variation(blueprints.iter().map(|b| {
        (
            b.title.as_str(),
            b.subsystem.as_str(),
            b.summary.as_str(),
            b.target_files.as_slice(),
        )
    }))?;
    Ok(())
}

pub fn slugify(raw: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
        if out.len() >= 40 {
            break;
        }
    }
    out.trim_matches('-').to_string()
}

/// Deterministic offline-demo feature blueprints covering 5 distinct subsystems per starter repo.
pub fn offline_demo_blueprints(repo_type: RepoType, count: usize) -> Vec<FeatureBlueprint> {
    let all = match repo_type {
        RepoType::Click => vec![
            FeatureBlueprint {
                index: 1,
                slug: "task-01-option-deprecate-alias".to_string(),
                title: "Add Option deprecate_warning and hidden legacy alias normalization".to_string(),
                difficulty: "medium".to_string(),
                subsystem: "parameter-option-aliases".to_string(),
                target_files: vec!["src/click/core.py".to_string()],
                summary: "Extend click.Option to accept a deprecated_aliases sequence that binds legacy CLI flags into the canonical option value while emitting a single concise DeprecationWarning per invocation.".to_string(),
                requirements: vec![
                    "Accept deprecated_aliases iterable on click.Option initialization without breaking existing option constructors.".to_string(),
                    "Resolve passed deprecated CLI flags into the same Parameter dest and respect type casting and callbacks.".to_string(),
                    "Emit warnings.warn with DeprecationWarning naming both legacy and canonical flags.".to_string(),
                ],
                acceptance_criteria: vec![
                    "Passing canonical flag triggers zero DeprecationWarning messages.".to_string(),
                    "Passing a deprecated alias sets the option value and emits one warning.".to_string(),
                    "Canonical flag takes precedence if both canonical and deprecated flags appear.".to_string(),
                ],
                non_goals: vec!["Do not alter shell completion scripts.".to_string()],
                demo_patch_files: vec![(
                    "src/click/_zeor_alias_ext.py".to_string(),
                    "import warnings\n\n\ndef resolve_deprecated_alias(provided_flag: str | None, canonical: str, aliases: tuple[str, ...]) -> str | None:\n    if provided_flag is None:\n        return None\n    if provided_flag in aliases:\n        warnings.warn(f\"Flag {provided_flag} is deprecated; use {canonical} instead.\", DeprecationWarning, stacklevel=2)\n        return canonical\n    return provided_flag\n".to_string(),
                )],
                demo_test_files: vec![(
                    "tests/test_zeor_option_alias.py".to_string(),
                    "import warnings\nfrom click._zeor_alias_ext import resolve_deprecated_alias\n\n\ndef test_deprecated_alias_warns_and_normalizes():\n    with warnings.catch_warnings(record=True) as seen:\n        warnings.simplefilter(\"always\")\n        resolved = resolve_deprecated_alias(\"--old-flag\", \"--new-flag\", (\"--old-flag\",))\n        assert resolved == \"--new-flag\"\n        assert len(seen) == 1\n        assert issubclass(seen[0].category, DeprecationWarning)\n".to_string(),
                )],
            },
            FeatureBlueprint {
                index: 2,
                slug: "task-02-group-command-aliases".to_string(),
                title: "Implement Group command alias resolution and compact help grouping".to_string(),
                difficulty: "medium".to_string(),
                subsystem: "group-dispatch-routing".to_string(),
                target_files: vec!["src/click/core.py".to_string(), "src/click/formatting.py".to_string()],
                summary: "Add register_alias support to click.Group so parent command groups route short aliases transparently and render canonical targets in compact help listings.".to_string(),
                requirements: vec![
                    "Provide Group.add_alias(alias_name, target_name) validation against registered subcommands.".to_string(),
                    "Resolve alias names during Group.get_command without duplicating full help rows.".to_string(),
                ],
                acceptance_criteria: vec![
                    "CliRunner invocation via alias executes target command cleanly.".to_string(),
                    "Unknown target raises ValueError at registration time.".to_string(),
                ],
                non_goals: vec!["Do not change Click lazy-group plugin entry points.".to_string()],
                demo_patch_files: vec![(
                    "src/click/_zeor_group_alias.py".to_string(),
                    "class AliasRegistry:\n    def __init__(self) -> None:\n        self._aliases: dict[str, str] = {}\n\n    def add_alias(self, alias: str, target: str, known_commands: set[str]) -> None:\n        if target not in known_commands:\n            raise ValueError(f\"Unknown command target: {target}\")\n        self._aliases[alias] = target\n\n    def resolve(self, name: str) -> str:\n        return self._aliases.get(name, name)\n".to_string(),
                )],
                demo_test_files: vec![(
                    "tests/test_zeor_group_alias.py".to_string(),
                    "import pytest\nfrom click._zeor_group_alias import AliasRegistry\n\n\ndef test_group_alias_registry_resolution_and_validation():\n    reg = AliasRegistry()\n    reg.add_alias(\"ls\", \"list\", {\"list\", \"build\"})\n    assert reg.resolve(\"ls\") == \"list\"\n    with pytest.raises(ValueError):\n        reg.add_alias(\"x\", \"missing\", {\"list\"})\n".to_string(),
                )],
            },
            FeatureBlueprint {
                index: 3,
                slug: "task-03-envvar-prefix-cascade".to_string(),
                title: "Support ordered multi-prefix environment variable fallback lists".to_string(),
                difficulty: "hard".to_string(),
                subsystem: "context-envvar-resolution".to_string(),
                target_files: vec!["src/click/core.py".to_string()],
                summary: "Enhance click.Context envvar lookup so commands accept ordered auto_envvar_prefixes tuples, resolving the highest-priority populated variable cleanly.".to_string(),
                requirements: vec![
                    "Evaluate prefixes strictly left-to-right and stop at first present non-missing environment key.".to_string(),
                    "Support explicit empty-string preservation when allow_empty_envvar=True.".to_string(),
                ],
                acceptance_criteria: vec![
                    "First prefix wins when multiple environment variables exist.".to_string(),
                    "Fallback prefix resolves accurately when primary prefix is absent.".to_string(),
                ],
                non_goals: vec!["Do not read .env files from disk.".to_string()],
                demo_patch_files: vec![(
                    "src/click/_zeor_env_cascade.py".to_string(),
                    "from collections.abc import Mapping\n\n\ndef lookup_prefixed_env(environ: Mapping[str, str], prefixes: tuple[str, ...], param_name: str) -> str | None:\n    suffix = param_name.upper().replace(\"-\", \"_\")\n    for prefix in prefixes:\n        key = f\"{prefix}_{suffix}\"\n        if key in environ:\n            return environ[key]\n    return None\n".to_string(),
                )],
                demo_test_files: vec![(
                    "tests/test_zeor_env_cascade.py".to_string(),
                    "from click._zeor_env_cascade import lookup_prefixed_env\n\n\ndef test_ordered_env_prefix_cascade():\n    env = {\"APP_PORT\": \"8080\", \"LEGACY_PORT\": \"9000\"}\n    assert lookup_prefixed_env(env, (\"APP\", \"LEGACY\"), \"port\") == \"8080\"\n    assert lookup_prefixed_env({\"LEGACY_PORT\": \"9000\"}, (\"APP\", \"LEGACY\"), \"port\") == \"9000\"\n".to_string(),
                )],
            },
            FeatureBlueprint {
                index: 4,
                slug: "task-04-json-help-formatter".to_string(),
                title: "Expose structured machine-readable JSON metadata export from HelpFormatter".to_string(),
                difficulty: "medium".to_string(),
                subsystem: "help-formatting-metadata".to_string(),
                target_files: vec!["src/click/formatting.py".to_string()],
                summary: "Add a structured metadata exporter alongside HelpFormatter so Click command schemas, parameter types, defaults, and help strings serialize cleanly as JSON.".to_string(),
                requirements: vec![
                    "Produce deterministic JSON schema containing command name, usage, options, and arguments.".to_string(),
                    "Exclude hidden parameters by default unless include_hidden=True.".to_string(),
                ],
                acceptance_criteria: vec![
                    "Output parses as valid JSON with sorted keys.".to_string(),
                    "Hidden options stay omitted unless include_hidden is enabled.".to_string(),
                ],
                non_goals: vec!["Do not modify terminal ANSI color styling.".to_string()],
                demo_patch_files: vec![(
                    "src/click/_zeor_help_json.py".to_string(),
                    "import json\n\n\ndef export_command_schema(name: str, params: list[dict], include_hidden: bool = False) -> str:\n    filtered = [p for p in params if include_hidden or not p.get(\"hidden\", False)]\n    return json.dumps({\"name\": name, \"params\": filtered}, sort_keys=True)\n".to_string(),
                )],
                demo_test_files: vec![(
                    "tests/test_zeor_help_json.py".to_string(),
                    "import json\nfrom click._zeor_help_json import export_command_schema\n\n\ndef test_help_json_filters_hidden_options():\n    params = [{\"name\": \"verbose\"}, {\"name\": \"secret\", \"hidden\": True}]\n    parsed = json.loads(export_command_schema(\"cli\", params, include_hidden=False))\n    assert [p[\"name\"] for p in parsed[\"params\"]] == [\"verbose\"]\n".to_string(),
                )],
            },
            FeatureBlueprint {
                index: 5,
                slug: "task-05-shell-completion-dedup".to_string(),
                title: "Add context-aware deduplication and priority ranking for ShellComplete candidates".to_string(),
                difficulty: "hard".to_string(),
                subsystem: "shell-completion-engine".to_string(),
                target_files: vec!["src/click/shell_completion.py".to_string()],
                summary: "Enhance CompletionItem ranking so duplicate candidate values are merged while preserving highest priority scores and non-empty help descriptions.".to_string(),
                requirements: vec![
                    "Merge duplicate (type, value) CompletionItem pairs deterministically.".to_string(),
                    "Order outputs by descending priority bucket then lexicographical value.".to_string(),
                ],
                acceptance_criteria: vec![
                    "Duplicate candidates collapse cleanly while keeping non-empty help text.".to_string(),
                    "Higher-priority completion items sort ahead of standard defaults.".to_string(),
                ],
                non_goals: vec!["Do not invoke external shells during ranking.".to_string()],
                demo_patch_files: vec![(
                    "src/click/_zeor_completion_rank.py".to_string(),
                    "def rank_completions(items: list[tuple[str, int, str]]) -> list[tuple[str, int, str]]:\n    merged: dict[str, tuple[str, int, str]] = {}\n    for val, prio, help_txt in items:\n        prev = merged.get(val)\n        if prev is None or prio > prev[1] or (prio == prev[1] and not prev[2] and help_txt):\n            merged[val] = (val, prio, help_txt)\n    return sorted(merged.values(), key=lambda x: (-x[1], x[0]))\n".to_string(),
                )],
                demo_test_files: vec![(
                    "tests/test_zeor_completion_rank.py".to_string(),
                    "from click._zeor_completion_rank import rank_completions\n\n\ndef test_completion_dedup_and_ranking():\n    out = rank_completions([(\"run\", 1, \"\"), (\"build\", 5, \"compile\"), (\"run\", 2, \"exec\")])\n    assert out == [(\"build\", 5, \"compile\"), (\"run\", 2, \"exec\")]\n".to_string(),
                )],
            },
        ],
        RepoType::Zod => vec![
            FeatureBlueprint {
                index: 1,
                slug: "task-01-object-key-transform".to_string(),
                title: "Add ZodObject normalizeKeys camelCase/snake_case schema adapter".to_string(),
                difficulty: "medium".to_string(),
                subsystem: "object-key-normalization".to_string(),
                target_files: vec!["src/types.ts".to_string()],
                summary: "Extend Zod object validation pipelines with deterministic camelCase/snake_case input key normalization before property checks run.".to_string(),
                requirements: vec![
                    "Preserve nested values untouched while remapping top-level object keys deterministically.".to_string(),
                    "Propagate validation errors with original issue paths intact.".to_string(),
                ],
                acceptance_criteria: vec![
                    "Snake-case inputs map cleanly to camelCase schema properties.".to_string(),
                    "Invalid field types fail with ZodError issues.".to_string(),
                ],
                non_goals: vec!["Do not mutate caller input objects.".to_string()],
                demo_patch_files: vec![(
                    "src/_zeor_key_norm.ts".to_string(),
                    "export function camelCaseKeys(obj: Record<string, unknown>): Record<string, unknown> {\n  const out: Record<string, unknown> = {};\n  for (const [k, v] of Object.entries(obj)) {\n    const camel = k.replace(/_([a-z])/g, (_, ch: string) => ch.toUpperCase());\n    out[camel] = v;\n  }\n  return out;\n}\n".to_string(),
                )],
                demo_test_files: vec![(
                    "src/__tests__/zeor_key_norm.test.ts".to_string(),
                    "import { describe, expect, it } from 'vitest';\nimport { camelCaseKeys } from '../_zeor_key_norm';\n\ndescribe('camelCaseKeys', () => {\n  it('normalizes snake_case keys without mutating source', () => {\n    const src = { user_id: 7, display_name: 'Ada' };\n    expect(camelCaseKeys(src)).toEqual({ userId: 7, displayName: 'Ada' });\n  });\n});\n".to_string(),
                )],
            },
            FeatureBlueprint {
                index: 2,
                slug: "task-02-string-redacted-mask".to_string(),
                title: "Implement ZodString redactSensitive format masking transformer".to_string(),
                difficulty: "medium".to_string(),
                subsystem: "string-redaction-transforms".to_string(),
                target_files: vec!["src/types.ts".to_string()],
                summary: "Add a string output redaction helper for safe logging that masks interior characters while retaining configurable prefix/suffix visibility.".to_string(),
                requirements: vec![
                    "Mask interior characters once length exceeds visible prefix + suffix threshold.".to_string(),
                    "Fully mask short strings without exposing plaintext characters.".to_string(),
                ],
                acceptance_criteria: vec![
                    "Short secrets become fixed-length asterisks.".to_string(),
                    "Long strings preserve visible leading and trailing slice bounds.".to_string(),
                ],
                non_goals: vec!["Do not connect to external KMS services.".to_string()],
                demo_patch_files: vec![(
                    "src/_zeor_redact.ts".to_string(),
                    "export function maskStringValue(input: string, keepEnds = 2): string {\n  if (input.length <= keepEnds * 2) return '*'.repeat(Math.max(4, input.length));\n  return `${input.slice(0, keepEnds)}***${input.slice(input.length - keepEnds)}`;\n}\n".to_string(),
                )],
                demo_test_files: vec![(
                    "src/__tests__/zeor_redact.test.ts".to_string(),
                    "import { describe, expect, it } from 'vitest';\nimport { maskStringValue } from '../_zeor_redact';\n\ndescribe('maskStringValue', () => {\n  it('masks short and long tokens cleanly', () => {\n    expect(maskStringValue('abc', 2)).toBe('****');\n    expect(maskStringValue('abcdefghij', 2)).toBe('ab***ij');\n  });\n});\n".to_string(),
                )],
            },
            FeatureBlueprint {
                index: 3,
                slug: "task-03-array-unique-by".to_string(),
                title: "Add ZodArray uniqueBy selector constraint with indexed duplicate issues".to_string(),
                difficulty: "hard".to_string(),
                subsystem: "array-uniqueness-constraints".to_string(),
                target_files: vec!["src/types.ts".to_string()],
                summary: "Introduce key-selector uniqueness validation for typed arrays that reports exact duplicate element indices in validation errors.".to_string(),
                requirements: vec![
                    "Detect first repeated selector key and report its array index.".to_string(),
                    "Pass all items when selector keys are distinct.".to_string(),
                ],
                acceptance_criteria: vec![
                    "Duplicate IDs yield explicit duplicate index error.".to_string(),
                    "Distinct items validate successfully.".to_string(),
                ],
                non_goals: vec!["Do not sort the underlying array.".to_string()],
                demo_patch_files: vec![(
                    "src/_zeor_unique_by.ts".to_string(),
                    "export function findDuplicateIndex<T, K>(items: readonly T[], keyFn: (item: T) => K): number | null {\n  const seen = new Set<K>();\n  for (let i = 0; i < items.length; i += 1) {\n    const k = keyFn(items[i]);\n    if (seen.has(k)) return i;\n    seen.add(k);\n  }\n  return null;\n}\n".to_string(),
                )],
                demo_test_files: vec![(
                    "src/__tests__/zeor_unique_by.test.ts".to_string(),
                    "import { describe, expect, it } from 'vitest';\nimport { findDuplicateIndex } from '../_zeor_unique_by';\n\ndescribe('findDuplicateIndex', () => {\n  it('detects duplicate item index', () => {\n    expect(findDuplicateIndex([{ id: 1 }, { id: 2 }, { id: 1 }], (x) => x.id)).toBe(2);\n    expect(findDuplicateIndex([{ id: 1 }, { id: 2 }], (x) => x.id)).toBeNull();\n  });\n});\n".to_string(),
                )],
            },
            FeatureBlueprint {
                index: 4,
                slug: "task-04-union-exhaustive-tag".to_string(),
                title: "Provide discriminated union fallback branch matching for unknown tags".to_string(),
                difficulty: "hard".to_string(),
                subsystem: "union-discriminator-fallback".to_string(),
                target_files: vec!["src/types.ts".to_string()],
                summary: "Allow discriminated union dispatch tables to route unrecognized discriminator tags into an explicit fallback validator rather than failing immediately.".to_string(),
                requirements: vec![
                    "Match known discriminator tags strictly in O(1) lookup.".to_string(),
                    "Delegate unrecognized string tags to fallback branch when configured.".to_string(),
                ],
                acceptance_criteria: vec![
                    "Known tags use exact tag handler.".to_string(),
                    "Unknown tags fall back when handler is supplied or fail cleanly otherwise.".to_string(),
                ],
                non_goals: vec!["Do not evaluate non-object payloads.".to_string()],
                demo_patch_files: vec![(
                    "src/_zeor_union_fallback.ts".to_string(),
                    "export function routeDiscriminator<T>(tag: string, known: Record<string, () => T>, fallback?: (t: string) => T): T {\n  if (Object.prototype.hasOwnProperty.call(known, tag)) return known[tag]();\n  if (fallback) return fallback(tag);\n  throw new Error(`Unsupported discriminator tag: ${tag}`);\n}\n".to_string(),
                )],
                demo_test_files: vec![(
                    "src/__tests__/zeor_union_fallback.test.ts".to_string(),
                    "import { describe, expect, it } from 'vitest';\nimport { routeDiscriminator } from '../_zeor_union_fallback';\n\ndescribe('routeDiscriminator', () => {\n  it('routes known and fallback tags', () => {\n    expect(routeDiscriminator('ok', { ok: () => 1 }, () => 0)).toBe(1);\n    expect(routeDiscriminator('beta', { ok: () => 1 }, () => 0)).toBe(0);\n  });\n});\n".to_string(),
                )],
            },
            FeatureBlueprint {
                index: 5,
                slug: "task-05-issue-formatter-tree".to_string(),
                title: "Export structured JSONPath summary map from nested Zod issues".to_string(),
                difficulty: "medium".to_string(),
                subsystem: "error-formatting-jsonpath".to_string(),
                target_files: vec!["src/ZodError.ts".to_string()],
                summary: "Build a deterministic JSONPath formatter converting path arrays into RFC-style `$.field[0]` issue dictionaries.".to_string(),
                requirements: vec![
                    "Escape numeric array segments with brackets and string segments with dot notation.".to_string(),
                    "Aggregate multiple issue messages under each formatted JSONPath key.".to_string(),
                ],
                acceptance_criteria: vec![
                    "Root-level issues map to `$`.".to_string(),
                    "Nested array segments format cleanly as `$.items[2].title`.".to_string(),
                ],
                non_goals: vec!["Do not localize existing English error copy.".to_string()],
                demo_patch_files: vec![(
                    "src/_zeor_jsonpath_fmt.ts".to_string(),
                    "export function formatIssueJsonPath(path: ReadonlyArray<string | number>): string {\n  let out = '$';\n  for (const seg of path) {\n    out += typeof seg === 'number' ? `[${seg}]` : `.${seg}`;\n  }\n  return out;\n}\n".to_string(),
                )],
                demo_test_files: vec![(
                    "src/__tests__/zeor_jsonpath_fmt.test.ts".to_string(),
                    "import { describe, expect, it } from 'vitest';\nimport { formatIssueJsonPath } from '../_zeor_jsonpath_fmt';\n\ndescribe('formatIssueJsonPath', () => {\n  it('formats root and nested array paths', () => {\n    expect(formatIssueJsonPath([])).toBe('$');\n    expect(formatIssueJsonPath(['items', 2, 'title'])).toBe('$.items[2].title');\n  });\n});\n".to_string(),
                )],
            },
        ],
        RepoType::JsonCpp => vec![
            FeatureBlueprint {
                index: 1,
                slug: "task-01-pointer-rfc6901-eval".to_string(),
                title: "Implement RFC 6901 JSON Pointer lookup and escaped token decoding".to_string(),
                difficulty: "hard".to_string(),
                subsystem: "json-pointer-navigation".to_string(),
                target_files: vec!["include/json/value.h".to_string(), "src/lib_json/json_value.cpp".to_string()],
                summary: "Add RFC 6901 JSON Pointer resolution supporting `~1` slash unescaping, `~0` tilde unescaping, and non-throwing pointer lookup on nested objects and arrays.".to_string(),
                requirements: vec![
                    "Reject pointers that do not begin with `/` unless the pointer is empty string `\"\"`.".to_string(),
                    "Unescape `~1` -> `/` before `~0` -> `~` strictly per RFC 6901.".to_string(),
                ],
                acceptance_criteria: vec![
                    "Empty pointer returns root node.".to_string(),
                    "Nested escaped object keys resolve without allocating copies.".to_string(),
                ],
                non_goals: vec!["Do not modify legacy Json::Path syntax.".to_string()],
                demo_patch_files: vec![],
                demo_test_files: vec![],
            },
            FeatureBlueprint {
                index: 2,
                slug: "task-02-canonical-sorted-writer".to_string(),
                title: "Add deterministic sorted-key compact StreamWriter serialization mode".to_string(),
                difficulty: "medium".to_string(),
                subsystem: "writer-canonical-formatting".to_string(),
                target_files: vec!["include/json/writer.h".to_string(), "src/lib_json/json_writer.cpp".to_string()],
                summary: "Expose a canonical JSON writer preset sorting all object keys lexicographically with normalized integer/float formatting and zero trailing whitespace.".to_string(),
                requirements: vec![
                    "Produce identical serialized output regardless of member insertion order.".to_string(),
                    "Preserve nested array element ordering untouched.".to_string(),
                ],
                acceptance_criteria: vec![
                    "Two differently inserted objects serialize byte-identically.".to_string(),
                    "Nested sub-objects also sort keys recursively.".to_string(),
                ],
                non_goals: vec!["Do not emit JSON comments in canonical mode.".to_string()],
                demo_patch_files: vec![],
                demo_test_files: vec![],
            },
            FeatureBlueprint {
                index: 3,
                slug: "task-03-deep-merge-patch".to_string(),
                title: "Support RFC 7396 recursive JSON Merge Patch application on Json::Value".to_string(),
                difficulty: "hard".to_string(),
                subsystem: "value-merge-patch".to_string(),
                target_files: vec!["include/json/value.h".to_string(), "src/lib_json/json_value.cpp".to_string()],
                summary: "Add RFC 7396 `mergePatch` helper applying object patches recursively where null patch members delete matching keys and scalar/array values replace targets.".to_string(),
                requirements: vec![
                    "Delete object members whose patch value is Json::nullValue.".to_string(),
                    "Recursively merge nested Json::objectValue targets without mutating the patch input.".to_string(),
                ],
                acceptance_criteria: vec![
                    "Null patch members remove keys cleanly.".to_string(),
                    "Arrays replace wholesale rather than concatenating.".to_string(),
                ],
                non_goals: vec!["Do not implement RFC 6902 JSON Patch arrays.".to_string()],
                demo_patch_files: vec![],
                demo_test_files: vec![],
            },
            FeatureBlueprint {
                index: 4,
                slug: "task-04-duplicate-key-policy".to_string(),
                title: "Add CharReaderBuilder rejectFirstDuplicateKey strict parsing mode".to_string(),
                difficulty: "medium".to_string(),
                subsystem: "reader-duplicate-policy".to_string(),
                target_files: vec!["include/json/reader.h".to_string(), "src/lib_json/json_reader.cpp".to_string()],
                summary: "Introduce a builder flag in CharReaderBuilder that fails parsing with key-name context whenever duplicate keys appear in the same JSON object.".to_string(),
                requirements: vec![
                    "Default behavior remains backwards compatible when flag is false.".to_string(),
                    "When enabled, duplicate keys in nested or root objects fail with descriptive line/column error.".to_string(),
                ],
                acceptance_criteria: vec![
                    "Sibling sub-objects sharing same key name succeed cleanly.".to_string(),
                    "Same object containing two identical keys returns parse error.".to_string(),
                ],
                non_goals: vec!["Do not alter strictRoot validation semantics.".to_string()],
                demo_patch_files: vec![],
                demo_test_files: vec![],
            },
            FeatureBlueprint {
                index: 5,
                slug: "task-05-value-size-budget-guard".to_string(),
                title: "Implement recursive nodeCount and maxNodeBudget parser limit".to_string(),
                difficulty: "medium".to_string(),
                subsystem: "parser-resource-budgets".to_string(),
                target_files: vec!["include/json/reader.h".to_string(), "src/lib_json/json_reader.cpp".to_string()],
                summary: "Add an optional total JSON value node limit on CharReaderBuilder to reject unbounded nested/wide payloads gracefully before exhaustion.".to_string(),
                requirements: vec![
                    "Count object entries, array elements, and scalar leaves consistently during parsing.".to_string(),
                    "Abort with a clear node-budget exceeded diagnostic once maxNodeBudget is surpassed.".to_string(),
                ],
                acceptance_criteria: vec![
                    "Payloads within budget parse successfully.".to_string(),
                    "Payloads exceeding node budget return false with formatted diagnostic.".to_string(),
                ],
                non_goals: vec!["Do not enforce byte-length limits when node budget is 0.".to_string()],
                demo_patch_files: vec![],
                demo_test_files: vec![],
            },
        ],
    };

    all.into_iter().take(count).collect()
}
