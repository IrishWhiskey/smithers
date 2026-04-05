use std::collections::{HashSet, VecDeque};
use std::path::Path;

use crate::agent::parse_agent;
use crate::checkpoint::Checkpoint;
use crate::config::Config;
use crate::error::{ValidationError, ValidationResult, ValidationWarning};
use crate::workflow::{Step, Workflow};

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

    // Check 13: No step named LOOP_COMPLETE (reserved)
    for step_name in workflow.steps.keys() {
        if step_name == "LOOP_COMPLETE" {
            errors.push(ValidationError::ReservedStepName(step_name.clone()));
        }
    }

    // Check 3: entry step exists in the loop
    if !workflow.steps.contains_key(&workflow.entry) {
        errors.push(ValidationError::EntryStepNotFound(workflow.entry.clone()));
    }

    // Check 14: No backend named "default"
    for backend_name in config.backend.backends.keys() {
        if backend_name == "default" {
            errors.push(ValidationError::ReservedBackendName(backend_name.clone()));
        }
    }

    // Check 9: Default backend is defined in config
    if !config
        .backend
        .backends
        .contains_key(&config.backend.default)
    {
        errors.push(ValidationError::DefaultBackendNotDefined(
            config.backend.default.clone(),
        ));
    }

    // Check 11: Backend CLI found in PATH
    for (name, def) in &config.backend.backends {
        if name == "default" {
            // Already flagged by check 14; skip CLI lookup for the
            // reserved name so we don't emit a confusing second error.
            continue;
        }
        if !is_command_in_path(&def.command) {
            errors.push(ValidationError::BackendCliNotFound {
                backend: name.clone(),
                command: def.command.clone(),
            });
        }
    }

    // Per-step checks (4, 5, 6, 7, 8, 10, 12)
    for (step_name, step) in &workflow.steps {
        match step {
            Step::Agent(agent_step) => {
                let agent_path = smithers_dir.join(&agent_step.agent);

                // Check 4: Agent file exists and parses
                match std::fs::read_to_string(&agent_path) {
                    Ok(content) => match parse_agent(&content) {
                        Ok(agent) => {
                            // Check 6: Every transition key matches a declared output
                            for key in agent_step.transitions.keys() {
                                if !agent.outputs.contains_key(key) {
                                    errors.push(ValidationError::TransitionKeyNotInOutputs {
                                        step: step_name.clone(),
                                        key: key.clone(),
                                    });
                                }
                            }

                            // Check 7: Every declared output has a transition
                            for output in agent.outputs.keys() {
                                if !agent_step.transitions.contains_key(output) {
                                    errors.push(ValidationError::OutputWithoutTransition {
                                        step: step_name.clone(),
                                        output: output.clone(),
                                    });
                                }
                            }
                        }
                        Err(e) => {
                            errors.push(ValidationError::AgentParseFailed {
                                path: agent_step.agent.display().to_string(),
                                reason: e.to_string(),
                            });
                        }
                    },
                    Err(_) => {
                        errors.push(ValidationError::AgentFileNotFound(
                            agent_step.agent.display().to_string(),
                        ));
                    }
                }

                // Check 10: Per-step backend override references a defined backend
                if let Some(backend_name) = &agent_step.backend {
                    if !config.backend.backends.contains_key(backend_name) {
                        errors.push(ValidationError::BackendOverrideNotDefined {
                            step: step_name.clone(),
                            backend: backend_name.clone(),
                        });
                    }
                }

                // Check 8: Transition targets valid
                for target in agent_step.transitions.values() {
                    if target != "LOOP_COMPLETE" && !workflow.steps.contains_key(target) {
                        errors.push(ValidationError::InvalidTransitionTarget {
                            step: step_name.clone(),
                            target: target.clone(),
                        });
                    }
                }
            }
            Step::Hook(hook_step) => {
                let hook_path = smithers_dir.join(&hook_step.hook);

                // Check 5: Hook script exists and is executable
                if !hook_path.exists() {
                    errors.push(ValidationError::HookScriptNotFound(
                        hook_step.hook.display().to_string(),
                    ));
                } else {
                    check_executable(
                        &hook_path,
                        &hook_step.hook.display().to_string(),
                        &mut errors,
                    );
                }

                // Check 12: Hook steps have at least 2 transitions
                if hook_step.transitions.len() < 2 {
                    errors.push(ValidationError::HookInsufficientTransitions {
                        step: step_name.clone(),
                        count: hook_step.transitions.len(),
                    });
                }

                // Check 8: Transition targets valid
                for target in hook_step.transitions.values() {
                    if target != "LOOP_COMPLETE" && !workflow.steps.contains_key(target) {
                        errors.push(ValidationError::InvalidTransitionTarget {
                            step: step_name.clone(),
                            target: target.clone(),
                        });
                    }
                }
            }
        }
    }

    // Check 15: Steps unreachable from entry (warning)
    if workflow.steps.contains_key(&workflow.entry) {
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

    // Checks 17–18: Resume checkpoint validation (only when resume is Some)
    if let Some(checkpoint) = resume {
        // Check 17: Checkpoint loop_name matches workflow name
        if checkpoint.loop_name != workflow.name {
            errors.push(ValidationError::CheckpointLoopMismatch {
                expected: workflow.name.clone(),
                actual: checkpoint.loop_name.clone(),
            });
        }

        // Check 18: Checkpoint current_step exists in loop
        if !workflow.steps.contains_key(&checkpoint.current_step) {
            errors.push(ValidationError::CheckpointStepNotFound(
                checkpoint.current_step.clone(),
            ));
        }
    }

    ValidationResult { errors, warnings }
}

/// BFS from `entry` to find all reachable steps.
fn reachable_steps(workflow: &Workflow) -> HashSet<String> {
    let mut visited = HashSet::new();
    let mut queue = VecDeque::new();

    visited.insert(workflow.entry.clone());
    queue.push_back(workflow.entry.clone());

    while let Some(current) = queue.pop_front() {
        if let Some(step) = workflow.steps.get(&current) {
            let targets: Box<dyn Iterator<Item = &String>> = match step {
                Step::Agent(a) => Box::new(a.transitions.values()),
                Step::Hook(h) => Box::new(h.transitions.values()),
            };
            for target in targets {
                if target != "LOOP_COMPLETE" && visited.insert(target.clone()) {
                    queue.push_back(target.clone());
                }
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
    use crate::config::{BackendConfig, BackendDef, Config};
    use crate::error::{ValidationError, ValidationWarning};
    use crate::workflow::{AgentStep, HookStep, Step, Workflow};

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

    /// Create a BackendDef whose command exists in PATH.
    fn backend_def_in_path() -> BackendDef {
        BackendDef {
            command: "sh".into(),
            args: vec![],
            output_format: None,
            streaming: true,
        }
    }

    /// Create a BackendDef whose command does NOT exist in PATH.
    fn backend_def_not_in_path() -> BackendDef {
        BackendDef {
            command: "smithers_nonexistent_binary_xyz".into(),
            args: vec![],
            output_format: None,
            streaming: true,
        }
    }

    /// Build a minimal valid Config with one backend named `claude`.
    fn valid_config() -> Config {
        let mut backends = HashMap::new();
        backends.insert("claude".into(), backend_def_in_path());
        Config {
            backend: BackendConfig {
                default: "claude".into(),
                backends,
            },
            max_retries: 5,
        }
    }

    /// Build a minimal valid Workflow with one agent step pointing at `agent_path`.
    fn valid_workflow(agent_path: &str) -> Workflow {
        let mut transitions = HashMap::new();
        transitions.insert("done".into(), "LOOP_COMPLETE".into());
        transitions.insert("error".into(), "LOOP_COMPLETE".into());

        let mut steps = HashMap::new();
        steps.insert(
            "code".into(),
            Step::Agent(AgentStep {
                agent: PathBuf::from(agent_path),
                backend: None,
                max_retries: None,
                transitions,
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
    fn write_agent_file(dir: &Path) -> String {
        let filename = "coder.md";
        std::fs::write(dir.join(filename), valid_agent_md()).unwrap();
        filename.to_string()
    }

    use std::path::Path;

    /// Write a hook script into `dir` with executable permissions.
    fn write_hook_script(dir: &Path, name: &str) -> String {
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
            ValidationError::AgentFileNotFound(path) if path == "missing_agent.md"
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
        let mut steps = HashMap::new();
        steps.insert(
            "code".into(),
            Step::Agent(AgentStep {
                agent: PathBuf::from(filename),
                backend: None,
                max_retries: None,
                transitions,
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

        let mut steps = HashMap::new();
        steps.insert(
            "code".into(),
            Step::Agent(AgentStep {
                agent: PathBuf::from(&agent_file),
                backend: None,
                max_retries: None,
                transitions,
            }),
        );
        steps.insert(
            "check".into(),
            Step::Hook(HookStep {
                hook: PathBuf::from("missing_hook.sh"),
                transitions: hook_transitions,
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

        let mut steps = HashMap::new();
        steps.insert(
            "code".into(),
            Step::Agent(AgentStep {
                agent: PathBuf::from(&agent_file),
                backend: None,
                max_retries: None,
                transitions,
            }),
        );
        steps.insert(
            "check".into(),
            Step::Hook(HookStep {
                hook: PathBuf::from(hook_name),
                transitions: hook_transitions,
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

        let mut steps = HashMap::new();
        steps.insert(
            "code".into(),
            Step::Agent(AgentStep {
                agent: PathBuf::from(filename),
                backend: None,
                max_retries: None,
                transitions,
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

        let mut steps = HashMap::new();
        steps.insert(
            "code".into(),
            Step::Agent(AgentStep {
                agent: PathBuf::from(filename),
                backend: None,
                max_retries: None,
                transitions,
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

        let mut steps = HashMap::new();
        steps.insert(
            "code".into(),
            Step::Agent(AgentStep {
                agent: PathBuf::from(&agent_file),
                backend: None,
                max_retries: None,
                transitions,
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
                default: "nonexistent_backend".into(),
                backends: HashMap::new(),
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

    // ── Check 10: Per-step backend override not in config ───────────

    #[test]
    fn check10_backend_override_not_defined() {
        let dir = TempDir::new().unwrap();
        let agent_file = write_agent_file(dir.path());

        let mut transitions = HashMap::new();
        transitions.insert("done".into(), "LOOP_COMPLETE".into());
        transitions.insert("error".into(), "LOOP_COMPLETE".into());

        let mut steps = HashMap::new();
        steps.insert(
            "code".into(),
            Step::Agent(AgentStep {
                agent: PathBuf::from(&agent_file),
                backend: Some("missing_backend".into()),
                max_retries: None,
                transitions,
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

        let mut backends = HashMap::new();
        backends.insert("broken".into(), backend_def_not_in_path());
        let config = Config {
            backend: BackendConfig {
                default: "broken".into(),
                backends,
            },
            max_retries: 5,
        };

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

        let mut steps = HashMap::new();
        steps.insert(
            "code".into(),
            Step::Agent(AgentStep {
                agent: PathBuf::from(&agent_file),
                backend: None,
                max_retries: None,
                transitions,
            }),
        );
        steps.insert(
            "check".into(),
            Step::Hook(HookStep {
                hook: PathBuf::from(&hook_file),
                transitions: hook_transitions,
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

    // ── Check 13: Step named LOOP_COMPLETE ──────────────────────────

    #[test]
    fn check13_reserved_step_name() {
        let dir = TempDir::new().unwrap();
        let agent_file = write_agent_file(dir.path());

        let mut transitions = HashMap::new();
        transitions.insert("done".into(), "LOOP_COMPLETE".into());
        transitions.insert("error".into(), "LOOP_COMPLETE".into());

        let mut steps = HashMap::new();
        steps.insert(
            "code".into(),
            Step::Agent(AgentStep {
                agent: PathBuf::from(&agent_file),
                backend: None,
                max_retries: None,
                transitions: transitions.clone(),
            }),
        );
        steps.insert(
            "LOOP_COMPLETE".into(),
            Step::Agent(AgentStep {
                agent: PathBuf::from(&agent_file),
                backend: None,
                max_retries: None,
                transitions,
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

    // ── Check 14: Backend named "default" ───────────────────────────

    #[test]
    fn check14_reserved_backend_name() {
        let dir = TempDir::new().unwrap();
        let agent_file = write_agent_file(dir.path());
        let wf = valid_workflow(&agent_file);

        let mut backends = HashMap::new();
        backends.insert("default".into(), backend_def_in_path());
        backends.insert("claude".into(), backend_def_in_path());
        let config = Config {
            backend: BackendConfig {
                default: "claude".into(),
                backends,
            },
            max_retries: 5,
        };

        let result = validate(&config, &wf, dir.path(), None);
        assert!(result
            .errors
            .iter()
            .any(|e| matches!(e, ValidationError::ReservedBackendName(name) if name == "default")));
    }

    // ── Check 15: Unreachable step ──────────────────────────────────

    #[test]
    fn check15_unreachable_step() {
        let dir = TempDir::new().unwrap();
        let agent_file = write_agent_file(dir.path());

        let mut transitions = HashMap::new();
        transitions.insert("done".into(), "LOOP_COMPLETE".into());
        transitions.insert("error".into(), "LOOP_COMPLETE".into());

        let mut steps = HashMap::new();
        steps.insert(
            "code".into(),
            Step::Agent(AgentStep {
                agent: PathBuf::from(&agent_file),
                backend: None,
                max_retries: None,
                transitions: transitions.clone(),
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
        assert!(!result.has_errors());
        assert!(result.warnings.is_empty());
    }

    // ── Multiple errors collected ───────────────────────────────────

    #[test]
    fn multiple_errors_collected() {
        let dir = TempDir::new().unwrap();
        // Don't write any agent file → check 4 will fail
        // Use a bad entry → check 3 will fail

        let mut transitions = HashMap::new();
        transitions.insert("done".into(), "LOOP_COMPLETE".into());

        let mut steps = HashMap::new();
        steps.insert(
            "code".into(),
            Step::Agent(AgentStep {
                agent: PathBuf::from("missing.md"),
                backend: None,
                max_retries: None,
                transitions,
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
            ValidationError::AgentFileNotFound(path) if path == "missing.md"
        )));
    }
}
