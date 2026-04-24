use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};

use crate::agent::parse_agent;
use crate::backend::create_backend;
use crate::checkpoint::Checkpoint;
use crate::config::Config;
use crate::engine::CavemanLevel;
use crate::error::{ValidationError, ValidationResult, ValidationWarning};
use crate::workflow::{Step, StepLimit, Workflow, LOOP_COMPLETE};

/// Run all pre-run validation checks against a parsed config and workflow.
///
/// Checks 1–2 (file existence and parsing of `config.toml` and the loop TOML)
/// happen at load time before this function is called. This function performs
/// checks 3–15 unconditionally, and checks 16–18 when `resume` is `Some`.
///
/// All errors are collected rather than failing on the first one.
pub fn validate(
    config: &Config,
    workflow: &Workflow,
    smithers_dir: &Path,
    resume: Option<&Checkpoint>,
) -> ValidationResult {
    let mut errors = Vec::new();
    let mut warnings = Vec::new();

    validate_workflow_structure(workflow, &mut errors);
    validate_default_backend(config, &mut errors);
    validate_caveman(
        config.backend.caveman.as_deref(),
        String::new(),
        &mut errors,
    );

    // Cache parsed agents to avoid redundant file I/O.
    let mut agent_cache: HashMap<PathBuf, Option<crate::agent::Agent>> = HashMap::new();

    for (step_name, step) in &workflow.steps {
        match step {
            Step::Agent(agent_step) => {
                validate_agent_step(
                    step_name,
                    agent_step,
                    config,
                    workflow,
                    smithers_dir,
                    &mut errors,
                    &mut agent_cache,
                );
            }
            Step::Hook(hook_step) => {
                validate_hook_step(step_name, hook_step, workflow, smithers_dir, &mut errors);
            }
        }
    }

    validate_overflow_cycles(workflow, &mut errors);
    validate_reachability(workflow, &mut warnings);

    if let Some(checkpoint) = resume {
        validate_checkpoint(checkpoint, workflow, &mut errors);
    }

    ValidationResult { errors, warnings }
}

/// Checks 3 and 13: entry step exists, no step named LOOP_COMPLETE.
fn validate_workflow_structure(workflow: &Workflow, errors: &mut Vec<ValidationError>) {
    for step_name in workflow.steps.keys() {
        if step_name == LOOP_COMPLETE {
            errors.push(ValidationError::ReservedStepName(step_name.clone()));
        }
    }
    if !workflow.steps.contains_key(&workflow.entry) {
        errors.push(ValidationError::EntryStepNotFound(workflow.entry.clone()));
    }
}

/// Check 9: default backend can be resolved (known or custom).
fn validate_default_backend(config: &Config, errors: &mut Vec<ValidationError>) {
    if !is_valid_backend(&config.backend.name, config) {
        errors.push(ValidationError::DefaultBackendNotDefined(
            config.backend.name.clone(),
        ));
        return;
    }

    // Check 11: default backend CLI is in PATH.
    match create_backend(&config.backend.name, config) {
        Ok(backend) => {
            if !is_command_in_path(backend.command()) {
                errors.push(ValidationError::BackendCliNotFound {
                    backend: config.backend.name.clone(),
                    command: backend.command().to_string(),
                });
            }
        }
        Err(_) => {
            errors.push(ValidationError::DefaultBackendNotDefined(
                config.backend.name.clone(),
            ));
        }
    }
}

/// Returns true if the backend name is valid (known or defined in custom).
fn is_valid_backend(name: &str, config: &Config) -> bool {
    crate::backend::factory::is_known_backend(name) || config.backend.custom.contains_key(name)
}

/// Checks 4, 6, 7, 8, 10: agent file, transitions, backend override.
fn validate_agent_step(
    step_name: &str,
    agent_step: &crate::workflow::AgentStep,
    config: &Config,
    workflow: &Workflow,
    smithers_dir: &Path,
    errors: &mut Vec<ValidationError>,
    agent_cache: &mut HashMap<PathBuf, Option<crate::agent::Agent>>,
) {
    let agent_path = smithers_dir.join(&agent_step.agent);

    // Use cached parse result if available, otherwise read and parse.
    let cache_key = agent_step.agent.clone();
    let needs_load = !agent_cache.contains_key(&cache_key);
    if needs_load {
        let result = match std::fs::read_to_string(&agent_path) {
            Ok(content) => parse_agent(&content).ok(),
            Err(_) => None,
        };
        agent_cache.insert(cache_key.clone(), result);
    }

    let cached = agent_cache.get(&cache_key).unwrap();
    match cached {
        Some(agent) => {
            for key in agent_step.transitions.keys() {
                if !agent.outputs.contains_key(key) {
                    errors.push(ValidationError::TransitionKeyNotInOutputs {
                        step: step_name.to_string(),
                        key: key.clone(),
                    });
                }
            }
            for output in agent.outputs.keys() {
                if !agent_step.transitions.contains_key(output) {
                    errors.push(ValidationError::OutputWithoutTransition {
                        step: step_name.to_string(),
                        output: output.clone(),
                    });
                }
            }
        }
        None => {
            // File was not found or failed to parse. Re-read to classify
            // the error using io::ErrorKind rather than string matching.
            match std::fs::read_to_string(&agent_path) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    errors.push(ValidationError::AgentFileNotFound {
                        path: agent_step.agent.display().to_string(),
                        reason: e.to_string(),
                    });
                }
                Err(e) => {
                    errors.push(ValidationError::AgentParseFailed {
                        path: agent_step.agent.display().to_string(),
                        reason: e.to_string(),
                    });
                }
                Ok(content) => {
                    // File is readable now — re-parse to get the error message.
                    if let Err(e) = parse_agent(&content) {
                        errors.push(ValidationError::AgentParseFailed {
                            path: agent_step.agent.display().to_string(),
                            reason: e.to_string(),
                        });
                    }
                }
            }
        }
    }

    // Check 10: per-step backend override is valid.
    if let Some(backend_config) = &agent_step.backend {
        if let Some(backend_name) = backend_config.backend_name() {
            if !is_valid_backend(backend_name, config) {
                errors.push(ValidationError::BackendOverrideNotDefined {
                    step: step_name.to_string(),
                    backend: backend_name.to_string(),
                });
            } else {
                // Check CLI is in PATH for the overridden backend.
                if let Ok(backend) = create_backend(backend_name, config) {
                    if !is_command_in_path(backend.command()) {
                        errors.push(ValidationError::BackendCliNotFound {
                            backend: backend_name.to_string(),
                            command: backend.command().to_string(),
                        });
                    }
                }
            }
        }
        validate_caveman(
            backend_config.caveman(),
            format!(" in step '{step_name}'"),
            errors,
        );
    }

    for target in agent_step.transitions.values() {
        if target != LOOP_COMPLETE && !workflow.steps.contains_key(target) {
            errors.push(ValidationError::InvalidTransitionTarget {
                step: step_name.to_string(),
                target: target.clone(),
            });
        }
    }

    validate_step_limit(step_name, agent_step.limit.as_ref(), workflow, errors);
}

/// Checks 5, 8, 12: hook script, transitions, targets.
fn validate_hook_step(
    step_name: &str,
    hook_step: &crate::workflow::HookStep,
    workflow: &Workflow,
    smithers_dir: &Path,
    errors: &mut Vec<ValidationError>,
) {
    let hook_path = smithers_dir.join(&hook_step.hook);

    if !hook_path.exists() {
        errors.push(ValidationError::HookScriptNotFound(
            hook_step.hook.display().to_string(),
        ));
    } else {
        check_executable(&hook_path, &hook_step.hook.display().to_string(), errors);
    }

    if hook_step.transitions.len() < 2 {
        errors.push(ValidationError::HookInsufficientTransitions {
            step: step_name.to_string(),
            count: hook_step.transitions.len(),
        });
    }

    for target in hook_step.transitions.values() {
        if target != LOOP_COMPLETE && !workflow.steps.contains_key(target) {
            errors.push(ValidationError::InvalidTransitionTarget {
                step: step_name.to_string(),
                target: target.clone(),
            });
        }
    }

    validate_step_limit(step_name, hook_step.limit.as_ref(), workflow, errors);
}

/// Checks on `[steps.x.limit]`: max_passes > 0, overflow not self-loop, overflow
/// target is a defined step or `LOOP_COMPLETE`.
fn validate_step_limit(
    step_name: &str,
    limit: Option<&StepLimit>,
    workflow: &Workflow,
    errors: &mut Vec<ValidationError>,
) {
    let Some(lim) = limit else { return };
    if lim.max_passes == 0 {
        errors.push(ValidationError::LimitMaxPassesZero {
            step: step_name.to_string(),
        });
    }
    if lim.overflow == step_name {
        errors.push(ValidationError::LimitOverflowSelfLoop {
            step: step_name.to_string(),
        });
    }
    if lim.overflow != LOOP_COMPLETE && !workflow.steps.contains_key(&lim.overflow) {
        errors.push(ValidationError::LimitOverflowTargetNotFound {
            step: step_name.to_string(),
            target: lim.overflow.clone(),
        });
    }
}

/// Detect cycles in the `limit.overflow`-only graph.
///
/// The engine routes from a capped step to its `limit.overflow` target without
/// executing a step and without incrementing `iteration`. If every node on a
/// cycle has a `limit` and all caps are exhausted, the loop would bounce
/// forever with no checkpoint and no respect for `workflow.max_iterations`.
/// Reject such cycles statically.
///
/// Single-node self-loops (`a.limit.overflow = "a"`) are reported separately
/// by [`validate_step_limit`] as `LimitOverflowSelfLoop` and skipped here.
fn validate_overflow_cycles(workflow: &Workflow, errors: &mut Vec<ValidationError>) {
    let mut globally_done: HashSet<String> = HashSet::new();
    for start in workflow.steps.keys() {
        if globally_done.contains(start) {
            continue;
        }
        let mut path: Vec<String> = Vec::new();
        let mut path_set: HashSet<String> = HashSet::new();
        let mut cur = start.clone();
        loop {
            if globally_done.contains(&cur) {
                break;
            }
            if path_set.contains(&cur) {
                let start_idx = path.iter().position(|x| x == &cur).unwrap();
                let mut cycle: Vec<String> = path[start_idx..].to_vec();
                cycle.push(cur.clone());
                if cycle.len() > 2 {
                    errors.push(ValidationError::LimitOverflowCycle { cycle });
                }
                break;
            }
            path.push(cur.clone());
            path_set.insert(cur.clone());
            let limit = workflow.steps.get(&cur).and_then(|s| match s {
                Step::Agent(a) => a.limit.as_ref(),
                Step::Hook(h) => h.limit.as_ref(),
            });
            match limit {
                Some(lim)
                    if lim.overflow != LOOP_COMPLETE
                        && workflow.steps.contains_key(&lim.overflow) =>
                {
                    cur = lim.overflow.clone();
                }
                _ => break,
            }
        }
        for v in path {
            globally_done.insert(v);
        }
    }
}

/// Check 15: steps unreachable from entry.
fn validate_reachability(workflow: &Workflow, warnings: &mut Vec<ValidationWarning>) {
    if !workflow.steps.contains_key(&workflow.entry) {
        return;
    }
    let reachable = reachable_steps(workflow);
    let mut unreachable: Vec<&String> = workflow
        .steps
        .keys()
        .filter(|name| !reachable.contains(name.as_str()))
        .collect();
    unreachable.sort();
    for name in unreachable {
        warnings.push(ValidationWarning::UnreachableStep(name.clone()));
    }
}

/// Checks 17–18: checkpoint loop name and step exist.
fn validate_checkpoint(
    checkpoint: &Checkpoint,
    workflow: &Workflow,
    errors: &mut Vec<ValidationError>,
) {
    if checkpoint.loop_name != workflow.name {
        errors.push(ValidationError::CheckpointLoopMismatch {
            expected: workflow.name.clone(),
            actual: checkpoint.loop_name.clone(),
        });
    }
    if !workflow.steps.contains_key(&checkpoint.current_step) {
        errors.push(ValidationError::CheckpointStepNotFound(
            checkpoint.current_step.clone(),
        ));
    }
}

/// Validate the typed `caveman` field at one scope layer.
///
/// `location` is either `""` (global `[backend]` field) or
/// `" in step '<name>'"` (per-step override). Layers are validated
/// independently — a valid step override does not silently rescue a malformed
/// global, and vice versa.
fn validate_caveman(value: Option<&str>, location: String, errors: &mut Vec<ValidationError>) {
    if let Some(v) = value {
        if CavemanLevel::parse(v).is_err() {
            errors.push(ValidationError::InvalidCavemanLevel {
                location,
                value: v.to_string(),
            });
        }
    }
}

/// BFS from `entry` to find all reachable steps.
fn reachable_steps(workflow: &Workflow) -> HashSet<String> {
    let mut visited = HashSet::new();
    let mut queue = VecDeque::new();

    visited.insert(workflow.entry.clone());
    queue.push_back(workflow.entry.clone());

    while let Some(current) = queue.pop_front() {
        if let Some(step) = workflow.steps.get(&current) {
            let mut enqueue = |target: &String| {
                if target != LOOP_COMPLETE && visited.insert(target.clone()) {
                    queue.push_back(target.clone());
                }
            };
            match step {
                Step::Agent(a) => a.transitions.values().for_each(&mut enqueue),
                Step::Hook(h) => h.transitions.values().for_each(&mut enqueue),
            }
            // Overflow targets are also reachable — a step exclusively reached
            // via another step's overflow must not be flagged unreachable.
            let limit = match step {
                Step::Agent(a) => a.limit.as_ref(),
                Step::Hook(h) => h.limit.as_ref(),
            };
            if let Some(lim) = limit {
                enqueue(&lim.overflow);
            }
        }
    }

    visited
}

/// Check if a command is available in PATH.
fn is_command_in_path(command: &str) -> bool {
    let command_path = Path::new(command);
    if command_path.is_absolute() {
        return command_path.is_file();
    }

    if let Ok(path_var) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_var) {
            if dir.join(command).is_file() {
                return true;
            }
        }
    }
    false
}

/// Check if a file has the executable bit set (Unix only).
#[cfg(unix)]
fn check_executable(path: &Path, display_path: &str, errors: &mut Vec<ValidationError>) {
    use std::os::unix::fs::PermissionsExt;
    if let Ok(metadata) = std::fs::metadata(path) {
        if metadata.permissions().mode() & 0o111 == 0 {
            errors.push(ValidationError::HookScriptNotExecutable(
                display_path.to_string(),
            ));
        }
    }
}

#[cfg(not(unix))]
fn check_executable(_path: &Path, _display_path: &str, _errors: &mut Vec<ValidationError>) {
    // On non-Unix platforms, skip the executable check.
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::path::PathBuf;

    use indexmap::IndexMap;
    use tempfile::TempDir;

    use crate::checkpoint::Checkpoint;
    use crate::config::{BackendConfig, Config, CustomBackendDef};
    use crate::error::{ValidationError, ValidationWarning};
    use crate::workflow::{
        AgentStep, BackendStepConfig, BackendStepOverride, HookStep, Step, StepLimit, Workflow,
        LOOP_COMPLETE,
    };

    use super::validate;

    // ── helpers ──────────────────────────────────────────────────────

    /// Minimal valid agent markdown content.
    fn valid_agent_md() -> &'static str {
        "---\nname: coder\ndescription: Writes code\noutputs:\n  done: Task completed\n  error: Something failed\n---\n\nYou are a coding agent.\n"
    }

    /// Agent markdown with a single output.
    fn single_output_agent_md() -> &'static str {
        "---\nname: coder\ndescription: Writes code\noutputs:\n  done: Task completed\n---\n\nYou are a coding agent.\n"
    }

    /// Build a minimal valid Config with "claude" as default (known backend).
    fn valid_config() -> Config {
        Config {
            backend: BackendConfig {
                name: "claude".into(),
                model: None,
                caveman: None,
                params: HashMap::new(),
                custom: HashMap::new(),
            },
            max_retries: 5,
        }
    }

    /// Build a config with a custom backend whose command is in PATH.
    fn config_with_custom_backend(name: &str, command: &str) -> Config {
        let mut custom = HashMap::new();
        custom.insert(
            name.into(),
            CustomBackendDef {
                command: command.into(),
                invariant_args: vec![],
            },
        );
        Config {
            backend: BackendConfig {
                name: name.into(),
                model: None,
                caveman: None,
                params: HashMap::new(),
                custom,
            },
            max_retries: 5,
        }
    }

    /// Build a minimal valid Workflow with one agent step pointing at `agent_path`.
    fn valid_workflow(agent_path: &str) -> Workflow {
        let mut transitions = HashMap::new();
        transitions.insert("done".into(), "LOOP_COMPLETE".into());
        transitions.insert("error".into(), "LOOP_COMPLETE".into());

        let mut steps = IndexMap::new();
        steps.insert(
            "code".into(),
            Step::Agent(AgentStep {
                agent: PathBuf::from(agent_path),
                backend: None,
                max_retries: None,
                transitions,
                limit: None,
            }),
        );

        Workflow {
            name: "test-loop".into(),
            entry: "code".into(),
            max_iterations: 10,
            steps,
        }
    }

    /// Write a valid agent file into `dir` and return its relative filename.
    fn write_agent_file(dir: &std::path::Path) -> String {
        let filename = "coder.md";
        std::fs::write(dir.join(filename), valid_agent_md()).unwrap();
        filename.to_string()
    }

    /// Write a hook script into `dir` with executable permissions.
    fn write_hook_script(dir: &std::path::Path, name: &str) -> String {
        let path = dir.join(name);
        std::fs::write(&path, "#!/bin/sh\nexit 0\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        name.to_string()
    }

    // ── Check 3: Entry step missing ─────────────────────────────────

    #[test]
    fn check3_entry_step_missing() {
        let dir = TempDir::new().unwrap();
        let agent_file = write_agent_file(dir.path());
        let mut wf = valid_workflow(&agent_file);
        wf.entry = "nonexistent".into();

        let result = validate(&valid_config(), &wf, dir.path(), None);
        assert!(result.errors.iter().any(|e| matches!(
            e,
            ValidationError::EntryStepNotFound(name) if name == "nonexistent"
        )));
    }

    // ── Check 4: Agent file missing ─────────────────────────────────

    #[test]
    fn check4_agent_file_missing() {
        let dir = TempDir::new().unwrap();
        let wf = valid_workflow("missing_agent.md");

        let result = validate(&valid_config(), &wf, dir.path(), None);
        assert!(result.errors.iter().any(|e| matches!(
            e,
            ValidationError::AgentFileNotFound { path, .. } if path == "missing_agent.md"
        )));
    }

    #[test]
    fn check4_agent_invalid_frontmatter() {
        let dir = TempDir::new().unwrap();
        let filename = "bad_agent.md";
        std::fs::write(dir.path().join(filename), "no frontmatter here").unwrap();

        let wf = valid_workflow(filename);
        let result = validate(&valid_config(), &wf, dir.path(), None);
        assert!(result
            .errors
            .iter()
            .any(|e| matches!(e, ValidationError::AgentParseFailed { .. })));
    }

    #[test]
    fn check4_agent_no_outputs() {
        let dir = TempDir::new().unwrap();
        let filename = "no_outputs.md";
        std::fs::write(
            dir.path().join(filename),
            "---\nname: a\ndescription: b\noutputs: {}\n---\n\nBody.\n",
        )
        .unwrap();

        let mut transitions = HashMap::new();
        transitions.insert("done".into(), "LOOP_COMPLETE".into());
        let mut steps = IndexMap::new();
        steps.insert(
            "code".into(),
            Step::Agent(AgentStep {
                agent: PathBuf::from(filename),
                backend: None,
                max_retries: None,
                transitions,
                limit: None,
            }),
        );
        let wf = Workflow {
            name: "test-loop".into(),
            entry: "code".into(),
            max_iterations: 10,
            steps,
        };

        let result = validate(&valid_config(), &wf, dir.path(), None);
        assert!(result
            .errors
            .iter()
            .any(|e| matches!(e, ValidationError::AgentParseFailed { .. })));
    }

    // ── Check 5: Hook script missing / not executable ───────────────

    #[test]
    fn check5_hook_script_missing() {
        let dir = TempDir::new().unwrap();
        let agent_file = write_agent_file(dir.path());

        let mut hook_transitions = IndexMap::new();
        hook_transitions.insert("PASS".into(), "code".into());
        hook_transitions.insert("FAIL".into(), "LOOP_COMPLETE".into());

        let mut transitions = HashMap::new();
        transitions.insert("done".into(), "check".into());
        transitions.insert("error".into(), "LOOP_COMPLETE".into());

        let mut steps = IndexMap::new();
        steps.insert(
            "code".into(),
            Step::Agent(AgentStep {
                agent: PathBuf::from(&agent_file),
                backend: None,
                max_retries: None,
                transitions,
                limit: None,
            }),
        );
        steps.insert(
            "check".into(),
            Step::Hook(HookStep {
                hook: PathBuf::from("missing_hook.sh"),
                transitions: hook_transitions,
                limit: None,
            }),
        );

        let wf = Workflow {
            name: "test-loop".into(),
            entry: "code".into(),
            max_iterations: 10,
            steps,
        };

        let result = validate(&valid_config(), &wf, dir.path(), None);
        assert!(result.errors.iter().any(|e| matches!(
            e,
            ValidationError::HookScriptNotFound(path) if path == "missing_hook.sh"
        )));
    }

    #[cfg(unix)]
    #[test]
    fn check5_hook_script_not_executable() {
        use std::os::unix::fs::PermissionsExt;

        let dir = TempDir::new().unwrap();
        let agent_file = write_agent_file(dir.path());

        let hook_name = "check.sh";
        let hook_path = dir.path().join(hook_name);
        std::fs::write(&hook_path, "#!/bin/sh\nexit 0\n").unwrap();
        std::fs::set_permissions(&hook_path, std::fs::Permissions::from_mode(0o644)).unwrap();

        let mut hook_transitions = IndexMap::new();
        hook_transitions.insert("PASS".into(), "code".into());
        hook_transitions.insert("FAIL".into(), "LOOP_COMPLETE".into());

        let mut transitions = HashMap::new();
        transitions.insert("done".into(), "check".into());
        transitions.insert("error".into(), "LOOP_COMPLETE".into());

        let mut steps = IndexMap::new();
        steps.insert(
            "code".into(),
            Step::Agent(AgentStep {
                agent: PathBuf::from(&agent_file),
                backend: None,
                max_retries: None,
                transitions,
                limit: None,
            }),
        );
        steps.insert(
            "check".into(),
            Step::Hook(HookStep {
                hook: PathBuf::from(hook_name),
                transitions: hook_transitions,
                limit: None,
            }),
        );

        let wf = Workflow {
            name: "test-loop".into(),
            entry: "code".into(),
            max_iterations: 10,
            steps,
        };

        let result = validate(&valid_config(), &wf, dir.path(), None);
        assert!(result.errors.iter().any(|e| matches!(
            e,
            ValidationError::HookScriptNotExecutable(path) if path == hook_name
        )));
    }

    // ── Check 6: Transition key not in agent outputs ────────────────

    #[test]
    fn check6_transition_key_not_in_outputs() {
        let dir = TempDir::new().unwrap();
        let filename = "coder.md";
        std::fs::write(dir.path().join(filename), single_output_agent_md()).unwrap();

        let mut transitions = HashMap::new();
        transitions.insert("done".into(), "LOOP_COMPLETE".into());
        transitions.insert("bogus_signal".into(), "LOOP_COMPLETE".into());

        let mut steps = IndexMap::new();
        steps.insert(
            "code".into(),
            Step::Agent(AgentStep {
                agent: PathBuf::from(filename),
                backend: None,
                max_retries: None,
                transitions,
                limit: None,
            }),
        );

        let wf = Workflow {
            name: "test-loop".into(),
            entry: "code".into(),
            max_iterations: 10,
            steps,
        };

        let result = validate(&valid_config(), &wf, dir.path(), None);
        assert!(result.errors.iter().any(|e| matches!(
            e,
            ValidationError::TransitionKeyNotInOutputs { step, key }
                if step == "code" && key == "bogus_signal"
        )));
    }

    // ── Check 7: Agent output with no transition ────────────────────

    #[test]
    fn check7_output_without_transition() {
        let dir = TempDir::new().unwrap();
        let filename = "coder.md";
        // Agent has two outputs: done, error
        std::fs::write(dir.path().join(filename), valid_agent_md()).unwrap();

        // Only provide transition for "done", omit "error"
        let mut transitions = HashMap::new();
        transitions.insert("done".into(), "LOOP_COMPLETE".into());

        let mut steps = IndexMap::new();
        steps.insert(
            "code".into(),
            Step::Agent(AgentStep {
                agent: PathBuf::from(filename),
                backend: None,
                max_retries: None,
                transitions,
                limit: None,
            }),
        );

        let wf = Workflow {
            name: "test-loop".into(),
            entry: "code".into(),
            max_iterations: 10,
            steps,
        };

        let result = validate(&valid_config(), &wf, dir.path(), None);
        assert!(result.errors.iter().any(|e| matches!(
            e,
            ValidationError::OutputWithoutTransition { step, output }
                if step == "code" && output == "error"
        )));
    }

    // ── Check 8: Invalid transition target ──────────────────────────

    #[test]
    fn check8_invalid_transition_target() {
        let dir = TempDir::new().unwrap();
        let agent_file = write_agent_file(dir.path());

        let mut transitions = HashMap::new();
        transitions.insert("done".into(), "nonexistent_step".into());
        transitions.insert("error".into(), "LOOP_COMPLETE".into());

        let mut steps = IndexMap::new();
        steps.insert(
            "code".into(),
            Step::Agent(AgentStep {
                agent: PathBuf::from(&agent_file),
                backend: None,
                max_retries: None,
                transitions,
                limit: None,
            }),
        );

        let wf = Workflow {
            name: "test-loop".into(),
            entry: "code".into(),
            max_iterations: 10,
            steps,
        };

        let result = validate(&valid_config(), &wf, dir.path(), None);
        assert!(result.errors.iter().any(|e| matches!(
            e,
            ValidationError::InvalidTransitionTarget { step, target }
                if step == "code" && target == "nonexistent_step"
        )));
    }

    // ── Check 9: Default backend not defined ────────────────────────

    #[test]
    fn check9_default_backend_not_defined() {
        let dir = TempDir::new().unwrap();
        let agent_file = write_agent_file(dir.path());
        let wf = valid_workflow(&agent_file);

        let config = Config {
            backend: BackendConfig {
                name: "nonexistent_backend".into(),
                model: None,
                caveman: None,
                params: HashMap::new(),
                custom: HashMap::new(),
            },
            max_retries: 5,
        };

        let result = validate(&config, &wf, dir.path(), None);
        assert!(result.errors.iter().any(|e| matches!(
            e,
            ValidationError::DefaultBackendNotDefined(name)
                if name == "nonexistent_backend"
        )));
    }

    // ── Check 10: Per-step backend override not valid ───────────────

    #[test]
    fn check10_backend_override_not_defined() {
        let dir = TempDir::new().unwrap();
        let agent_file = write_agent_file(dir.path());

        let mut transitions = HashMap::new();
        transitions.insert("done".into(), "LOOP_COMPLETE".into());
        transitions.insert("error".into(), "LOOP_COMPLETE".into());

        let mut steps = IndexMap::new();
        steps.insert(
            "code".into(),
            Step::Agent(AgentStep {
                agent: PathBuf::from(&agent_file),
                backend: Some(BackendStepConfig::Name("missing_backend".into())),
                max_retries: None,
                transitions,
                limit: None,
            }),
        );

        let wf = Workflow {
            name: "test-loop".into(),
            entry: "code".into(),
            max_iterations: 10,
            steps,
        };

        let result = validate(&valid_config(), &wf, dir.path(), None);
        assert!(result.errors.iter().any(|e| matches!(
            e,
            ValidationError::BackendOverrideNotDefined { step, backend }
                if step == "code" && backend == "missing_backend"
        )));
    }

    // ── Check 11: Backend CLI not in PATH ───────────────────────────

    #[test]
    fn check11_backend_cli_not_found() {
        let dir = TempDir::new().unwrap();
        let agent_file = write_agent_file(dir.path());
        let wf = valid_workflow(&agent_file);

        let config = config_with_custom_backend("broken", "smithers_nonexistent_binary_xyz");

        let result = validate(&config, &wf, dir.path(), None);
        assert!(result.errors.iter().any(|e| matches!(
            e,
            ValidationError::BackendCliNotFound { backend, command }
                if backend == "broken" && command == "smithers_nonexistent_binary_xyz"
        )));
    }

    // ── Check 12: Hook with < 2 transitions ─────────────────────────

    #[test]
    fn check12_hook_insufficient_transitions() {
        let dir = TempDir::new().unwrap();
        let agent_file = write_agent_file(dir.path());
        let hook_file = write_hook_script(dir.path(), "check.sh");

        let mut hook_transitions = IndexMap::new();
        hook_transitions.insert("PASS".into(), "code".into());
        // Only 1 transition — should fail

        let mut transitions = HashMap::new();
        transitions.insert("done".into(), "check".into());
        transitions.insert("error".into(), "LOOP_COMPLETE".into());

        let mut steps = IndexMap::new();
        steps.insert(
            "code".into(),
            Step::Agent(AgentStep {
                agent: PathBuf::from(&agent_file),
                backend: None,
                max_retries: None,
                transitions,
                limit: None,
            }),
        );
        steps.insert(
            "check".into(),
            Step::Hook(HookStep {
                hook: PathBuf::from(&hook_file),
                transitions: hook_transitions,
                limit: None,
            }),
        );

        let wf = Workflow {
            name: "test-loop".into(),
            entry: "code".into(),
            max_iterations: 10,
            steps,
        };

        let result = validate(&valid_config(), &wf, dir.path(), None);
        assert!(result.errors.iter().any(|e| matches!(
            e,
            ValidationError::HookInsufficientTransitions { step, count }
                if step == "check" && *count == 1
        )));
    }

    // ── Check 13: Step named LOOP_COMPLETE ──���───────────────────────

    #[test]
    fn check13_reserved_step_name() {
        let dir = TempDir::new().unwrap();
        let agent_file = write_agent_file(dir.path());

        let mut transitions = HashMap::new();
        transitions.insert("done".into(), "LOOP_COMPLETE".into());
        transitions.insert("error".into(), "LOOP_COMPLETE".into());

        let mut steps = IndexMap::new();
        steps.insert(
            "code".into(),
            Step::Agent(AgentStep {
                agent: PathBuf::from(&agent_file),
                backend: None,
                max_retries: None,
                transitions: transitions.clone(),
                limit: None,
            }),
        );
        steps.insert(
            "LOOP_COMPLETE".into(),
            Step::Agent(AgentStep {
                agent: PathBuf::from(&agent_file),
                backend: None,
                max_retries: None,
                transitions,
                limit: None,
            }),
        );

        let wf = Workflow {
            name: "test-loop".into(),
            entry: "code".into(),
            max_iterations: 10,
            steps,
        };

        let result = validate(&valid_config(), &wf, dir.path(), None);
        assert!(result.errors.iter().any(
            |e| matches!(e, ValidationError::ReservedStepName(name) if name == "LOOP_COMPLETE")
        ));
    }

    // ── Check 15: Unreachable step ──────────────────────────────────

    #[test]
    fn check15_unreachable_step() {
        let dir = TempDir::new().unwrap();
        let agent_file = write_agent_file(dir.path());

        let mut transitions = HashMap::new();
        transitions.insert("done".into(), "LOOP_COMPLETE".into());
        transitions.insert("error".into(), "LOOP_COMPLETE".into());

        let mut steps = IndexMap::new();
        steps.insert(
            "code".into(),
            Step::Agent(AgentStep {
                agent: PathBuf::from(&agent_file),
                backend: None,
                max_retries: None,
                transitions: transitions.clone(),
                limit: None,
            }),
        );
        // "orphan" is never targeted by any transition
        steps.insert(
            "orphan".into(),
            Step::Agent(AgentStep {
                agent: PathBuf::from(&agent_file),
                backend: None,
                max_retries: None,
                transitions,
                limit: None,
            }),
        );

        let wf = Workflow {
            name: "test-loop".into(),
            entry: "code".into(),
            max_iterations: 10,
            steps,
        };

        let result = validate(&valid_config(), &wf, dir.path(), None);
        assert!(!result.has_errors());
        assert!(result
            .warnings
            .iter()
            .any(|w| matches!(w, ValidationWarning::UnreachableStep(name) if name == "orphan")));
    }

    // ── Checks 16–18: Resume checkpoint scenarios ───────────────────

    #[test]
    fn check17_checkpoint_loop_mismatch() {
        let dir = TempDir::new().unwrap();
        let agent_file = write_agent_file(dir.path());
        let wf = valid_workflow(&agent_file);

        let checkpoint = Checkpoint {
            loop_name: "wrong-loop".into(),
            current_step: "code".into(),
            last_signal: "done".into(),
            iteration: 1,
            prompt: "Fix the bug".into(),
            pass_counts: Default::default(),
        };

        let result = validate(&valid_config(), &wf, dir.path(), Some(&checkpoint));
        assert!(result.errors.iter().any(|e| matches!(
            e,
            ValidationError::CheckpointLoopMismatch { expected, actual }
                if expected == "test-loop" && actual == "wrong-loop"
        )));
    }

    #[test]
    fn check18_checkpoint_step_not_found() {
        let dir = TempDir::new().unwrap();
        let agent_file = write_agent_file(dir.path());
        let wf = valid_workflow(&agent_file);

        let checkpoint = Checkpoint {
            loop_name: "test-loop".into(),
            current_step: "deleted_step".into(),
            last_signal: "done".into(),
            iteration: 1,
            prompt: "Fix the bug".into(),
            pass_counts: Default::default(),
        };

        let result = validate(&valid_config(), &wf, dir.path(), Some(&checkpoint));
        assert!(result.errors.iter().any(|e| matches!(
            e,
            ValidationError::CheckpointStepNotFound(step) if step == "deleted_step"
        )));
    }

    #[test]
    fn checkpoint_valid_resume() {
        let dir = TempDir::new().unwrap();
        let agent_file = write_agent_file(dir.path());
        let wf = valid_workflow(&agent_file);

        let checkpoint = Checkpoint {
            loop_name: "test-loop".into(),
            current_step: "code".into(),
            last_signal: "done".into(),
            iteration: 1,
            prompt: "Fix the bug".into(),
            pass_counts: Default::default(),
        };

        let result = validate(&valid_config(), &wf, dir.path(), Some(&checkpoint));
        assert!(!result.has_errors());
    }

    // ── Valid config → no errors, no warnings ───────────────────────

    #[test]
    fn valid_config_no_errors_no_warnings() {
        let dir = TempDir::new().unwrap();
        let agent_file = write_agent_file(dir.path());
        let wf = valid_workflow(&agent_file);

        let result = validate(&valid_config(), &wf, dir.path(), None);
        // claude is a known backend but won't be in PATH in test — filter that
        let non_cli_errors: Vec<_> = result
            .errors
            .iter()
            .filter(|e| !matches!(e, ValidationError::BackendCliNotFound { .. }))
            .collect();
        assert!(
            non_cli_errors.is_empty(),
            "unexpected errors: {non_cli_errors:?}"
        );
        assert!(result.warnings.is_empty());
    }

    // ── Caveman reserved key ────────────────────────────────────────

    #[test]
    fn caveman_global_bogus_value_rejected() {
        let dir = TempDir::new().unwrap();
        let agent_file = write_agent_file(dir.path());
        let wf = valid_workflow(&agent_file);

        let mut config = valid_config();
        config.backend.caveman = Some("bogus".into());

        let result = validate(&config, &wf, dir.path(), None);
        assert!(result.errors.iter().any(|e| matches!(
            e,
            ValidationError::InvalidCavemanLevel { location, value }
                if location.is_empty() && value == "bogus"
        )));
    }

    #[test]
    fn caveman_step_bogus_value_rejected() {
        let dir = TempDir::new().unwrap();
        let agent_file = write_agent_file(dir.path());

        let mut transitions = HashMap::new();
        transitions.insert("done".into(), "LOOP_COMPLETE".into());
        transitions.insert("error".into(), "LOOP_COMPLETE".into());

        let mut steps = IndexMap::new();
        steps.insert(
            "code".into(),
            Step::Agent(AgentStep {
                agent: PathBuf::from(&agent_file),
                backend: Some(BackendStepConfig::Full(BackendStepOverride {
                    name: None,
                    model: None,
                    caveman: Some("nonsense".into()),
                    params: HashMap::new(),
                })),
                max_retries: None,
                transitions,
                limit: None,
            }),
        );

        let wf = Workflow {
            name: "test-loop".into(),
            entry: "code".into(),
            max_iterations: 10,
            steps,
        };

        let result = validate(&valid_config(), &wf, dir.path(), None);
        assert!(result.errors.iter().any(|e| matches!(
            e,
            ValidationError::InvalidCavemanLevel { location, value }
                if location == " in step 'code'" && value == "nonsense"
        )));
    }

    #[test]
    fn caveman_off_accepted_at_both_layers() {
        let dir = TempDir::new().unwrap();
        let agent_file = write_agent_file(dir.path());

        let mut transitions = HashMap::new();
        transitions.insert("done".into(), "LOOP_COMPLETE".into());
        transitions.insert("error".into(), "LOOP_COMPLETE".into());

        let mut steps = IndexMap::new();
        steps.insert(
            "code".into(),
            Step::Agent(AgentStep {
                agent: PathBuf::from(&agent_file),
                backend: Some(BackendStepConfig::Full(BackendStepOverride {
                    name: None,
                    model: None,
                    caveman: Some("off".into()),
                    params: HashMap::new(),
                })),
                max_retries: None,
                transitions,
                limit: None,
            }),
        );

        let wf = Workflow {
            name: "test-loop".into(),
            entry: "code".into(),
            max_iterations: 10,
            steps,
        };

        let mut config = valid_config();
        config.backend.caveman = Some("OFF".into());

        let result = validate(&config, &wf, dir.path(), None);
        assert!(
            !result
                .errors
                .iter()
                .any(|e| matches!(e, ValidationError::InvalidCavemanLevel { .. })),
            "unexpected caveman error: {:?}",
            result.errors
        );
    }

    #[test]
    fn caveman_all_six_levels_accepted() {
        let dir = TempDir::new().unwrap();
        let agent_file = write_agent_file(dir.path());
        let wf = valid_workflow(&agent_file);

        for level in [
            "lite",
            "full",
            "ultra",
            "wenyan-lite",
            "wenyan-full",
            "wenyan-ultra",
        ] {
            let mut config = valid_config();
            config.backend.caveman = Some(level.into());
            let result = validate(&config, &wf, dir.path(), None);
            assert!(
                !result
                    .errors
                    .iter()
                    .any(|e| matches!(e, ValidationError::InvalidCavemanLevel { .. })),
                "level '{level}' unexpectedly rejected: {:?}",
                result.errors
            );
        }
    }

    // ── Multiple errors collected ───────────────────────────────────

    #[test]
    fn multiple_errors_collected() {
        let dir = TempDir::new().unwrap();
        // Don't write any agent file → check 4 will fail
        // Use a bad entry → check 3 will fail

        let mut transitions = HashMap::new();
        transitions.insert("done".into(), "LOOP_COMPLETE".into());

        let mut steps = IndexMap::new();
        steps.insert(
            "code".into(),
            Step::Agent(AgentStep {
                agent: PathBuf::from("missing.md"),
                backend: None,
                max_retries: None,
                transitions,
                limit: None,
            }),
        );

        let wf = Workflow {
            name: "test-loop".into(),
            entry: "bad_entry".into(),
            max_iterations: 10,
            steps,
        };

        let result = validate(&valid_config(), &wf, dir.path(), None);
        // Should have at least 2 errors: entry not found + agent file not found
        assert!(result.errors.len() >= 2);
        assert!(result.errors.iter().any(|e| matches!(
            e,
            ValidationError::EntryStepNotFound(name) if name == "bad_entry"
        )));
        assert!(result.errors.iter().any(|e| matches!(
            e,
            ValidationError::AgentFileNotFound { path, .. } if path == "missing.md"
        )));
    }

    // ── [steps.x.limit] validation ──────────────────────────────────

    /// Build a one-agent-step workflow whose single step is `code` and has
    /// `transitions` wired to `targets` (target step name → added as a
    /// no-transitions placeholder step).
    fn workflow_with_limit(
        dir: &std::path::Path,
        limit: Option<StepLimit>,
        extra_steps: Vec<&str>,
    ) -> Workflow {
        let agent_file = write_agent_file(dir);

        let mut transitions = HashMap::new();
        transitions.insert("done".into(), "LOOP_COMPLETE".into());
        transitions.insert("error".into(), "LOOP_COMPLETE".into());

        let mut steps = IndexMap::new();
        steps.insert(
            "code".into(),
            Step::Agent(AgentStep {
                agent: PathBuf::from(&agent_file),
                backend: None,
                max_retries: None,
                transitions,
                limit,
            }),
        );

        for name in extra_steps {
            let mut t = HashMap::new();
            t.insert("done".into(), "LOOP_COMPLETE".into());
            t.insert("error".into(), "LOOP_COMPLETE".into());
            steps.insert(
                name.into(),
                Step::Agent(AgentStep {
                    agent: PathBuf::from(&agent_file),
                    backend: None,
                    max_retries: None,
                    transitions: t,
                    limit: None,
                }),
            );
        }

        Workflow {
            name: "test-loop".into(),
            entry: "code".into(),
            max_iterations: 10,
            steps,
        }
    }

    #[test]
    fn limit_max_passes_zero_rejected() {
        let dir = TempDir::new().unwrap();
        let wf = workflow_with_limit(
            dir.path(),
            Some(StepLimit {
                max_passes: 0,
                overflow: "escalate".into(),
            }),
            vec!["escalate"],
        );

        let result = validate(&valid_config(), &wf, dir.path(), None);
        assert!(result.errors.iter().any(|e| matches!(
            e,
            ValidationError::LimitMaxPassesZero { step } if step == "code"
        )));
    }

    #[test]
    fn limit_overflow_self_loop_rejected() {
        let dir = TempDir::new().unwrap();
        let wf = workflow_with_limit(
            dir.path(),
            Some(StepLimit {
                max_passes: 3,
                overflow: "code".into(),
            }),
            vec![],
        );

        let result = validate(&valid_config(), &wf, dir.path(), None);
        assert!(result.errors.iter().any(|e| matches!(
            e,
            ValidationError::LimitOverflowSelfLoop { step } if step == "code"
        )));
    }

    #[test]
    fn limit_overflow_target_not_found_rejected() {
        let dir = TempDir::new().unwrap();
        let wf = workflow_with_limit(
            dir.path(),
            Some(StepLimit {
                max_passes: 3,
                overflow: "ghost".into(),
            }),
            vec![],
        );

        let result = validate(&valid_config(), &wf, dir.path(), None);
        assert!(result.errors.iter().any(|e| matches!(
            e,
            ValidationError::LimitOverflowTargetNotFound { step, target }
                if step == "code" && target == "ghost"
        )));
    }

    #[test]
    fn limit_overflow_loop_complete_accepted() {
        let dir = TempDir::new().unwrap();
        let wf = workflow_with_limit(
            dir.path(),
            Some(StepLimit {
                max_passes: 3,
                overflow: LOOP_COMPLETE.into(),
            }),
            vec![],
        );

        let result = validate(&valid_config(), &wf, dir.path(), None);
        assert!(
            !result.errors.iter().any(|e| matches!(
                e,
                ValidationError::LimitMaxPassesZero { .. }
                    | ValidationError::LimitOverflowSelfLoop { .. }
                    | ValidationError::LimitOverflowTargetNotFound { .. }
            )),
            "unexpected limit error: {:?}",
            result.errors
        );
    }

    #[test]
    fn limit_valid_case_no_errors() {
        let dir = TempDir::new().unwrap();
        let wf = workflow_with_limit(
            dir.path(),
            Some(StepLimit {
                max_passes: 3,
                overflow: "escalate".into(),
            }),
            vec!["escalate"],
        );

        let result = validate(&valid_config(), &wf, dir.path(), None);
        assert!(
            !result.errors.iter().any(|e| matches!(
                e,
                ValidationError::LimitMaxPassesZero { .. }
                    | ValidationError::LimitOverflowSelfLoop { .. }
                    | ValidationError::LimitOverflowTargetNotFound { .. }
            )),
            "unexpected limit error: {:?}",
            result.errors
        );
    }

    /// Two-step overflow cycle (a.overflow=b, b.overflow=a) rejected.
    #[test]
    fn limit_overflow_two_step_cycle_rejected() {
        let dir = TempDir::new().unwrap();
        let agent_file = write_agent_file(dir.path());

        let mut t_a = HashMap::new();
        t_a.insert("done".into(), "LOOP_COMPLETE".into());
        t_a.insert("error".into(), "LOOP_COMPLETE".into());
        let mut t_b = HashMap::new();
        t_b.insert("done".into(), "LOOP_COMPLETE".into());
        t_b.insert("error".into(), "LOOP_COMPLETE".into());

        let mut steps = IndexMap::new();
        steps.insert(
            "a".into(),
            Step::Agent(AgentStep {
                agent: PathBuf::from(&agent_file),
                backend: None,
                max_retries: None,
                transitions: t_a,
                limit: Some(StepLimit {
                    max_passes: 1,
                    overflow: "b".into(),
                }),
            }),
        );
        steps.insert(
            "b".into(),
            Step::Agent(AgentStep {
                agent: PathBuf::from(&agent_file),
                backend: None,
                max_retries: None,
                transitions: t_b,
                limit: Some(StepLimit {
                    max_passes: 1,
                    overflow: "a".into(),
                }),
            }),
        );

        let wf = Workflow {
            name: "test-loop".into(),
            entry: "a".into(),
            max_iterations: 10,
            steps,
        };

        let result = validate(&valid_config(), &wf, dir.path(), None);
        let cycles: Vec<_> = result
            .errors
            .iter()
            .filter_map(|e| match e {
                ValidationError::LimitOverflowCycle { cycle } => Some(cycle),
                _ => None,
            })
            .collect();
        assert_eq!(
            cycles.len(),
            1,
            "expected exactly one cycle: {:?}",
            result.errors
        );
        let c = &cycles[0];
        assert_eq!(c.first(), c.last(), "cycle not closed: {c:?}");
        assert!(c.contains(&"a".to_string()) && c.contains(&"b".to_string()));
    }

    /// Three-step overflow cycle (a -> b -> c -> a) rejected.
    #[test]
    fn limit_overflow_three_step_cycle_rejected() {
        let dir = TempDir::new().unwrap();
        let agent_file = write_agent_file(dir.path());

        let mk = |overflow: &str| {
            let mut t = HashMap::new();
            t.insert("done".into(), "LOOP_COMPLETE".into());
            t.insert("error".into(), "LOOP_COMPLETE".into());
            Step::Agent(AgentStep {
                agent: PathBuf::from(&agent_file),
                backend: None,
                max_retries: None,
                transitions: t,
                limit: Some(StepLimit {
                    max_passes: 1,
                    overflow: overflow.into(),
                }),
            })
        };

        let mut steps = IndexMap::new();
        steps.insert("a".into(), mk("b"));
        steps.insert("b".into(), mk("c"));
        steps.insert("c".into(), mk("a"));

        let wf = Workflow {
            name: "test-loop".into(),
            entry: "a".into(),
            max_iterations: 10,
            steps,
        };

        let result = validate(&valid_config(), &wf, dir.path(), None);
        let cycles: Vec<_> = result
            .errors
            .iter()
            .filter_map(|e| match e {
                ValidationError::LimitOverflowCycle { cycle } => Some(cycle),
                _ => None,
            })
            .collect();
        assert_eq!(
            cycles.len(),
            1,
            "expected exactly one cycle: {:?}",
            result.errors
        );
    }

    /// Single-node self-loop reported only as `LimitOverflowSelfLoop`, not duplicated
    /// as `LimitOverflowCycle`.
    #[test]
    fn limit_overflow_self_loop_not_double_reported_as_cycle() {
        let dir = TempDir::new().unwrap();
        let wf = workflow_with_limit(
            dir.path(),
            Some(StepLimit {
                max_passes: 3,
                overflow: "code".into(),
            }),
            vec![],
        );

        let result = validate(&valid_config(), &wf, dir.path(), None);
        assert!(
            !result
                .errors
                .iter()
                .any(|e| matches!(e, ValidationError::LimitOverflowCycle { .. })),
            "self-loop should not be reported as LimitOverflowCycle: {:?}",
            result.errors
        );
    }

    /// Tail into a cycle reports the cycle, not the tail.
    #[test]
    fn limit_overflow_tail_into_cycle_reports_cycle_once() {
        let dir = TempDir::new().unwrap();
        let agent_file = write_agent_file(dir.path());

        let mk = |overflow: &str| {
            let mut t = HashMap::new();
            t.insert("done".into(), "LOOP_COMPLETE".into());
            t.insert("error".into(), "LOOP_COMPLETE".into());
            Step::Agent(AgentStep {
                agent: PathBuf::from(&agent_file),
                backend: None,
                max_retries: None,
                transitions: t,
                limit: Some(StepLimit {
                    max_passes: 1,
                    overflow: overflow.into(),
                }),
            })
        };

        // tail -> b -> c -> b
        let mut steps = IndexMap::new();
        steps.insert("tail".into(), mk("b"));
        steps.insert("b".into(), mk("c"));
        steps.insert("c".into(), mk("b"));

        let wf = Workflow {
            name: "test-loop".into(),
            entry: "tail".into(),
            max_iterations: 10,
            steps,
        };

        let result = validate(&valid_config(), &wf, dir.path(), None);
        let cycles: Vec<_> = result
            .errors
            .iter()
            .filter_map(|e| match e {
                ValidationError::LimitOverflowCycle { cycle } => Some(cycle),
                _ => None,
            })
            .collect();
        assert_eq!(
            cycles.len(),
            1,
            "expected exactly one cycle: {:?}",
            result.errors
        );
        let c = &cycles[0];
        assert!(c.contains(&"b".to_string()) && c.contains(&"c".to_string()));
        assert!(
            !c.contains(&"tail".to_string()),
            "tail should not appear in cycle: {c:?}"
        );
    }

    /// Chain terminating at LOOP_COMPLETE is fine (no cycle).
    #[test]
    fn limit_overflow_chain_to_loop_complete_ok() {
        let dir = TempDir::new().unwrap();
        let agent_file = write_agent_file(dir.path());

        let mk = |overflow: &str| {
            let mut t = HashMap::new();
            t.insert("done".into(), "LOOP_COMPLETE".into());
            t.insert("error".into(), "LOOP_COMPLETE".into());
            Step::Agent(AgentStep {
                agent: PathBuf::from(&agent_file),
                backend: None,
                max_retries: None,
                transitions: t,
                limit: Some(StepLimit {
                    max_passes: 1,
                    overflow: overflow.into(),
                }),
            })
        };

        let mut steps = IndexMap::new();
        steps.insert("a".into(), mk("b"));
        steps.insert("b".into(), mk(LOOP_COMPLETE));

        let wf = Workflow {
            name: "test-loop".into(),
            entry: "a".into(),
            max_iterations: 10,
            steps,
        };

        let result = validate(&valid_config(), &wf, dir.path(), None);
        assert!(
            !result
                .errors
                .iter()
                .any(|e| matches!(e, ValidationError::LimitOverflowCycle { .. })),
            "LOOP_COMPLETE chain should not be a cycle: {:?}",
            result.errors
        );
    }

    #[test]
    fn overflow_only_reachable_step_not_flagged_unreachable() {
        let dir = TempDir::new().unwrap();
        let wf = workflow_with_limit(
            dir.path(),
            Some(StepLimit {
                max_passes: 3,
                overflow: "escalate".into(),
            }),
            vec!["escalate"],
        );

        let result = validate(&valid_config(), &wf, dir.path(), None);
        assert!(
            !result
                .warnings
                .iter()
                .any(|w| matches!(w, ValidationWarning::UnreachableStep(n) if n == "escalate")),
            "escalate unexpectedly flagged unreachable: {:?}",
            result.warnings
        );
    }
}
