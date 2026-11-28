# Constraints

Last reviewed: 2026-11-27

## Floor (always enforced)
- No new suppression comments: `@ts-ignore`, `@ts-expect-error`, `eslint-disable`, `#[allow(...)]` to silence real errors
- No unimplemented stubs: `todo!()`, `unimplemented!()`, `throw new Error("Not implemented")`, empty `catch {}`
- No skipped or deleted tests without an explicit reason
- No secrets or API keys hardcoded in source or printed in logs
- This file is never weakened to make a check pass

## Enforced with numbers
| Dimension | Rule | Checked by | Runs at |
|---|---|---|---|
| TypeScript | Zero type errors | `npm run typecheck` (`tsc --noEmit`) | every edit / task end |
| Rust tests | 100% pass | `cargo test --manifest-path src-tauri/Cargo.toml` | every backend slice |
| Rust lint | Zero warnings | `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets` | task end |
| Frontend tests | 100% pass | `npm run test` (`vitest run`) | every frontend slice |
| Production build | Clean bundle | `npm run build` | task end |
| Security | Workspace path confinement & key redaction tested | `cargo test --manifest-path src-tauri/Cargo.toml` | task end |
