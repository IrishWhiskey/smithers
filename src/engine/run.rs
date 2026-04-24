use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use indexmap::IndexMap;
use tokio::process::Command;

use crate::agent::{load_agent, Agent};
use crate::backend::{create_backend, resolve_format, Backend, InvokeParams};
use crate::checkpoint::{write_checkpoint, Checkpoint};
use crate::config::{Config, OutputFormat};
use crate::error::{SmithersError, ValidationError, ValidationResult};
use crate::workflow::{AgentStep, Step, StepLimit, Workflow, LOOP_COMPLETE};

use super::caveman::CavemanLevel;
use super::hook_signal::signal_from_exit_status;
use super::parse_signal::parse_signal;
use super::prompt::{assemble_prompt, PromptContext};
use super::tee_stdout::tee_stdout;

/// Runs the engine loop with automatic SIGINT handling.
///
/// Installs a Ctrl-C handler, then delegates to the internal loop. The handler
/// sets a shared flag that the loop checks between steps to allow graceful shutdown.
///
/// Pass `Some(checkpoint)` to resume from a previously saved checkpoint, or
/// `None` to start fresh from the workflow entry step.
pub async fn run(
    workflow: &Workflow,
    config: &Config,
    smithers_dir: &Path,
    feature: &str,
    prompt: &str,
    checkpoint: Option<Checkpoint>,
) -> Result<(), SmithersError> {
    let shutdown = Arc::new(AtomicBool::new(false));
    let shutdown_clone = shutdown.clone();
    tokio::spawn(async move {
        let _ = tokio::signal::ctrl_c().await;
        shutdown_clone.store(true, Ordering::Release);
    });
    run_loop(
        workflow,
        config,
        smithers_dir,
        feature,
        prompt,
        checkpoint,
        shutdown,
    )
    .await
}

/// Resolve the effective backend name for an agent step.
fn resolve_backend_name<'a>(agent_step: &'a AgentStep, config: &'a Config) -> &'a str {
    agent_step
        .backend
        .as_ref()
        .and_then(|b| b.backend_name())
        .unwrap_or(&config.backend.name)
}

/// Build InvokeParams for an agent step, merging step overrides with global defaults.
///
/// Reads the engine-level `caveman` field from the global backend config and
/// the per-step backend override, parsing each layer independently so a
/// malformed value at either layer surfaces rather than being masked. The
/// field is typed and separate from `params`, so `[backend.params]` is a
/// pure pass-through namespace — nothing is stripped.
///
/// Returns a `Validation` error if the `caveman` value is malformed at either
/// layer. The CLI path runs pre-flight validation that catches this earlier,
/// but `engine::run` is public API and callers may invoke it without
/// validation.
fn resolve_invoke_params(
    agent_step: &AgentStep,
    step_name: &str,
    config: &Config,
) -> Result<(InvokeParams, Option<CavemanLevel>), SmithersError> {
    let model = agent_step
        .backend
        .as_ref()
        .and_then(|b| b.model())
        .map(|s| s.to_string())
        .or_else(|| config.backend.model.clone());

    // Parse caveman at each layer independently. Outer `Option` = whether the
    // field was set at that layer; inner `Option<CavemanLevel>` = parsed value
    // (with `None` for the `off` sentinel).
    let global_caveman = parse_caveman_layer(config.backend.caveman.as_deref(), "")?;
    let step_caveman = parse_caveman_layer(
        agent_step.backend.as_ref().and_then(|b| b.caveman()),
        &format!(" in step '{step_name}'"),
    )?;
    // Step wins over global; `off` at the step layer disables a global default.
    let caveman_level = step_caveman.or(global_caveman).flatten();

    // Build the merged param map for the backend. `caveman` is no longer
    // reserved, so any entry under `[backend.params]` flows through verbatim.
    let mut params = config.backend.params.clone();
    if let Some(step_backend) = agent_step.backend.as_ref() {
        params.extend(step_backend.params().clone());
    }

    Ok((InvokeParams { model, params }, caveman_level))
}

/// Parse a `caveman` value from a single layer, returning a `Validation` error
/// tagged with `location` if the value is malformed.
fn parse_caveman_layer(
    value: Option<&str>,
    location: &str,
) -> Result<Option<Option<CavemanLevel>>, SmithersError> {
    match value {
        Some(v) => CavemanLevel::parse(v).map(Some).map_err(|_| {
            SmithersError::Validation(ValidationResult {
                errors: vec![ValidationError::InvalidCavemanLevel {
                    location: location.to_string(),
                    value: v.to_string(),
                }],
                warnings: vec![],
            })
        }),
        None => Ok(None),
    }
}

async fn run_loop(
    workflow: &Workflow,
    config: &Config,
    smithers_dir: &Path,
    feature: &str,
    prompt: &str,
    checkpoint: Option<Checkpoint>,
    shutdown: Arc<AtomicBool>,
) -> Result<(), SmithersError> {
    // Load all agent files referenced by the workflow.
    let mut agents: HashMap<PathBuf, Agent> = HashMap::new();
    for step in workflow.steps.values() {
        if let Step::Agent(agent_step) = step {
            if !agents.contains_key(&agent_step.agent) {
                let path = smithers_dir.join(&agent_step.agent);
                agents.insert(agent_step.agent.clone(), load_agent(&path)?);
            }
        }
    }

    // Resolve backends keyed by backend name so steps sharing the same
    // backend reuse one instance.
    let mut backends: HashMap<String, (Box<dyn Backend>, OutputFormat)> = HashMap::new();
    for step in workflow.steps.values() {
        if let Step::Agent(agent_step) = step {
            let backend_name = resolve_backend_name(agent_step, config);
            if backends.contains_key(backend_name) {
                continue;
            }
            let backend = create_backend(backend_name, config)?;
            let format = resolve_format(backend.as_ref())?;
            backends.insert(backend_name.to_string(), (backend, format));
        }
    }

    // Create feature directory.
    let feature_dir = smithers_dir.join("features").join(feature);
    std::fs::create_dir_all(&feature_dir)?;

    // Resolve starting step, iteration, and pass counts.
    let (mut current_step_name, mut iteration, initial_incoming_signal, mut pass_counts) =
        match checkpoint {
            Some(cp) => {
                let step = workflow.steps.get(&cp.current_step).ok_or_else(|| {
                    SmithersError::CheckpointStale {
                        step: cp.current_step.clone(),
                    }
                })?;
                let next = match step {
                    Step::Agent(a) => a.transitions.get(&cp.last_signal),
                    Step::Hook(h) => h.transitions.get(&cp.last_signal),
                }
                .ok_or_else(|| SmithersError::CheckpointStale {
                    step: cp.current_step.clone(),
                })?;
                if next == LOOP_COMPLETE {
                    return Ok(());
                }
                (
                    next.clone(),
                    cp.iteration,
                    Some(cp.last_signal.clone()),
                    cp.pass_counts,
                )
            }
            None => (workflow.entry.clone(), 0, None, IndexMap::new()),
        };

    // Track the signal that triggers the next step so the prompt can
    // include it as machine-generated context.
    let mut incoming_signal: Option<String> = initial_incoming_signal;

    // Main loop.
    while iteration < workflow.max_iterations {
        let step = workflow.steps.get(&current_step_name).ok_or_else(|| {
            SmithersError::CheckpointStale {
                step: current_step_name.clone(),
            }
        })?;

        // Pre-dispatch overflow check. If the per-step limit would be exceeded
        // by entering this step again, divert without executing or consuming
        // an iteration slot.
        let limit: Option<&StepLimit> = match step {
            Step::Agent(a) => a.limit.as_ref(),
            Step::Hook(h) => h.limit.as_ref(),
        };
        if let Some(lim) = limit {
            let count = pass_counts.get(&current_step_name).copied().unwrap_or(0);
            if count >= lim.max_passes {
                eprintln!(
                    "  step '{current_step_name}' reached max_passes={} -> {}",
                    lim.max_passes, lim.overflow
                );
                if lim.overflow == LOOP_COMPLETE {
                    return Ok(());
                }
                current_step_name = lim.overflow.clone();
                continue;
            }
        }

        iteration += 1;

        let step_type = match step {
            Step::Agent(_) => "agent",
            Step::Hook(_) => "hook",
        };
        eprintln!("\n── Step {iteration}: {current_step_name} ({step_type}) ──");

        let (signal, next) = match step {
            Step::Agent(agent_step) => {
                let agent = &agents[&agent_step.agent];
                let backend_name = resolve_backend_name(agent_step, config);
                let max_retries = agent_step.max_retries.unwrap_or(config.max_retries);
                let (invoke_params, caveman_level) =
                    resolve_invoke_params(agent_step, &current_step_name, config)?;

                let prompt_ctx = PromptContext {
                    step_name: &current_step_name,
                    incoming_signal: incoming_signal.as_deref(),
                    feature_dir: &feature_dir,
                    caveman: caveman_level,
                };

                let sig = execute_agent_step(
                    &AgentStepContext {
                        agent,
                        backend_instance: &backends[backend_name],
                        invoke_params: &invoke_params,
                        max_retries,
                        step_name: &current_step_name,
                        prompt_ctx: &prompt_ctx,
                    },
                    prompt,
                    &shutdown,
                )
                .await?;

                let next = agent_step.transitions.get(&sig).cloned().ok_or_else(|| {
                    SmithersError::NoTransitionForSignal {
                        step: current_step_name.clone(),
                        signal: sig.clone(),
                    }
                })?;
                (sig, next)
            }

            Step::Hook(hook_step) => {
                let hook_path = smithers_dir.join(&hook_step.hook);

                let sig = execute_hook_step(&hook_path, &hook_step.transitions, &shutdown).await?;

                let next = hook_step.transitions.get(&sig).cloned().ok_or_else(|| {
                    SmithersError::NoTransitionForSignal {
                        step: current_step_name.clone(),
                        signal: sig.clone(),
                    }
                })?;
                (sig, next)
            }
        };

        *pass_counts.entry(current_step_name.clone()).or_insert(0) += 1;

        write_checkpoint(
            &feature_dir,
            &Checkpoint {
                loop_name: workflow.name.clone(),
                current_step: current_step_name.clone(),
                last_signal: signal.clone(),
                iteration,
                prompt: prompt.to_string(),
                pass_counts: pass_counts.clone(),
            },
        )?;
        incoming_signal = Some(signal.clone());

        if next == LOOP_COMPLETE {
            eprintln!("  Signal: {signal} -> LOOP_COMPLETE");
            return Ok(());
        }

        eprintln!("  Signal: {signal} -> {next}");
        current_step_name = next;

        // Check SIGINT between steps.
        if shutdown.load(Ordering::Acquire) {
            return Err(SmithersError::Interrupted);
        }
    }

    Err(SmithersError::MaxIterations {
        max: workflow.max_iterations,
    })
}

/// Grouped parameters for [`execute_agent_step`], avoiding a long argument list.
struct AgentStepContext<'a> {
    agent: &'a Agent,
    backend_instance: &'a (Box<dyn Backend>, OutputFormat),
    invoke_params: &'a InvokeParams,
    max_retries: u32,
    step_name: &'a str,
    prompt_ctx: &'a PromptContext<'a>,
}

/// Executes an agent step with retry logic. Returns the signal name.
///
/// The initial attempt is not counted as a retry. After a failed attempt,
/// up to `max_retries` additional attempts are made. Total attempts = 1 + max_retries.
async fn execute_agent_step(
    ctx: &AgentStepContext<'_>,
    task_prompt: &str,
    shutdown: &AtomicBool,
) -> Result<String, SmithersError> {
    let (backend, format) = ctx.backend_instance;
    let valid_signals: Vec<&str> = ctx.agent.outputs.keys().map(|s| s.as_str()).collect();
    let max_retries = ctx.max_retries;
    let step_name = ctx.step_name;
    let mut retries = 0u32;
    let mut retry_context: Option<String> = None;

    loop {
        let prompt = assemble_prompt(
            ctx.agent,
            task_prompt,
            retry_context.as_deref(),
            ctx.prompt_ctx,
        );
        let result = backend
            .invoke(&prompt, *format, true, ctx.invoke_params)
            .await;

        if shutdown.load(Ordering::Acquire) {
            return Err(SmithersError::Interrupted);
        }

        match result {
            Ok(output) => match parse_signal(&output, &valid_signals, *format) {
                Ok(sig) => return Ok(sig),
                Err(invalid) => {
                    if retries < max_retries {
                        retries += 1;
                        retry_context = Some(format!(
                            "Your previous response did not contain a valid output signal. {invalid}"
                        ));
                    } else {
                        return Err(SmithersError::MaxRetries {
                            step: step_name.to_string(),
                            retries,
                            max_retries,
                            last_error: invalid.to_string(),
                        });
                    }
                }
            },
            Err(e) => {
                if retries < max_retries {
                    retries += 1;
                    // Backend errors get no prompt injection — the backend didn't
                    // produce output, so there's nothing to reason about.
                    retry_context = None;
                    eprintln!(
                        "  warning: backend error on attempt {retries}/{max_retries}, retrying: {e}"
                    );
                } else {
                    return Err(SmithersError::MaxRetries {
                        step: step_name.to_string(),
                        retries,
                        max_retries,
                        last_error: e.to_string(),
                    });
                }
            }
        }
    }
}

/// Executes a hook step. Returns the signal name.
async fn execute_hook_step(
    hook_path: &Path,
    transitions: &indexmap::IndexMap<String, String>,
    shutdown: &AtomicBool,
) -> Result<String, SmithersError> {
    let mut cmd = Command::new(hook_path);
    cmd.stdout(Stdio::piped());
    cmd.stderr(Stdio::inherit());
    cmd.stdin(Stdio::null());

    let mut child = cmd.spawn()?;

    let stdout = child.stdout.take().expect("stdout was piped");
    let stdout_buf = tee_stdout(stdout, None).await?;
    let _ = stdout_buf; // Hook stdout is displayed but not forwarded.

    let status = child.wait().await?;

    if shutdown.load(Ordering::Acquire) {
        return Err(SmithersError::Interrupted);
    }

    let sig = signal_from_exit_status(status, transitions)?;
    Ok(sig)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checkpoint::read_checkpoint;
    use crate::config::BackendConfig;
    use crate::workflow::{HookStep, Step};
    use indexmap::IndexMap;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use tempfile::tempdir;

    /// Creates an executable bash script in `dir` and returns its path.
    fn create_script(dir: &Path, name: &str, body: &str) -> PathBuf {
        let path = dir.join(name);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(&path, format!("#!/bin/bash\n{body}")).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    /// Creates an agent `.md` file at `smithers_dir/<relative_path>`.
    fn create_agent_file(smithers_dir: &Path, relative_path: &str, outputs: &[(&str, &str)]) {
        let path = smithers_dir.join(relative_path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut yaml = String::new();
        for (k, v) in outputs {
            yaml.push_str(&format!("  {k}: \"{v}\"\n"));
        }
        let content = format!(
            "---\nname: test-agent\ndescription: A test agent\noutputs:\n{yaml}---\n\nYou are a test agent."
        );
        fs::write(&path, content).unwrap();
    }

    fn make_config(command: &str, args: Vec<String>, max_retries: u32) -> Config {
        let mut custom = HashMap::new();
        custom.insert(
            "mock".to_string(),
            crate::config::CustomBackendDef {
                command: command.to_string(),
                invariant_args: args,
            },
        );
        Config {
            backend: BackendConfig {
                name: "mock".to_string(),
                model: None,
                caveman: None,
                params: HashMap::new(),
                custom,
            },
            max_retries,
        }
    }

    fn make_agent_step(agent_path: &str, transitions: Vec<(&str, &str)>) -> Step {
        let mut t = HashMap::new();
        for (k, v) in transitions {
            t.insert(k.to_string(), v.to_string());
        }
        Step::Agent(AgentStep {
            agent: PathBuf::from(agent_path),
            backend: None,
            max_retries: None,
            transitions: t,
            limit: None,
        })
    }

    fn make_hook_step(hook_path: &str, transitions: Vec<(&str, &str)>) -> Step {
        let mut t = IndexMap::new();
        for (k, v) in transitions {
            t.insert(k.to_string(), v.to_string());
        }
        Step::Hook(HookStep {
            hook: PathBuf::from(hook_path),
            transitions: t,
            limit: None,
        })
    }

    fn make_workflow(entry: &str, max_iterations: u32, steps: Vec<(&str, Step)>) -> Workflow {
        let mut map = IndexMap::new();
        for (name, step) in steps {
            map.insert(name.to_string(), step);
        }
        Workflow {
            name: "test-loop".to_string(),
            entry: entry.to_string(),
            max_iterations,
            steps: map,
        }
    }

    fn no_shutdown() -> Arc<AtomicBool> {
        Arc::new(AtomicBool::new(false))
    }

    // ── Agent: LOOP_COMPLETE on first step ──────────────────────────

    #[tokio::test]
    #[cfg(unix)]
    async fn loop_complete_on_first_step() {
        let dir = tempdir().unwrap();
        let sd = dir.path();

        let script = create_script(sd, "mock-backend.sh", "cat > /dev/null\necho PASS\n");
        create_agent_file(
            sd,
            "agents/reviewer.md",
            &[("PASS", "Good"), ("FAIL", "Bad")],
        );

        let workflow = make_workflow(
            "code",
            10,
            vec![(
                "code",
                make_agent_step(
                    "agents/reviewer.md",
                    vec![("PASS", "LOOP_COMPLETE"), ("FAIL", "code")],
                ),
            )],
        );
        let config = make_config(script.to_str().unwrap(), vec![], 3);

        let result = run_loop(
            &workflow,
            &config,
            sd,
            "feat",
            "Fix the bug",
            None,
            no_shutdown(),
        )
        .await;
        assert!(result.is_ok(), "expected Ok, got: {result:?}");

        let cp = read_checkpoint(&sd.join("features/feat")).unwrap();
        assert_eq!(cp.loop_name, "test-loop");
        assert_eq!(cp.current_step, "code");
        assert_eq!(cp.last_signal, "PASS");
        assert_eq!(cp.iteration, 1);
        assert_eq!(cp.prompt, "Fix the bug");
    }

    // ── Max iterations exceeded ─────────────────────────────────────

    #[tokio::test]
    #[cfg(unix)]
    async fn max_iterations_exceeded() {
        let dir = tempdir().unwrap();
        let sd = dir.path();

        let script = create_script(sd, "mock-backend.sh", "cat > /dev/null\necho PASS\n");
        create_agent_file(sd, "agents/reviewer.md", &[("PASS", "Good")]);

        // PASS transitions back to the same step — infinite loop capped by max_iterations.
        let workflow = make_workflow(
            "code",
            2,
            vec![(
                "code",
                make_agent_step("agents/reviewer.md", vec![("PASS", "code")]),
            )],
        );
        let config = make_config(script.to_str().unwrap(), vec![], 3);

        let result = run_loop(
            &workflow,
            &config,
            sd,
            "feat",
            "Fix the bug",
            None,
            no_shutdown(),
        )
        .await;
        assert!(
            matches!(result, Err(SmithersError::MaxIterations { max: 2 })),
            "expected MaxIterations, got: {result:?}"
        );
    }

    // ── Agent retry on InvalidSignal then succeeds ──────────────────

    #[tokio::test]
    #[cfg(unix)]
    async fn agent_retry_invalid_signal_then_succeeds() {
        let dir = tempdir().unwrap();
        let sd = dir.path();
        let state_file = sd.join("state");

        // First call: outputs "INVALID", second call: outputs "PASS".
        let script = create_script(
            sd,
            "mock-backend.sh",
            "cat > /dev/null\n\
             STATE=\"$1\"\n\
             COUNT=$(cat \"$STATE\" 2>/dev/null || echo 0)\n\
             COUNT=$((COUNT + 1))\n\
             echo $COUNT > \"$STATE\"\n\
             if [ $COUNT -lt 2 ]; then\n\
               echo INVALID\n\
             else\n\
               echo PASS\n\
             fi\n",
        );
        create_agent_file(
            sd,
            "agents/reviewer.md",
            &[("PASS", "Good"), ("FAIL", "Bad")],
        );

        let workflow = make_workflow(
            "code",
            10,
            vec![(
                "code",
                make_agent_step(
                    "agents/reviewer.md",
                    vec![("PASS", "LOOP_COMPLETE"), ("FAIL", "code")],
                ),
            )],
        );
        let config = make_config(
            script.to_str().unwrap(),
            vec![state_file.to_str().unwrap().to_string()],
            3,
        );

        let result = run_loop(
            &workflow,
            &config,
            sd,
            "feat",
            "Fix the bug",
            None,
            no_shutdown(),
        )
        .await;
        assert!(result.is_ok(), "expected Ok after retry, got: {result:?}");
    }

    // ── Agent retry on BackendError then succeeds ───────────────────

    #[tokio::test]
    #[cfg(unix)]
    async fn agent_retry_backend_error_then_succeeds() {
        let dir = tempdir().unwrap();
        let sd = dir.path();
        let state_file = sd.join("state");

        // First call: exits 1, second call: outputs "PASS".
        let script = create_script(
            sd,
            "mock-backend.sh",
            "cat > /dev/null\n\
             STATE=\"$1\"\n\
             COUNT=$(cat \"$STATE\" 2>/dev/null || echo 0)\n\
             COUNT=$((COUNT + 1))\n\
             echo $COUNT > \"$STATE\"\n\
             if [ $COUNT -lt 2 ]; then\n\
               exit 1\n\
             else\n\
               echo PASS\n\
             fi\n",
        );
        create_agent_file(
            sd,
            "agents/reviewer.md",
            &[("PASS", "Good"), ("FAIL", "Bad")],
        );

        let workflow = make_workflow(
            "code",
            10,
            vec![(
                "code",
                make_agent_step(
                    "agents/reviewer.md",
                    vec![("PASS", "LOOP_COMPLETE"), ("FAIL", "code")],
                ),
            )],
        );
        let config = make_config(
            script.to_str().unwrap(),
            vec![state_file.to_str().unwrap().to_string()],
            3,
        );

        let result = run_loop(
            &workflow,
            &config,
            sd,
            "feat",
            "Fix the bug",
            None,
            no_shutdown(),
        )
        .await;
        assert!(result.is_ok(), "expected Ok after retry, got: {result:?}");
    }

    // ── Max retries exhausted ───────────────────────────────────────

    #[tokio::test]
    #[cfg(unix)]
    async fn max_retries_exhausted() {
        let dir = tempdir().unwrap();
        let sd = dir.path();

        // Always outputs an invalid signal.
        let script = create_script(sd, "mock-backend.sh", "cat > /dev/null\necho INVALID\n");
        create_agent_file(
            sd,
            "agents/reviewer.md",
            &[("PASS", "Good"), ("FAIL", "Bad")],
        );

        let workflow = make_workflow(
            "code",
            10,
            vec![(
                "code",
                make_agent_step(
                    "agents/reviewer.md",
                    vec![("PASS", "LOOP_COMPLETE"), ("FAIL", "code")],
                ),
            )],
        );
        let config = make_config(script.to_str().unwrap(), vec![], 1);

        let result = run_loop(
            &workflow,
            &config,
            sd,
            "feat",
            "Fix the bug",
            None,
            no_shutdown(),
        )
        .await;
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

    // ── Hook: exit 0 follows first transition ───────────────────────

    #[tokio::test]
    #[cfg(unix)]
    async fn hook_exit_zero_completes_loop() {
        let dir = tempdir().unwrap();
        let sd = dir.path();

        create_script(sd, "hooks/check.sh", "echo hook-ok\n");

        let workflow = make_workflow(
            "check",
            10,
            vec![(
                "check",
                make_hook_step(
                    "hooks/check.sh",
                    vec![("PASS", "LOOP_COMPLETE"), ("FAIL", "check")],
                ),
            )],
        );
        // Config with a dummy backend (unused — no agent steps).
        let config = make_config("/bin/true", vec![], 3);

        let result = run_loop(
            &workflow,
            &config,
            sd,
            "feat",
            "Fix the bug",
            None,
            no_shutdown(),
        )
        .await;
        assert!(result.is_ok(), "expected Ok, got: {result:?}");

        let cp = read_checkpoint(&sd.join("features/feat")).unwrap();
        assert_eq!(cp.last_signal, "PASS");
    }

    // ── Hook: exit 1 follows second (fail) transition ───────────────

    #[tokio::test]
    #[cfg(unix)]
    async fn hook_exit_nonzero_follows_fail_transition() {
        let dir = tempdir().unwrap();
        let sd = dir.path();

        create_script(sd, "hooks/check.sh", "exit 1\n");

        let workflow = make_workflow(
            "check",
            10,
            vec![(
                "check",
                make_hook_step(
                    "hooks/check.sh",
                    vec![("PASS", "check"), ("FAIL", "LOOP_COMPLETE")],
                ),
            )],
        );
        let config = make_config("/bin/true", vec![], 3);

        let result = run_loop(
            &workflow,
            &config,
            sd,
            "feat",
            "Fix the bug",
            None,
            no_shutdown(),
        )
        .await;
        assert!(
            result.is_ok(),
            "expected Ok via FAIL→LOOP_COMPLETE, got: {result:?}"
        );

        let cp = read_checkpoint(&sd.join("features/feat")).unwrap();
        assert_eq!(cp.last_signal, "FAIL");
    }

    // ── SIGINT flag returns Interrupted ──────────────────────────────

    #[tokio::test]
    #[cfg(unix)]
    async fn sigint_flag_returns_interrupted() {
        let dir = tempdir().unwrap();
        let sd = dir.path();

        // Backend succeeds, but SIGINT flag is pre-set.
        let script = create_script(sd, "mock-backend.sh", "cat > /dev/null\necho PASS\n");
        create_agent_file(sd, "agents/reviewer.md", &[("PASS", "Good")]);

        let workflow = make_workflow(
            "code",
            10,
            vec![(
                "code",
                make_agent_step("agents/reviewer.md", vec![("PASS", "LOOP_COMPLETE")]),
            )],
        );
        let config = make_config(script.to_str().unwrap(), vec![], 3);

        let shutdown = Arc::new(AtomicBool::new(true));
        let result = run_loop(
            &workflow,
            &config,
            sd,
            "feat",
            "Fix the bug",
            None,
            shutdown,
        )
        .await;
        assert!(
            matches!(result, Err(SmithersError::Interrupted)),
            "expected Interrupted, got: {result:?}"
        );
    }

    // ── Resume from checkpoint ──────────────────────────────────────

    #[tokio::test]
    #[cfg(unix)]
    async fn resume_continues_from_checkpoint() {
        let dir = tempdir().unwrap();
        let sd = dir.path();

        let script = create_script(sd, "mock-backend.sh", "cat > /dev/null\necho PASS\n");
        create_agent_file(
            sd,
            "agents/reviewer.md",
            &[("PASS", "Good"), ("FAIL", "Bad")],
        );

        // Write a checkpoint as if step_a completed with signal PASS.
        let feature_dir = sd.join("features/feat");
        fs::create_dir_all(&feature_dir).unwrap();
        write_checkpoint(
            &feature_dir,
            &Checkpoint {
                loop_name: "test-loop".to_string(),
                current_step: "step_a".to_string(),
                last_signal: "PASS".to_string(),
                iteration: 1,
                prompt: "Fix the bug".to_string(),
                pass_counts: Default::default(),
            },
        )
        .unwrap();

        let workflow = make_workflow(
            "step_a",
            10,
            vec![
                (
                    "step_a",
                    make_agent_step(
                        "agents/reviewer.md",
                        vec![("PASS", "step_b"), ("FAIL", "step_a")],
                    ),
                ),
                (
                    "step_b",
                    make_agent_step(
                        "agents/reviewer.md",
                        vec![("PASS", "LOOP_COMPLETE"), ("FAIL", "step_b")],
                    ),
                ),
            ],
        );
        let config = make_config(script.to_str().unwrap(), vec![], 3);

        let cp = read_checkpoint(&feature_dir).unwrap();
        let result = run_loop(
            &workflow,
            &config,
            sd,
            "feat",
            "Fix the bug",
            Some(cp),
            no_shutdown(),
        )
        .await;
        assert!(result.is_ok(), "expected Ok on resume, got: {result:?}");

        // Checkpoint should now reflect step_b completing at iteration 2.
        let cp = read_checkpoint(&feature_dir).unwrap();
        assert_eq!(cp.current_step, "step_b");
        assert_eq!(cp.last_signal, "PASS");
        assert_eq!(cp.iteration, 2);
    }

    // ── Invalid caveman value surfaces as Validation error, not panic ──
    //
    // Regression: `engine::run` is public API; callers that invoke it
    // without running `validation::validate` first must still get a
    // recoverable error for a malformed `caveman` param instead of a panic.

    #[tokio::test]
    #[cfg(unix)]
    async fn invalid_caveman_value_returns_validation_error() {
        let dir = tempdir().unwrap();
        let sd = dir.path();

        let script = create_script(sd, "mock-backend.sh", "cat > /dev/null\necho PASS\n");
        create_agent_file(sd, "agents/reviewer.md", &[("PASS", "Good")]);

        let workflow = make_workflow(
            "code",
            10,
            vec![(
                "code",
                make_agent_step("agents/reviewer.md", vec![("PASS", "LOOP_COMPLETE")]),
            )],
        );
        let mut config = make_config(script.to_str().unwrap(), vec![], 3);
        config.backend.caveman = Some("bogus".to_string());

        let result = run_loop(
            &workflow,
            &config,
            sd,
            "feat",
            "Fix the bug",
            None,
            no_shutdown(),
        )
        .await;

        match result {
            Err(SmithersError::Validation(vr)) => {
                assert!(vr.has_errors());
                let msg = vr.to_string();
                assert!(msg.contains("invalid caveman level 'bogus'"), "got: {msg}");
            }
            other => panic!("expected Validation error, got: {other:?}"),
        }
    }

    // ── Malformed global caveman not masked by step override ───────────
    //
    // Regression: a bad global `caveman` value must still surface even when a
    // step-level override would resolve to a valid effective level. Previously
    // the merge-then-parse flow dropped the bad global silently when the step
    // overwrote it (e.g. `off` or `full`).
    #[tokio::test]
    #[cfg(unix)]
    async fn invalid_global_caveman_not_masked_by_step_override() {
        use crate::workflow::{BackendStepConfig, BackendStepOverride};

        let dir = tempdir().unwrap();
        let sd = dir.path();

        let script = create_script(sd, "mock-backend.sh", "cat > /dev/null\necho PASS\n");
        create_agent_file(sd, "agents/reviewer.md", &[("PASS", "Good")]);

        // Step provides a valid `caveman = "off"` override, masking the bad global.
        let mut t = HashMap::new();
        t.insert("PASS".to_string(), "LOOP_COMPLETE".to_string());

        let mut steps = IndexMap::new();
        steps.insert(
            "code".to_string(),
            Step::Agent(AgentStep {
                agent: PathBuf::from("agents/reviewer.md"),
                backend: Some(BackendStepConfig::Full(BackendStepOverride {
                    name: None,
                    model: None,
                    caveman: Some("off".to_string()),
                    params: HashMap::new(),
                })),
                max_retries: None,
                transitions: t,
                limit: None,
            }),
        );
        let workflow = Workflow {
            name: "test-loop".to_string(),
            entry: "code".to_string(),
            max_iterations: 10,
            steps,
        };

        let mut config = make_config(script.to_str().unwrap(), vec![], 3);
        config.backend.caveman = Some("bogus".to_string());

        let result = run_loop(
            &workflow,
            &config,
            sd,
            "feat",
            "Fix the bug",
            None,
            no_shutdown(),
        )
        .await;

        match result {
            Err(SmithersError::Validation(vr)) => {
                assert!(vr.has_errors());
                let msg = vr.to_string();
                assert!(msg.contains("invalid caveman level 'bogus'"), "got: {msg}");
                // Location must point at the global layer, not the step.
                assert!(
                    !msg.contains("step 'code'"),
                    "global error misreported as step-level: {msg}"
                );
            }
            other => panic!("expected Validation error, got: {other:?}"),
        }
    }

    // ── Malformed step caveman surfaces even with valid global ─────────
    #[tokio::test]
    #[cfg(unix)]
    async fn invalid_step_caveman_not_masked_by_global() {
        use crate::workflow::{BackendStepConfig, BackendStepOverride};

        let dir = tempdir().unwrap();
        let sd = dir.path();

        let script = create_script(sd, "mock-backend.sh", "cat > /dev/null\necho PASS\n");
        create_agent_file(sd, "agents/reviewer.md", &[("PASS", "Good")]);

        let mut t = HashMap::new();
        t.insert("PASS".to_string(), "LOOP_COMPLETE".to_string());

        let mut steps = IndexMap::new();
        steps.insert(
            "code".to_string(),
            Step::Agent(AgentStep {
                agent: PathBuf::from("agents/reviewer.md"),
                backend: Some(BackendStepConfig::Full(BackendStepOverride {
                    name: None,
                    model: None,
                    caveman: Some("nonsense".to_string()),
                    params: HashMap::new(),
                })),
                max_retries: None,
                transitions: t,
                limit: None,
            }),
        );
        let workflow = Workflow {
            name: "test-loop".to_string(),
            entry: "code".to_string(),
            max_iterations: 10,
            steps,
        };

        // Valid global; malformed step.
        let mut config = make_config(script.to_str().unwrap(), vec![], 3);
        config.backend.caveman = Some("full".to_string());

        let result = run_loop(
            &workflow,
            &config,
            sd,
            "feat",
            "Fix the bug",
            None,
            no_shutdown(),
        )
        .await;

        match result {
            Err(SmithersError::Validation(vr)) => {
                let msg = vr.to_string();
                assert!(
                    msg.contains("invalid caveman level 'nonsense'"),
                    "got: {msg}"
                );
                assert!(msg.contains("step 'code'"), "got: {msg}");
            }
            other => panic!("expected Validation error, got: {other:?}"),
        }
    }
}
