//! Integration coverage for caveman-mode resolution, prompt injection, and
//! validation. Uses a mock backend script that captures both the prompt
//! (stdin) and the argv list so we can assert that the `caveman` key never
//! leaks into backend command-line flags.

mod common;

use std::fs;
use std::path::{Path, PathBuf};

use smithers::config::load_config;
use smithers::engine;
use smithers::error::ValidationError;
use smithers::validation::validate;
use smithers::workflow::load_workflow;
use tempfile::{tempdir, TempDir};

// ── Mock backend ────────────────────────────────────────────────────

/// Writes a mock backend script that captures stdin (the prompt) to its first
/// argument, argv (the remaining positional args) to its second argument, and
/// emits `PASS` on stdout.
fn write_capture_backend(tmp: &Path) -> PathBuf {
    common::write_script(
        tmp,
        "mock-capture.sh",
        r#"PROMPT_FILE="$1"
ARGV_FILE="$2"
shift 2
cat > "$PROMPT_FILE"
: > "$ARGV_FILE"
for arg in "$@"; do
    printf '%s\n' "$arg" >> "$ARGV_FILE"
done
echo PASS
"#,
    )
}

/// Writes a `config.toml` whose mock backend pre-pends `invariant_args` so
/// the capture script receives the prompt-file and argv-file paths first.
fn write_capture_config(
    smithers_dir: &Path,
    backend_command: &str,
    prompt_file: &Path,
    argv_file: &Path,
    backend_extra: &str,
) {
    let content = format!(
        r#"max_retries = 2

[backend]
name = "mock"
{backend_extra}
[backend.custom.mock]
command = "{backend_command}"
invariant_args = ["{prompt}", "{argv}"]
"#,
        prompt = prompt_file.display(),
        argv = argv_file.display(),
    );
    fs::write(smithers_dir.join("config.toml"), content).unwrap();
}

/// Builds a single-step workflow with the given per-step `[steps.x.backend]`
/// table appended verbatim (may be empty).
fn write_single_step_workflow(smithers_dir: &Path, step_backend_block: &str) {
    common::write_agent(smithers_dir, "greeter", &[("PASS", "done")]);
    let content = format!(
        r#"name = "simple"
entry = "greet"
max_iterations = 5

[steps.greet]
agent = "agents/greeter.md"

[steps.greet.transitions]
PASS = "LOOP_COMPLETE"
{step_backend_block}
"#
    );
    common::write_loop_toml(smithers_dir, "simple", &content);
}

/// Convenience wrapper: set up a capture backend + single-step workflow,
/// run the engine once, and return `(prompt, argv_lines)` for assertions.
async fn run_capture(
    global_caveman: Option<&str>,
    step_caveman: Option<&str>,
) -> (String, Vec<String>) {
    let tmp = Box::leak(Box::new(tempdir().unwrap()));
    let sd = common::create_smithers_dir(tmp.path());
    let backend = write_capture_backend(tmp.path());
    let prompt_file = tmp.path().join("prompt.txt");
    let argv_file = tmp.path().join("argv.txt");

    let global_block = match global_caveman {
        Some(v) => format!("caveman = \"{v}\"\n"),
        None => String::new(),
    };
    write_capture_config(
        &sd,
        backend.to_str().unwrap(),
        &prompt_file,
        &argv_file,
        &global_block,
    );

    let step_backend_block = match step_caveman {
        Some(v) => format!("\n[steps.greet.backend]\ncaveman = \"{v}\"\n"),
        None => String::new(),
    };
    write_single_step_workflow(&sd, &step_backend_block);

    let config = load_config(&sd).unwrap();
    let workflow = load_workflow(&sd.join("loops/simple.toml")).unwrap();
    let vr = validate(&config, &workflow, &sd, None);
    assert!(!vr.has_errors(), "unexpected validation errors: {vr}");

    engine::run(&workflow, &config, &sd, "feat", "Do it", None)
        .await
        .expect("engine run");

    let prompt = fs::read_to_string(&prompt_file).unwrap();
    let argv_lines: Vec<String> = fs::read_to_string(&argv_file)
        .unwrap()
        .lines()
        .map(|l| l.to_string())
        .collect();
    (prompt, argv_lines)
}

// ── Scenarios ───────────────────────────────────────────────────────

#[tokio::test]
#[cfg(unix)]
async fn no_caveman_omits_response_style_section() {
    let (prompt, _argv) = run_capture(None, None).await;
    assert!(!prompt.contains("## Response Style"));
}

#[tokio::test]
#[cfg(unix)]
async fn global_caveman_applies_to_step() {
    let (prompt, argv) = run_capture(Some("lite"), None).await;
    assert!(prompt.contains("## Response Style"));
    assert!(prompt.contains("full sentences")); // lite-level distinguishing token
                                                // `caveman` must never appear in argv.
    assert!(
        !argv.iter().any(|a| a == "--caveman" || a == "caveman"),
        "caveman leaked into argv: {argv:?}"
    );
}

#[tokio::test]
#[cfg(unix)]
async fn step_override_wins_over_global() {
    let (prompt, _argv) = run_capture(Some("lite"), Some("ultra")).await;
    assert!(prompt.contains("Abbreviate")); // ultra token
    assert!(!prompt.contains("full sentences")); // lite token
}

#[tokio::test]
#[cfg(unix)]
async fn step_off_disables_global() {
    let (prompt, _argv) = run_capture(Some("full"), Some("off")).await;
    assert!(!prompt.contains("## Response Style"));
}

#[tokio::test]
#[cfg(unix)]
async fn caveman_not_in_argv_across_levels() {
    for level in [
        "lite",
        "full",
        "ultra",
        "wenyan-lite",
        "wenyan-full",
        "wenyan-ultra",
    ] {
        let (_prompt, argv) = run_capture(Some(level), None).await;
        assert!(
            !argv.iter().any(|a| a.contains("caveman")),
            "level {level}: argv leaks 'caveman': {argv:?}"
        );
        assert!(
            !argv.iter().any(|a| a == level),
            "level {level}: argv leaks the level value: {argv:?}"
        );
    }
}

#[tokio::test]
#[cfg(unix)]
async fn all_six_levels_inject_distinguishing_token() {
    let cases: &[(&str, &str)] = &[
        ("lite", "full sentences"),
        ("full", "smart caveman"),
        ("ultra", "Abbreviate"),
        ("wenyan-lite", "之"),
        ("wenyan-full", "文言文"),
        ("wenyan-ultra", "極簡"),
    ];
    for (level, token) in cases {
        let (prompt, _argv) = run_capture(Some(level), None).await;
        assert!(
            prompt.contains(token),
            "level {level} prompt missing token '{token}'"
        );
    }
}

// ── Pass-through: `params.caveman` is not reserved ──────────────────
//
// Regression guard for review-3: with caveman promoted to a typed field,
// `[backend.params].caveman` is no longer swallowed. A custom backend that
// legitimately expects `--caveman <value>` on argv still receives it.
#[tokio::test]
#[cfg(unix)]
async fn params_caveman_passes_through_to_backend_argv() {
    let tmp = Box::leak(Box::new(tempdir().unwrap()));
    let sd = common::create_smithers_dir(tmp.path());
    let backend = write_capture_backend(tmp.path());
    let prompt_file = tmp.path().join("prompt.txt");
    let argv_file = tmp.path().join("argv.txt");

    // Global engine-level caveman OFF; backend param `caveman` that must
    // flow through as a CLI flag.
    write_capture_config(
        &sd,
        backend.to_str().unwrap(),
        &prompt_file,
        &argv_file,
        "\n[backend.params]\ncaveman = \"pass-through\"\n",
    );
    write_single_step_workflow(&sd, "");

    let config = load_config(&sd).unwrap();
    let workflow = load_workflow(&sd.join("loops/simple.toml")).unwrap();
    let vr = validate(&config, &workflow, &sd, None);
    assert!(!vr.has_errors(), "unexpected validation errors: {vr}");

    engine::run(&workflow, &config, &sd, "feat", "Do it", None)
        .await
        .expect("engine run");

    let argv: Vec<String> = fs::read_to_string(&argv_file)
        .unwrap()
        .lines()
        .map(|l| l.to_string())
        .collect();
    assert!(
        argv.iter().any(|a| a == "--caveman"),
        "expected `--caveman` flag in argv, got: {argv:?}"
    );
    assert!(
        argv.iter().any(|a| a == "pass-through"),
        "expected `pass-through` value in argv, got: {argv:?}"
    );

    let prompt = fs::read_to_string(&prompt_file).unwrap();
    assert!(
        !prompt.contains("## Response Style"),
        "no engine-level caveman was set, but response style was injected"
    );
}

// ── Validation scenarios ────────────────────────────────────────────

#[test]
fn validation_rejects_bogus_global() {
    let tmp = TempDir::new().unwrap();
    let sd = common::create_smithers_dir(tmp.path());
    let backend = common::write_script(tmp.path(), "noop.sh", "exit 0\n");
    let prompt_file = tmp.path().join("p");
    let argv_file = tmp.path().join("a");
    write_capture_config(
        &sd,
        backend.to_str().unwrap(),
        &prompt_file,
        &argv_file,
        "caveman = \"bogus\"\n",
    );
    write_single_step_workflow(&sd, "");

    let config = load_config(&sd).unwrap();
    let workflow = load_workflow(&sd.join("loops/simple.toml")).unwrap();
    let vr = validate(&config, &workflow, &sd, None);
    assert!(vr.errors.iter().any(|e| matches!(
        e,
        ValidationError::InvalidCavemanLevel { location, value }
            if location.is_empty() && value == "bogus"
    )));
}

#[test]
fn validation_rejects_bogus_step() {
    let tmp = TempDir::new().unwrap();
    let sd = common::create_smithers_dir(tmp.path());
    let backend = common::write_script(tmp.path(), "noop.sh", "exit 0\n");
    let prompt_file = tmp.path().join("p");
    let argv_file = tmp.path().join("a");
    write_capture_config(&sd, backend.to_str().unwrap(), &prompt_file, &argv_file, "");
    write_single_step_workflow(&sd, "\n[steps.greet.backend]\ncaveman = \"nonsense\"\n");

    let config = load_config(&sd).unwrap();
    let workflow = load_workflow(&sd.join("loops/simple.toml")).unwrap();
    let vr = validate(&config, &workflow, &sd, None);
    assert!(vr.errors.iter().any(|e| matches!(
        e,
        ValidationError::InvalidCavemanLevel { location, value }
            if location == " in step 'greet'" && value == "nonsense"
    )));
}
