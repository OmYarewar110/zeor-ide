# zeor-factory (Track 1: Coding Task Factory)

Headless Linux/Docker CLI extending `zeor-core` to generate **Innodata AI Hackathon Track 1** & **Harbor `0.25.x`** compliant coding benchmark tasks while keeping the Zeor IDE desktop application completely intact.

## CLI Usage

```bash
# 1. Configure AI provider credentials via environment variables only (never hardcoded):
export ZEOR_PROVIDER=openai        # or anthropic, gemini, nvidia_nim, openrouter, groq, deepseek
export OPENAI_API_KEY="sk-..."     # or matching provider env var

# 2. Generate 5 substantively distinct feature tasks from a clean base_commit:
zeor-factory generate \
  --repo-path /path/to/click \
  --repo-type click \
  --base-commit <40_char_sha> \
  --count 5 \
  --out-dir ./generated_tasks

# 3. Validate any generated Harbor 0.25.x dataset directory:
zeor-factory validate --tasks-dir ./generated_tasks --repo-type click --base-commit <40_char_sha>
```

## Starter Repository Allowlist
- `click` (`pallets/click` — default)
- `zod` (`colinhacks/zod`)
- `jsoncpp` (`open-source-parsers/jsoncpp`)

All other repositories and frameworks (Django, Flask, FastAPI, React, Java, Kotlin) are rejected by `compliance.rs`.

## Docker Build

```bash
docker build -f zeor-factory/Dockerfile -t zeor-factory .
docker run --rm -e OPENAI_API_KEY -v /path/to/repos:/repos -v $(pwd)/generated_tasks:/out zeor-factory \
  generate --repo-path /repos/click --repo-type click --base-commit <40_char_sha> --count 5 --out-dir /out
```
