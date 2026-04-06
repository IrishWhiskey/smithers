mod common;

use std::fs;

use smithers::checkpoint::{read_checkpoint, write_checkpoint, Checkpoint};
use smithers::config::load_config;
use smithers::engine;
use smithers::error::{SmithersError, ValidationError};
use smithers::init::init;
use smithers::validation::validate;
use smithers::workflow::load_workflow;
use tempfile::tempdir;

// ── Happy Path ──────────────────────────────────────────────────────

/// Full loop run: entry → agent → hook → agent → LOOP_COMPLETE.
/// Exercises config loading, workflow loading, validation, and engine execution.
#[tokio::test]
#[cfg(unix)]
async fn full_loop_run() {
    let tmp = tempdir().unwrap();
    let sd = common::create_smithers_dir(tmp.path());

    let backend = common::write_script(
        tmp.path(),
        "mock-backend.sh",
        "cat > /dev/null\necho 'Thinking about it...'\necho PASS\n",
    );
    common::write_config(&sd, backend.to_str().unwrap(), 5);

    common::write_agent(&sd, "coder", &[("PASS", "Code complete")]);
    common::write_agent(
        &sd,
        "code_reviewer",
        &[("PASS", "Approved"), ("FAIL", "Needs work")],
    );
    common::write_hook(
        &sd,
        "check.sh",
        "cat > /dev/null\necho 'checks passed'\nexit 0\n",
    );

    common::write_loop_toml(
        &sd,
        "test-loop",
        r#"name = "test-loop"
entry = "code"
max_iterations = 10

[steps.code]
agent = "agents/coder.md"

[steps.code.transitions]
PASS = "check"

[steps.check]
hook = "hooks/check.sh"

[steps.check.transitions]
PASS = "review"
FAIL = "code"

[steps.review]
agent = "agents/code_reviewer.md"

[steps.review.transitions]
PASS = "LOOP_COMPLETE"
FAIL = "code"
"#,
    );

    let config = load_config(&sd).unwrap();
    let workflow = load_workflow(&sd.join("loops/test-loop.toml")).unwrap();

    let vr = validate(&config, &workflow, &sd, None);
    assert!(!vr.has_errors(), "unexpected validation errors: {vr}");

    let result = engine::run(&workflow, &config, &sd, "feat", "Fix the bug", None).await;
    assert!(result.is_ok(), "expected Ok, got: {result:?}");

    let cp = read_checkpoint(&sd.join("features/feat")).unwrap();
    assert_eq!(cp.loop_name, "test-loop");
}

/// Single agent step: one step emits DONE → LOOP_COMPLETE.
#[tokio::test]
#[cfg(unix)]
async fn single_agent_step_loop() {
    let tmp = tempdir().unwrap();
    let sd = common::create_smithers_dir(tmp.path());

    let backend = common::write_script(
        tmp.path(),
        "mock-backend.sh",
        "cat > /dev/null\necho DONE\n",
    );
    common::write_config(&sd, backend.to_str().unwrap(), 5);
    common::write_agent(&sd, "greeter", &[("DONE", "Greeting delivered")]);

    common::write_loop_toml(
        &sd,
        "simple",
        r#"name = "simple"
entry = "greet"
max_iterations = 5

[steps.greet]
agent = "agents/greeter.md"

[steps.greet.transitions]
DONE = "LOOP_COMPLETE"
"#,
    );

    let config = load_config(&sd).unwrap();
    let workflow = load_workflow(&sd.join("loops/simple.toml")).unwrap();

    let vr = validate(&config, &workflow, &sd, None);
    assert!(!vr.has_errors(), "unexpected validation errors: {vr}");

    let result = engine::run(&workflow, &config, &sd, "feat", "Fix the bug", None).await;
    assert!(result.is_ok(), "expected Ok, got: {result:?}");

    let cp = read_checkpoint(&sd.join("features/feat")).unwrap();
    assert_eq!(cp.last_signal, "DONE");
    assert_eq!(cp.iteration, 1);
}

// ── Retry Behavior ──────────────────────────────────────────────────

/// Mock backend emits garbage on first call, valid signal on second.
/// Verifies retry works and final signal is correct.
#[tokio::test]
#[cfg(unix)]
async fn invalid_signal_then_valid() {
    let tmp = tempdir().unwrap();
    let sd = common::create_smithers_dir(tmp.path());
    let state_file = tmp.path().join("call_count");

    let script_body = format!(
        "cat > /dev/null\n\
         COUNT=$(cat '{}' 2>/dev/null || echo 0)\n\
         COUNT=$((COUNT + 1))\n\
         echo $COUNT > '{}'\n\
         if [ $COUNT -lt 2 ]; then\n\
           echo GARBAGE\n\
         else\n\
           echo PASS\n\
         fi\n",
        state_file.display(),
        state_file.display()
    );
    let backend = common::write_script(tmp.path(), "mock-backend.sh", &script_body);
    common::write_config(&sd, backend.to_str().unwrap(), 3);
    common::write_agent(
        &sd,
        "worker",
        &[("PASS", "Task done"), ("FAIL", "Task failed")],
    );

    common::write_loop_toml(
        &sd,
        "retry-loop",
        r#"name = "retry-loop"
entry = "work"
max_iterations = 10

[steps.work]
agent = "agents/worker.md"

[steps.work.transitions]
PASS = "LOOP_COMPLETE"
FAIL = "work"
"#,
    );

    let config = load_config(&sd).unwrap();
    let workflow = load_workflow(&sd.join("loops/retry-loop.toml")).unwrap();

    let result = engine::run(&workflow, &config, &sd, "feat", "Fix the bug", None).await;
    assert!(result.is_ok(), "expected Ok after retry, got: {result:?}");

    let cp = read_checkpoint(&sd.join("features/feat")).unwrap();
    assert_eq!(cp.last_signal, "PASS");
}

/// Mock backend always emits invalid output. Verify abort with MaxRetries.
#[tokio::test]
#[cfg(unix)]
async fn max_retries_exceeded() {
    let tmp = tempdir().unwrap();
    let sd = common::create_smithers_dir(tmp.path());

    let backend = common::write_script(
        tmp.path(),
        "mock-backend.sh",
        "cat > /dev/null\necho GARBAGE\n",
    );
    common::write_config(&sd, backend.to_str().unwrap(), 1);
    common::write_agent(&sd, "worker", &[("PASS", "Done"), ("FAIL", "Failed")]);

    common::write_loop_toml(
        &sd,
        "retry-loop",
        r#"name = "retry-loop"
entry = "work"
max_iterations = 10

[steps.work]
agent = "agents/worker.md"

[steps.work.transitions]
PASS = "LOOP_COMPLETE"
FAIL = "work"
"#,
    );

    let config = load_config(&sd).unwrap();
    let workflow = load_workflow(&sd.join("loops/retry-loop.toml")).unwrap();

    let result = engine::run(&workflow, &config, &sd, "feat", "Fix the bug", None).await;
    assert!(
        matches!(
            result,
            Err(SmithersError::MaxRetries {
                retries: 1,
                max_retries: 1,
                ..
            })
        ),
        "expected MaxRetries, got: {result:?}"
    );
}

// ── Max Iterations ──────────────────────────────────────────────────

/// Loop cycles between two steps indefinitely. Set max_iterations low.
/// Verify abort with MaxIterations.
#[tokio::test]
#[cfg(unix)]
async fn max_iterations_hit() {
    let tmp = tempdir().unwrap();
    let sd = common::create_smithers_dir(tmp.path());

    let backend = common::write_script(
        tmp.path(),
        "mock-backend.sh",
        "cat > /dev/null\necho PASS\n",
    );
    common::write_config(&sd, backend.to_str().unwrap(), 5);
    common::write_agent(&sd, "worker", &[("PASS", "Done")]);

    common::write_loop_toml(
        &sd,
        "infinite",
        r#"name = "infinite"
entry = "work"
max_iterations = 3

[steps.work]
agent = "agents/worker.md"

[steps.work.transitions]
PASS = "work"
"#,
    );

    let config = load_config(&sd).unwrap();
    let workflow = load_workflow(&sd.join("loops/infinite.toml")).unwrap();

    let result = engine::run(&workflow, &config, &sd, "feat", "Fix the bug", None).await;
    assert!(
        matches!(result, Err(SmithersError::MaxIterations { max: 3 })),
        "expected MaxIterations, got: {result:?}"
    );
}

// ── Checkpoint and Resume ───────────────────────────────────────────

/// Write a checkpoint mid-way, then resume and verify it picks up from
/// the right step.
#[tokio::test]
#[cfg(unix)]
async fn checkpoint_write_and_resume() {
    let tmp = tempdir().unwrap();
    let sd = common::create_smithers_dir(tmp.path());

    let backend = common::write_script(
        tmp.path(),
        "mock-backend.sh",
        "cat > /dev/null\necho PASS\n",
    );
    common::write_config(&sd, backend.to_str().unwrap(), 5);
    common::write_agent(&sd, "worker", &[("PASS", "Done"), ("FAIL", "Failed")]);

    common::write_loop_toml(
        &sd,
        "resume-loop",
        r#"name = "resume-loop"
entry = "step_a"
max_iterations = 10

[steps.step_a]
agent = "agents/worker.md"

[steps.step_a.transitions]
PASS = "step_b"
FAIL = "step_a"

[steps.step_b]
agent = "agents/worker.md"

[steps.step_b.transitions]
PASS = "LOOP_COMPLETE"
FAIL = "step_b"
"#,
    );

    // Write a checkpoint as if step_a completed with signal PASS.
    let feature_dir = sd.join("features/feat");
    fs::create_dir_all(&feature_dir).unwrap();
    write_checkpoint(
        &feature_dir,
        &Checkpoint {
            loop_name: "resume-loop".to_string(),
            current_step: "step_a".to_string(),
            last_signal: "PASS".to_string(),
            last_output: String::new(),
            iteration: 1,
            prompt: "Fix the bug".to_string(),
        },
    )
    .unwrap();

    let config = load_config(&sd).unwrap();
    let workflow = load_workflow(&sd.join("loops/resume-loop.toml")).unwrap();

    // Resume should pick up from step_b (the transition target of step_a/PASS).
    let cp_loaded = read_checkpoint(&feature_dir).unwrap();
    let result = engine::run(
        &workflow,
        &config,
        &sd,
        "feat",
        "Fix the bug",
        Some(cp_loaded),
    )
    .await;
    assert!(result.is_ok(), "expected Ok on resume, got: {result:?}");

    let cp = read_checkpoint(&feature_dir).unwrap();
    assert_eq!(cp.current_step, "step_b");
    assert_eq!(cp.last_signal, "PASS");
    assert_eq!(cp.iteration, 2);
}

/// Resume with no checkpoint → CheckpointNotFound error from read_checkpoint.
#[test]
#[cfg(unix)]
fn resume_no_checkpoint() {
    let tmp = tempdir().unwrap();
    let sd = common::create_smithers_dir(tmp.path());

    let feature_dir = sd.join("features").join("no-such-feature");
    fs::create_dir_all(&feature_dir).unwrap();

    let result = read_checkpoint(&feature_dir);
    assert!(
        matches!(result, Err(SmithersError::CheckpointNotFound { .. })),
        "expected CheckpointNotFound, got: {result:?}"
    );
}

/// Resume with stale checkpoint (step removed from loop) → CheckpointStale.
#[tokio::test]
#[cfg(unix)]
async fn resume_stale_checkpoint() {
    let tmp = tempdir().unwrap();
    let sd = common::create_smithers_dir(tmp.path());

    let backend = common::write_script(
        tmp.path(),
        "mock-backend.sh",
        "cat > /dev/null\necho PASS\n",
    );
    common::write_config(&sd, backend.to_str().unwrap(), 5);
    common::write_agent(&sd, "worker", &[("PASS", "Done")]);

    // Workflow only has "work", not "deleted_step".
    common::write_loop_toml(
        &sd,
        "test-loop",
        r#"name = "test-loop"
entry = "work"
max_iterations = 10

[steps.work]
agent = "agents/worker.md"

[steps.work.transitions]
PASS = "LOOP_COMPLETE"
"#,
    );

    // Checkpoint references a step that no longer exists in the loop.
    let feature_dir = sd.join("features/feat");
    fs::create_dir_all(&feature_dir).unwrap();
    write_checkpoint(
        &feature_dir,
        &Checkpoint {
            loop_name: "test-loop".to_string(),
            current_step: "deleted_step".to_string(),
            last_signal: "PASS".to_string(),
            last_output: String::new(),
            iteration: 1,
            prompt: "Fix the bug".to_string(),
        },
    )
    .unwrap();

    let config = load_config(&sd).unwrap();
    let workflow = load_workflow(&sd.join("loops/test-loop.toml")).unwrap();

    let cp = read_checkpoint(&feature_dir).unwrap();
    let result = engine::run(&workflow, &config, &sd, "feat", "Fix the bug", Some(cp)).await;
    assert!(
        matches!(result, Err(SmithersError::CheckpointStale { .. })),
        "expected CheckpointStale, got: {result:?}"
    );
}

// ── Hook Steps ──────────────────────────────────────────────────────

/// Hook exit 0 → first transition key is followed.
#[tokio::test]
#[cfg(unix)]
async fn hook_exit_zero_follows_first_transition() {
    let tmp = tempdir().unwrap();
    let sd = common::create_smithers_dir(tmp.path());

    let backend = common::write_script(
        tmp.path(),
        "mock-backend.sh",
        "cat > /dev/null\necho PASS\n",
    );
    common::write_config(&sd, backend.to_str().unwrap(), 5);
    common::write_hook(&sd, "check.sh", "echo 'hook ok'\nexit 0\n");

    common::write_loop_toml(
        &sd,
        "hook-loop",
        r#"name = "hook-loop"
entry = "check"
max_iterations = 10

[steps.check]
hook = "hooks/check.sh"

[steps.check.transitions]
PASS = "LOOP_COMPLETE"
FAIL = "check"
"#,
    );

    let config = load_config(&sd).unwrap();
    let workflow = load_workflow(&sd.join("loops/hook-loop.toml")).unwrap();

    let result = engine::run(&workflow, &config, &sd, "feat", "Fix the bug", None).await;
    assert!(result.is_ok(), "expected Ok, got: {result:?}");

    let cp = read_checkpoint(&sd.join("features/feat")).unwrap();
    assert_eq!(cp.last_signal, "PASS");
}

/// Hook exit 1 → second transition key is followed.
#[tokio::test]
#[cfg(unix)]
async fn hook_exit_nonzero_follows_second_transition() {
    let tmp = tempdir().unwrap();
    let sd = common::create_smithers_dir(tmp.path());

    let backend = common::write_script(
        tmp.path(),
        "mock-backend.sh",
        "cat > /dev/null\necho PASS\n",
    );
    common::write_config(&sd, backend.to_str().unwrap(), 5);
    common::write_hook(&sd, "check.sh", "exit 1\n");

    // FAIL → LOOP_COMPLETE so the loop terminates.
    common::write_loop_toml(
        &sd,
        "hook-loop",
        r#"name = "hook-loop"
entry = "check"
max_iterations = 10

[steps.check]
hook = "hooks/check.sh"

[steps.check.transitions]
PASS = "check"
FAIL = "LOOP_COMPLETE"
"#,
    );

    let config = load_config(&sd).unwrap();
    let workflow = load_workflow(&sd.join("loops/hook-loop.toml")).unwrap();

    let result = engine::run(&workflow, &config, &sd, "feat", "Fix the bug", None).await;
    assert!(
        result.is_ok(),
        "expected Ok via FAIL→LOOP_COMPLETE, got: {result:?}"
    );

    let cp = read_checkpoint(&sd.join("features/feat")).unwrap();
    assert_eq!(cp.last_signal, "FAIL");
}

/// Hook receives the previous step's output on stdin.
#[tokio::test]
#[cfg(unix)]
async fn hook_receives_last_output_on_stdin() {
    let tmp = tempdir().unwrap();
    let sd = common::create_smithers_dir(tmp.path());
    let received_file = tmp.path().join("received_stdin.txt");

    let backend = common::write_script(
        tmp.path(),
        "mock-backend.sh",
        "cat > /dev/null\necho 'hello from agent'\necho PASS\n",
    );
    common::write_config(&sd, backend.to_str().unwrap(), 5);
    common::write_agent(&sd, "worker", &[("PASS", "Done"), ("FAIL", "Failed")]);

    // Hook captures stdin to a file and exits 0.
    common::write_hook(
        &sd,
        "capture.sh",
        &format!("cat > '{}'\necho 'hook done'\n", received_file.display()),
    );

    common::write_loop_toml(
        &sd,
        "stdin-loop",
        r#"name = "stdin-loop"
entry = "agent"
max_iterations = 10

[steps.agent]
agent = "agents/worker.md"

[steps.agent.transitions]
PASS = "hook"
FAIL = "agent"

[steps.hook]
hook = "hooks/capture.sh"

[steps.hook.transitions]
DONE = "LOOP_COMPLETE"
FAIL = "agent"
"#,
    );

    let config = load_config(&sd).unwrap();
    let workflow = load_workflow(&sd.join("loops/stdin-loop.toml")).unwrap();

    let result = engine::run(&workflow, &config, &sd, "feat", "Fix the bug", None).await;
    assert!(result.is_ok(), "expected Ok, got: {result:?}");

    let received = fs::read_to_string(&received_file).unwrap();
    assert!(
        received.contains("hello from agent"),
        "hook stdin should contain agent output, got: {received:?}"
    );
    assert!(
        received.contains("PASS"),
        "hook stdin should contain signal line, got: {received:?}"
    );
}

// ── Validation Rejection ────────────────────────────────────────────

/// Reference a nonexistent agent .md → validation catches it before engine starts.
#[test]
#[cfg(unix)]
fn validation_missing_agent_file() {
    let tmp = tempdir().unwrap();
    let sd = common::create_smithers_dir(tmp.path());

    let backend = common::write_script(
        tmp.path(),
        "mock-backend.sh",
        "cat > /dev/null\necho PASS\n",
    );
    common::write_config(&sd, backend.to_str().unwrap(), 5);
    // Intentionally do NOT write the agent file.

    common::write_loop_toml(
        &sd,
        "bad-loop",
        r#"name = "bad-loop"
entry = "code"
max_iterations = 10

[steps.code]
agent = "agents/nonexistent.md"

[steps.code.transitions]
PASS = "LOOP_COMPLETE"
"#,
    );

    let config = load_config(&sd).unwrap();
    let workflow = load_workflow(&sd.join("loops/bad-loop.toml")).unwrap();

    let vr = validate(&config, &workflow, &sd, None);
    assert!(vr.has_errors());
    assert!(vr.errors.iter().any(|e| matches!(
        e,
        ValidationError::AgentFileNotFound { path, .. } if path.contains("nonexistent")
    )));
}

/// Transition key doesn't match agent outputs → validation error.
#[test]
#[cfg(unix)]
fn validation_invalid_transitions() {
    let tmp = tempdir().unwrap();
    let sd = common::create_smithers_dir(tmp.path());

    let backend = common::write_script(
        tmp.path(),
        "mock-backend.sh",
        "cat > /dev/null\necho PASS\n",
    );
    common::write_config(&sd, backend.to_str().unwrap(), 5);
    // Agent has outputs: PASS, FAIL.
    common::write_agent(&sd, "worker", &[("PASS", "Done"), ("FAIL", "Failed")]);

    // Transition key "BOGUS" is not a declared agent output.
    common::write_loop_toml(
        &sd,
        "bad-loop",
        r#"name = "bad-loop"
entry = "work"
max_iterations = 10

[steps.work]
agent = "agents/worker.md"

[steps.work.transitions]
PASS = "LOOP_COMPLETE"
BOGUS = "work"
"#,
    );

    let config = load_config(&sd).unwrap();
    let workflow = load_workflow(&sd.join("loops/bad-loop.toml")).unwrap();

    let vr = validate(&config, &workflow, &sd, None);
    assert!(vr.has_errors());
    assert!(vr.errors.iter().any(|e| matches!(
        e,
        ValidationError::TransitionKeyNotInOutputs { key, .. } if key == "BOGUS"
    )));
}

/// Reference a backend not in config → validation error.
#[test]
#[cfg(unix)]
fn validation_missing_backend() {
    let tmp = tempdir().unwrap();
    let sd = common::create_smithers_dir(tmp.path());

    let backend = common::write_script(
        tmp.path(),
        "mock-backend.sh",
        "cat > /dev/null\necho PASS\n",
    );
    common::write_config(&sd, backend.to_str().unwrap(), 5);
    common::write_agent(&sd, "worker", &[("PASS", "Done")]);

    // Step overrides backend to "nonexistent" which is not in config.
    common::write_loop_toml(
        &sd,
        "bad-loop",
        r#"name = "bad-loop"
entry = "work"
max_iterations = 10

[steps.work]
agent = "agents/worker.md"
backend = "nonexistent"

[steps.work.transitions]
PASS = "LOOP_COMPLETE"
"#,
    );

    let config = load_config(&sd).unwrap();
    let workflow = load_workflow(&sd.join("loops/bad-loop.toml")).unwrap();

    let vr = validate(&config, &workflow, &sd, None);
    assert!(vr.has_errors());
    assert!(vr.errors.iter().any(|e| matches!(
        e,
        ValidationError::BackendOverrideNotDefined { backend, .. } if backend == "nonexistent"
    )));
}

// ── Init ────────────────────────────────────────────────────────────

/// `smithers init` scaffolds a valid project. Validation passes except
/// possibly BackendCliNotFound if `claude` is not installed.
#[test]
fn init_scaffolds_valid_structure() {
    let tmp = tempdir().unwrap();
    init(tmp.path()).unwrap();

    let sd = tmp.path().join(".smithers");
    let config = load_config(&sd).unwrap();
    let workflow = load_workflow(&sd.join("loops/simple.toml")).unwrap();

    let vr = validate(&config, &workflow, &sd, None);
    // The only acceptable error is BackendCliNotFound (claude not in PATH).
    for error in &vr.errors {
        assert!(
            matches!(error, ValidationError::BackendCliNotFound { .. }),
            "unexpected validation error: {error}"
        );
    }
}
