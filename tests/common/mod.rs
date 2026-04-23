// Integration-test helpers. Rust compiles each `tests/*.rs` as a separate
// binary, so any helper not used by a given binary triggers dead-code warnings
// there — silence the whole module rather than sprinkling per-fn attributes.
#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};

/// Creates the `.smithers/` directory structure inside `root`.
pub fn create_smithers_dir(root: &Path) -> PathBuf {
    let sd = root.join(".smithers");
    fs::create_dir_all(sd.join("agents")).unwrap();
    fs::create_dir_all(sd.join("loops")).unwrap();
    fs::create_dir_all(sd.join("hooks")).unwrap();
    sd
}

/// Writes a `config.toml` with a custom backend named "mock" that
/// delegates to the given `backend_command` script.
pub fn write_config(smithers_dir: &Path, backend_command: &str, max_retries: u32) {
    let content = format!(
        r#"max_retries = {max_retries}

[backend]
name = "mock"

[backend.custom.mock]
command = "{backend_command}"
"#
    );
    fs::write(smithers_dir.join("config.toml"), content).unwrap();
}

/// Writes a `config.toml` with a built-in backend name (e.g. "opencode",
/// "gemini", "codex") and no custom backend definitions.
pub fn write_builtin_config(smithers_dir: &Path, backend_name: &str, max_retries: u32) {
    let content = format!(
        r#"max_retries = {max_retries}

[backend]
name = "{backend_name}"
"#
    );
    fs::write(smithers_dir.join("config.toml"), content).unwrap();
}

/// Writes an agent `.md` file into `smithers_dir/agents/<name>.md`.
pub fn write_agent(smithers_dir: &Path, name: &str, outputs: &[(&str, &str)]) {
    let mut yaml = String::new();
    for (k, v) in outputs {
        yaml.push_str(&format!("  {k}: \"{v}\"\n"));
    }
    let content = format!(
        "---\nname: {name}\ndescription: A test agent\noutputs:\n{yaml}---\n\nYou are a test agent.\n"
    );
    fs::write(
        smithers_dir.join("agents").join(format!("{name}.md")),
        content,
    )
    .unwrap();
}

/// Writes a loop `.toml` file into `smithers_dir/loops/<name>.toml`.
pub fn write_loop_toml(smithers_dir: &Path, name: &str, content: &str) {
    fs::write(
        smithers_dir.join("loops").join(format!("{name}.toml")),
        content,
    )
    .unwrap();
}

/// Writes an executable hook script into `smithers_dir/hooks/<name>`.
#[cfg(unix)]
pub fn write_hook(smithers_dir: &Path, name: &str, body: &str) {
    use std::os::unix::fs::PermissionsExt;
    let path = smithers_dir.join("hooks").join(name);
    fs::write(&path, format!("#!/bin/bash\n{body}")).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
}

/// Writes an executable bash script at `dir/<name>` and returns its path.
#[cfg(unix)]
pub fn write_script(dir: &Path, name: &str, body: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let path = dir.join(name);
    fs::write(&path, format!("#!/bin/bash\n{body}")).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    path
}
