# Task 03: Config Parsing

## Status: Pending

## Description

Implement parsing of `.smithers/config.toml` into typed Rust structs.

## Dependencies

- Task 01 (Project Scaffolding)
- Task 02 (Error Types)

## Design References

- DESIGN.md Section 4.1 (Config)
- PRD: Backend Configuration section

## Deliverables

### 1. `src/config/config.rs` — `Config`

```rust
#[derive(Deserialize)]
pub struct Config {
    pub backend: BackendConfig,
    #[serde(default = "default_max_retries")]
    pub max_retries: u32,
}

fn default_max_retries() -> u32 { 5 }
```

### 2. `src/config/backend_config.rs` — `BackendConfig`

```rust
#[derive(Deserialize)]
pub struct BackendConfig {
    pub default: String,
    #[serde(flatten)]
    pub backends: HashMap<String, BackendDef>,
}
```

`#[serde(flatten)]` merges remaining keys into `backends`, allowing `[backend.claude]` sections in TOML while `default` lives at `[backend]` level.

### 3. `src/config/backend_def.rs` — `BackendDef`

```rust
#[derive(Deserialize)]
pub struct BackendDef {
    pub command: String,
    pub args: Vec<String>,
    #[serde(default)]
    pub output_format: Option<OutputFormat>,
    #[serde(default = "default_streaming")]
    pub streaming: bool,
}

fn default_streaming() -> bool { true }
```

### 4. `src/config/output_format.rs` — `OutputFormat`

```rust
#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "lowercase")]
pub enum OutputFormat {
    Acp,
    Json,
    Text,
}
```

### 5. `src/config/load.rs` — `load_config`

```rust
pub fn load_config(smithers_dir: &Path) -> Result<Config, ConfigError>
```

Reads `<smithers_dir>/config.toml`, parses it, returns the typed config.

### 6. `src/config/mod.rs`

Re-export all public types.

## Tests (unit, inline `#[cfg(test)]`)

- Parse a valid config TOML with one backend — verify all fields
- Parse config with multiple backends — verify `backends` map
- Parse config with omitted `output_format` — verify it's `None`
- Parse config with `output_format = "text"` — verify `Some(OutputFormat::Text)`
- Parse config with omitted `streaming` — verify default `true`
- Parse config with `streaming = false` — verify `false`
- Parse config with omitted `max_retries` — verify default `5`
- Parse config with `max_retries = 10` — verify `10`
- Malformed TOML returns `ConfigError::Parse`

## Verification

1. `cargo test` — all tests pass
2. `cargo clippy` — no warnings
3. `cargo fmt --check` — formatted

## Commit

After all tests pass:

```
git add <changed files>
git commit -m 'feat(config): implement config.toml parsing'
git push
```

Follow [Conventional Commits](https://www.conventionalcommits.org/) format.

## Notes

- The `#[serde(flatten)]` caveat: a backend named `"default"` conflicts with the `default` field. TOML rejects it at parse time. Validation (Task 13, check #14) adds a defensive check with a clearer error.
