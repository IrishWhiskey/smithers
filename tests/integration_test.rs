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
            iteration: 1,
            prompt: "Fix the bug".to_string(),
            pass_counts: Default::default(),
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
            iteration: 1,
            prompt: "Fix the bug".to_string(),
            pass_counts: Default::default(),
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

// ── Per-Step Max Passes ─────────────────────────────────────────────

/// `max_passes` limit diverts to `overflow` after the cap is reached.
/// `code` self-loops via PASS; after 2 runs, the 3rd entry routes to
/// `escalate`, which completes the run.
#[tokio::test]
#[cfg(unix)]
async fn step_limit_overflow_diverts_to_named_step() {
    let tmp = tempdir().unwrap();
    let sd = common::create_smithers_dir(tmp.path());

    let backend = common::write_script(
        tmp.path(),
        "mock-backend.sh",
        "cat > /dev/null\necho PASS\n",
    );
    common::write_config(&sd, backend.to_str().unwrap(), 5);
    common::write_agent(&sd, "coder", &[("PASS", "Done")]);
    common::write_agent(&sd, "escalator", &[("PASS", "Escalated")]);

    common::write_loop_toml(
        &sd,
        "cap-loop",
        r#"name = "cap-loop"
entry = "code"
max_iterations = 10

[steps.code]
agent = "agents/coder.md"

[steps.code.transitions]
PASS = "code"

[steps.code.limit]
max_passes = 2
overflow = "escalate"

[steps.escalate]
agent = "agents/escalator.md"

[steps.escalate.transitions]
PASS = "LOOP_COMPLETE"
"#,
    );

    let config = load_config(&sd).unwrap();
    let workflow = load_workflow(&sd.join("loops/cap-loop.toml")).unwrap();

    let vr = validate(&config, &workflow, &sd, None);
    assert!(!vr.has_errors(), "unexpected validation errors: {vr}");

    let result = engine::run(&workflow, &config, &sd, "feat", "Fix the bug", None).await;
    assert!(result.is_ok(), "expected Ok, got: {result:?}");

    let cp = read_checkpoint(&sd.join("features/feat")).unwrap();
    // 2 code runs + 1 escalate run = iteration 3.
    assert_eq!(cp.iteration, 3);
    assert_eq!(cp.current_step, "escalate");
    assert_eq!(cp.last_signal, "PASS");
    assert_eq!(cp.pass_counts.get("code").copied(), Some(2));
    assert_eq!(cp.pass_counts.get("escalate").copied(), Some(1));
}

/// `overflow = "LOOP_COMPLETE"` terminates the run cleanly once the cap is hit.
#[tokio::test]
#[cfg(unix)]
async fn step_limit_overflow_to_loop_complete_terminates() {
    let tmp = tempdir().unwrap();
    let sd = common::create_smithers_dir(tmp.path());

    let backend = common::write_script(
        tmp.path(),
        "mock-backend.sh",
        "cat > /dev/null\necho PASS\n",
    );
    common::write_config(&sd, backend.to_str().unwrap(), 5);
    common::write_agent(&sd, "coder", &[("PASS", "Done")]);

    common::write_loop_toml(
        &sd,
        "cap-loop",
        r#"name = "cap-loop"
entry = "code"
max_iterations = 10

[steps.code]
agent = "agents/coder.md"

[steps.code.transitions]
PASS = "code"

[steps.code.limit]
max_passes = 1
overflow = "LOOP_COMPLETE"
"#,
    );

    let config = load_config(&sd).unwrap();
    let workflow = load_workflow(&sd.join("loops/cap-loop.toml")).unwrap();

    let result = engine::run(&workflow, &config, &sd, "feat", "Fix the bug", None).await;
    assert!(result.is_ok(), "expected Ok, got: {result:?}");

    let cp = read_checkpoint(&sd.join("features/feat")).unwrap();
    assert_eq!(cp.iteration, 1);
    assert_eq!(cp.pass_counts.get("code").copied(), Some(1));
}

/// Counter persists across `--resume`: a checkpoint pre-loaded with the cap
/// already met diverts on the very next entry without executing the step.
#[tokio::test]
#[cfg(unix)]
async fn step_limit_counter_persists_across_resume() {
    let tmp = tempdir().unwrap();
    let sd = common::create_smithers_dir(tmp.path());

    let backend = common::write_script(
        tmp.path(),
        "mock-backend.sh",
        "cat > /dev/null\necho PASS\n",
    );
    common::write_config(&sd, backend.to_str().unwrap(), 5);
    common::write_agent(&sd, "coder", &[("PASS", "Done")]);
    common::write_agent(&sd, "escalator", &[("PASS", "Escalated")]);

    common::write_loop_toml(
        &sd,
        "cap-loop",
        r#"name = "cap-loop"
entry = "code"
max_iterations = 10

[steps.code]
agent = "agents/coder.md"

[steps.code.transitions]
PASS = "code"

[steps.code.limit]
max_passes = 3
overflow = "escalate"

[steps.escalate]
agent = "agents/escalator.md"

[steps.escalate.transitions]
PASS = "LOOP_COMPLETE"
"#,
    );

    // Seed a checkpoint where `code` already hit the cap.
    let feature_dir = sd.join("features/feat");
    fs::create_dir_all(&feature_dir).unwrap();
    let mut pass_counts = indexmap::IndexMap::new();
    pass_counts.insert("code".to_string(), 3u32);
    write_checkpoint(
        &feature_dir,
        &Checkpoint {
            loop_name: "cap-loop".to_string(),
            current_step: "code".to_string(),
            last_signal: "PASS".to_string(),
            iteration: 3,
            prompt: "Fix the bug".to_string(),
            pass_counts,
        },
    )
    .unwrap();

    let config = load_config(&sd).unwrap();
    let workflow = load_workflow(&sd.join("loops/cap-loop.toml")).unwrap();

    let cp = read_checkpoint(&feature_dir).unwrap();
    let result = engine::run(&workflow, &config, &sd, "feat", "Fix the bug", Some(cp)).await;
    assert!(result.is_ok(), "expected Ok on resume, got: {result:?}");

    let cp = read_checkpoint(&feature_dir).unwrap();
    // `code` did not run again; `escalate` ran once.
    assert_eq!(cp.current_step, "escalate");
    assert_eq!(cp.pass_counts.get("code").copied(), Some(3));
    assert_eq!(cp.pass_counts.get("escalate").copied(), Some(1));
}

/// Invalid `[steps.x.limit]` values are caught by validation before the run.
#[test]
#[cfg(unix)]
fn validation_rejects_bad_step_limit() {
    let tmp = tempdir().unwrap();
    let sd = common::create_smithers_dir(tmp.path());

    let backend = common::write_script(
        tmp.path(),
        "mock-backend.sh",
        "cat > /dev/null\necho PASS\n",
    );
    common::write_config(&sd, backend.to_str().unwrap(), 5);
    common::write_agent(&sd, "coder", &[("PASS", "Done")]);

    common::write_loop_toml(
        &sd,
        "bad-limit",
        r#"name = "bad-limit"
entry = "code"
max_iterations = 10

[steps.code]
agent = "agents/coder.md"

[steps.code.transitions]
PASS = "LOOP_COMPLETE"

[steps.code.limit]
max_passes = 3
overflow = "ghost"
"#,
    );

    let config = load_config(&sd).unwrap();
    let workflow = load_workflow(&sd.join("loops/bad-limit.toml")).unwrap();

    let vr = validate(&config, &workflow, &sd, None);
    assert!(vr.errors.iter().any(|e| matches!(
        e,
        ValidationError::LimitOverflowTargetNotFound { step, target }
            if step == "code" && target == "ghost"
    )));
}

/// Multi-step overflow cycles are rejected by validation before the engine runs.
/// Without this check the engine would bounce between capped steps forever,
/// bypassing `workflow.max_iterations`.
#[test]
#[cfg(unix)]
fn validation_rejects_overflow_cycle() {
    let tmp = tempdir().unwrap();
    let sd = common::create_smithers_dir(tmp.path());

    let backend = common::write_script(
        tmp.path(),
        "mock-backend.sh",
        "cat > /dev/null\necho PASS\n",
    );
    common::write_config(&sd, backend.to_str().unwrap(), 5);
    common::write_agent(&sd, "coder", &[("PASS", "Done")]);

    common::write_loop_toml(
        &sd,
        "overflow-cycle",
        r#"name = "overflow-cycle"
entry = "a"
max_iterations = 10

[steps.a]
agent = "agents/coder.md"

[steps.a.transitions]
PASS = "LOOP_COMPLETE"

[steps.a.limit]
max_passes = 1
overflow = "b"

[steps.b]
agent = "agents/coder.md"

[steps.b.transitions]
PASS = "LOOP_COMPLETE"

[steps.b.limit]
max_passes = 1
overflow = "a"
"#,
    );

    let config = load_config(&sd).unwrap();
    let workflow = load_workflow(&sd.join("loops/overflow-cycle.toml")).unwrap();

    let vr = validate(&config, &workflow, &sd, None);
    assert!(
        vr.errors.iter().any(|e| matches!(
            e,
            ValidationError::LimitOverflowCycle { cycle }
                if cycle.contains(&"a".to_string()) && cycle.contains(&"b".to_string())
        )),
        "expected LimitOverflowCycle error, got: {:?}",
        vr.errors
    );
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

// ── Built-in Backend Integration ────────────────────────────────────

/// Serializes tests that must mutate process-global `PATH`. Tokio runs
/// `#[tokio::test]` functions concurrently by default, so without this lock
/// one test could restore `PATH` while another is still spawning its mock
/// binary, causing nondeterministic `BackendCliNotFound` failures.
///
/// A `tokio::sync::Mutex` is used (not `std::sync::Mutex`) because the guard
/// must be held across `.await` points and `tokio::sync::MutexGuard` is `Send`.
#[cfg(unix)]
static PATH_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// RAII guard that restores `PATH` on drop, so panics and assertion failures
/// cannot leave the process with a tempdir on `PATH`.
#[cfg(unix)]
struct PathRestore(String);

#[cfg(unix)]
impl Drop for PathRestore {
    fn drop(&mut self) {
        std::env::set_var("PATH", &self.0);
    }
}

/// Helper: run a single-agent loop with a built-in backend name.
///
/// Creates a mock script with the backend's command name on the PATH and
/// writes the received argv to `argv_out` (one line per arg, NUL-separated
/// inside each line via a safe delimiter). Callers inspect `argv_out` after
/// the run to assert argv-construction contracts.
#[cfg(unix)]
async fn run_with_builtin_backend(
    backend_name: &str,
    command_name: &str,
) -> (smithers::checkpoint::Checkpoint, Vec<String>) {
    use std::os::unix::fs::PermissionsExt;

    let tmp = tempdir().unwrap();
    let sd = common::create_smithers_dir(tmp.path());

    // Create a bin dir with a mock script named after the backend's command.
    // The script captures argv to `argv_out` (one line per arg) so the test
    // can verify argv construction, then drains stdin and prints DONE.
    let bin_dir = tmp.path().join("bin");
    fs::create_dir_all(&bin_dir).unwrap();
    let argv_out = tmp.path().join("argv.out");
    let script_path = bin_dir.join(command_name);
    let script_body = format!(
        "#!/bin/bash\n\
         : > '{argv}'\n\
         for a in \"$@\"; do printf '%s\\n' \"$a\" >> '{argv}'; done\n\
         cat > /dev/null\n\
         echo DONE\n",
        argv = argv_out.display()
    );
    fs::write(&script_path, script_body).unwrap();
    fs::set_permissions(&script_path, fs::Permissions::from_mode(0o755)).unwrap();

    // Serialize PATH mutation across concurrent tokio tests. The guard is
    // held for the full duration of the run so that no other PATH-mutating
    // test can observe a partially-restored PATH.
    let _path_lock = PATH_LOCK.lock().await;
    let orig_path = std::env::var("PATH").unwrap_or_default();
    let _restore = PathRestore(orig_path.clone());
    let new_path = format!("{}:{}", bin_dir.display(), orig_path);
    std::env::set_var("PATH", &new_path);

    common::write_builtin_config(&sd, backend_name, 5);
    common::write_agent(&sd, "worker", &[("DONE", "Task complete")]);

    common::write_loop_toml(
        &sd,
        "builtin-test",
        r#"name = "builtin-test"
entry = "work"
max_iterations = 5

[steps.work]
agent = "agents/worker.md"

[steps.work.transitions]
DONE = "LOOP_COMPLETE"
"#,
    );

    let config = load_config(&sd).unwrap();
    let workflow = load_workflow(&sd.join("loops/builtin-test.toml")).unwrap();

    let vr = validate(&config, &workflow, &sd, None);
    assert!(!vr.has_errors(), "unexpected validation errors: {vr}");

    let result = engine::run(&workflow, &config, &sd, "feat", "Do the thing", None).await;
    assert!(result.is_ok(), "expected Ok, got: {result:?}");

    let cp = read_checkpoint(&sd.join("features/feat")).unwrap();
    let argv: Vec<String> = fs::read_to_string(&argv_out)
        .unwrap()
        .lines()
        .map(|s| s.to_string())
        .collect();

    // `_restore` and `_path_lock` drop here, restoring PATH and releasing
    // the mutex only after all observations are complete.
    (cp, argv)
}

#[tokio::test]
#[cfg(unix)]
async fn opencode_backend_runs() {
    let (cp, argv) = run_with_builtin_backend("opencode", "opencode").await;
    assert_eq!(cp.last_signal, "DONE");
    assert_eq!(cp.iteration, 1);

    // Contract: opencode is invoked with the `run` subcommand first.
    // With no positional message, opencode reads the prompt from stdin
    // (verified empirically against opencode v0.x — see opencode_backend.rs).
    assert_eq!(argv.first().map(String::as_str), Some("run"));
    // No --dangerously-skip-permissions (that's a Claude flag).
    assert!(!argv.iter().any(|a| a == "--dangerously-skip-permissions"));
}

#[tokio::test]
#[cfg(unix)]
async fn gemini_backend_runs() {
    let (cp, argv) = run_with_builtin_backend("gemini", "gemini").await;
    assert_eq!(cp.last_signal, "DONE");
    assert_eq!(cp.iteration, 1);

    // Contract: gemini requires `--yolo` for autonomous operation and
    // `-p ""` (with empty value) to enable headless mode while the prompt
    // arrives via stdin, per `gemini --help`.
    assert!(argv.iter().any(|a| a == "--yolo"));
    let p_idx = argv
        .iter()
        .position(|a| a == "-p")
        .expect("gemini must pass -p for headless mode");
    assert_eq!(
        argv.get(p_idx + 1).map(String::as_str),
        Some(""),
        "-p value must be empty string (prompt comes via stdin)"
    );
}

#[tokio::test]
#[cfg(unix)]
async fn codex_backend_runs() {
    let (cp, argv) = run_with_builtin_backend("codex", "codex").await;
    assert_eq!(cp.last_signal, "DONE");
    assert_eq!(cp.iteration, 1);

    // Contract: codex uses `exec` subcommand, bypasses approvals for
    // autonomous operation, disables ANSI color so signal parsing sees
    // raw text, and terminates with `-` to mark stdin as the prompt source.
    assert_eq!(argv.first().map(String::as_str), Some("exec"));
    assert!(argv
        .iter()
        .any(|a| a == "--dangerously-bypass-approvals-and-sandbox"));
    let color_idx = argv
        .iter()
        .position(|a| a == "--color")
        .expect("codex must pass --color for deterministic output");
    assert_eq!(argv.get(color_idx + 1).map(String::as_str), Some("never"));
    assert_eq!(
        argv.last().map(String::as_str),
        Some("-"),
        "codex invocation must end with `-` stdin marker"
    );
}
