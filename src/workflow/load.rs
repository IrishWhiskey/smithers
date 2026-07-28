use std::path::Path;

use crate::error::SmithersError;

use super::types::Workflow;

pub fn load_workflow(path: &Path) -> Result<Workflow, SmithersError> {
    let content = std::fs::read_to_string(path).map_err(SmithersError::Io)?;
    let workflow: Workflow =
        toml::from_str(&content).map_err(|source| SmithersError::WorkflowParse {
            path: path.to_path_buf(),
            source,
        })?;
    Ok(workflow)
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::path::PathBuf;

    use super::*;
    use crate::workflow::step::{BackendStepConfig, Step};

    fn write_workflow(dir: &Path, filename: &str, content: &str) -> PathBuf {
        let path = dir.join(filename);
        let mut file = std::fs::File::create(&path).unwrap();
        file.write_all(content.as_bytes()).unwrap();
        path
    }

    #[test]
    fn parse_valid_workflow_with_agent_and_hook_steps() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_workflow(
            dir.path(),
            "workflow.toml",
            r#"
            name = "test-workflow"
            entry = "coder"
            max_iterations = 10

            [steps.coder]
            agent = "agents/coder.md"
            backend = "claude"
            max_retries = 3

            [steps.coder.transitions]
            complete = "run-tests"

            [steps.run-tests]
            hook = "hooks/test.sh"

            [steps.run-tests.transitions]
            pass = "LOOP_COMPLETE"
            fail = "coder"
            "#,
        );

        let workflow = load_workflow(&path).unwrap();
        assert_eq!(workflow.name, "test-workflow");
        assert_eq!(workflow.entry, "coder");
        assert_eq!(workflow.max_iterations, 10);
        assert_eq!(workflow.steps.len(), 2);

        let coder = &workflow.steps["coder"];
        assert!(matches!(coder, Step::Agent(_)));
        if let Step::Agent(agent) = coder {
            assert_eq!(agent.agent, PathBuf::from("agents/coder.md"));
            assert_eq!(
                agent.backend,
                Some(BackendStepConfig::Name("claude".into()))
            );
            assert_eq!(agent.max_retries, Some(3));
            assert_eq!(agent.transitions["complete"], "run-tests");
        }

        let tests = &workflow.steps["run-tests"];
        assert!(matches!(tests, Step::Hook(_)));
        if let Step::Hook(hook) = tests {
            assert_eq!(hook.hook, PathBuf::from("hooks/test.sh"));
            assert_eq!(hook.transitions["pass"], "LOOP_COMPLETE");
            assert_eq!(hook.transitions["fail"], "coder");
        }
    }

    #[test]
    fn parse_agent_step_with_backend_override_string() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_workflow(
            dir.path(),
            "workflow.toml",
            r#"
            name = "w"
            entry = "s"
            max_iterations = 1

            [steps.s]
            agent = "agents/a.md"
            backend = "codex"

            [steps.s.transitions]
            done = "LOOP_COMPLETE"
            "#,
        );

        let workflow = load_workflow(&path).unwrap();
        if let Step::Agent(agent) = &workflow.steps["s"] {
            assert_eq!(agent.backend, Some(BackendStepConfig::Name("codex".into())));
        } else {
            panic!("expected Agent step");
        }
    }

    #[test]
    fn parse_agent_step_with_backend_override_table() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_workflow(
            dir.path(),
            "workflow.toml",
            r#"
            name = "w"
            entry = "s"
            max_iterations = 1

            [steps.s]
            agent = "agents/a.md"

            [steps.s.backend]
            name = "claude"
            model = "opus"

            [steps.s.backend.params]
            effort = "high"

            [steps.s.transitions]
            done = "LOOP_COMPLETE"
            "#,
        );

        let workflow = load_workflow(&path).unwrap();
        if let Step::Agent(agent) = &workflow.steps["s"] {
            let backend = agent.backend.as_ref().unwrap();
            assert_eq!(backend.backend_name(), Some("claude"));
            assert_eq!(backend.model(), Some("opus"));
            assert_eq!(
                backend.params().get("effort").map(|s| s.as_str()),
                Some("high")
            );
        } else {
            panic!("expected Agent step");
        }
    }

    #[test]
    fn parse_agent_step_with_backend_table_model_only() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_workflow(
            dir.path(),
            "workflow.toml",
            r#"
            name = "w"
            entry = "s"
            max_iterations = 1

            [steps.s]
            agent = "agents/a.md"

            [steps.s.backend]
            model = "opus"

            [steps.s.transitions]
            done = "LOOP_COMPLETE"
            "#,
        );

        let workflow = load_workflow(&path).unwrap();
        if let Step::Agent(agent) = &workflow.steps["s"] {
            let backend = agent.backend.as_ref().unwrap();
            assert_eq!(backend.backend_name(), None); // uses global default
            assert_eq!(backend.model(), Some("opus"));
            assert!(backend.params().is_empty());
        } else {
            panic!("expected Agent step");
        }
    }

    #[test]
    fn parse_agent_step_without_backend_defaults_none() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_workflow(
            dir.path(),
            "workflow.toml",
            r#"
            name = "w"
            entry = "s"
            max_iterations = 1

            [steps.s]
            agent = "agents/a.md"

            [steps.s.transitions]
            done = "LOOP_COMPLETE"
            "#,
        );

        let workflow = load_workflow(&path).unwrap();
        if let Step::Agent(agent) = &workflow.steps["s"] {
            assert_eq!(agent.backend, None);
        } else {
            panic!("expected Agent step");
        }
    }

    #[test]
    fn parse_agent_step_with_max_retries() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_workflow(
            dir.path(),
            "workflow.toml",
            r#"
            name = "w"
            entry = "s"
            max_iterations = 1

            [steps.s]
            agent = "agents/a.md"
            max_retries = 7

            [steps.s.transitions]
            done = "LOOP_COMPLETE"
            "#,
        );

        let workflow = load_workflow(&path).unwrap();
        if let Step::Agent(agent) = &workflow.steps["s"] {
            assert_eq!(agent.max_retries, Some(7));
        } else {
            panic!("expected Agent step");
        }
    }

    #[test]
    fn parse_agent_step_without_max_retries_defaults_none() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_workflow(
            dir.path(),
            "workflow.toml",
            r#"
            name = "w"
            entry = "s"
            max_iterations = 1

            [steps.s]
            agent = "agents/a.md"

            [steps.s.transitions]
            done = "LOOP_COMPLETE"
            "#,
        );

        let workflow = load_workflow(&path).unwrap();
        if let Step::Agent(agent) = &workflow.steps["s"] {
            assert_eq!(agent.max_retries, None);
        } else {
            panic!("expected Agent step");
        }
    }

    #[test]
    fn hook_transitions_preserve_insertion_order() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_workflow(
            dir.path(),
            "workflow.toml",
            r#"
            name = "w"
            entry = "h"
            max_iterations = 1

            [steps.h]
            hook = "hooks/check.sh"

            [steps.h.transitions]
            pass = "LOOP_COMPLETE"
            fail = "h"
            "#,
        );

        let workflow = load_workflow(&path).unwrap();
        if let Step::Hook(hook) = &workflow.steps["h"] {
            let keys: Vec<&String> = hook.transitions.keys().collect();
            assert_eq!(keys, vec!["pass", "fail"]);
        } else {
            panic!("expected Hook step");
        }
    }

    #[test]
    fn untagged_distinguishes_agent_vs_hook() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_workflow(
            dir.path(),
            "workflow.toml",
            r#"
            name = "w"
            entry = "a"
            max_iterations = 1

            [steps.a]
            agent = "agents/a.md"

            [steps.a.transitions]
            done = "h"

            [steps.h]
            hook = "hooks/h.sh"

            [steps.h.transitions]
            pass = "LOOP_COMPLETE"
            "#,
        );

        let workflow = load_workflow(&path).unwrap();
        assert!(matches!(workflow.steps["a"], Step::Agent(_)));
        assert!(matches!(workflow.steps["h"], Step::Hook(_)));
    }

    #[test]
    fn untagged_distinguishes_parallel_from_agent() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_workflow(
            dir.path(),
            "workflow.toml",
            r#"
            name = "w"
            entry = "audit_all"
            max_iterations = 1

            [steps.audit_all]
            parallel = "agents/audit_controller.md"
            queue_file = "artifacts/controller_queue.json"

            [steps.audit_all.transitions]
            ALL_COMPLETE = "LOOP_COMPLETE"
            "#,
        );

        let workflow = load_workflow(&path).unwrap();
        let Step::Parallel(p) = &workflow.steps["audit_all"] else {
            panic!(
                "expected Step::Parallel, got: {:?}",
                workflow.steps["audit_all"]
            );
        };
        assert_eq!(p.parallel, PathBuf::from("agents/audit_controller.md"));
        assert_eq!(p.queue_file, "artifacts/controller_queue.json");
        // Defaults apply when omitted.
        assert_eq!(p.queue_field, "items");
        assert_eq!(p.item_file, "artifacts/current_item.json");
        assert_eq!(p.max_concurrent, 4);
    }

    #[test]
    fn parallel_step_explicit_fields_override_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_workflow(
            dir.path(),
            "workflow.toml",
            r#"
            name = "w"
            entry = "audit_all"
            max_iterations = 1

            [steps.audit_all]
            parallel = "agents/audit_controller.md"
            queue_file = "artifacts/controller_queue.json"
            queue_field = "remaining"
            item_file = "artifacts/current_item.json"
            max_concurrent = 8
            max_retries = 2

            [steps.audit_all.backend]
            model = "opus"

            [steps.audit_all.transitions]
            ALL_COMPLETE = "LOOP_COMPLETE"
            "#,
        );

        let workflow = load_workflow(&path).unwrap();
        let Step::Parallel(p) = &workflow.steps["audit_all"] else {
            panic!("expected Step::Parallel");
        };
        assert_eq!(p.queue_field, "remaining");
        assert_eq!(p.max_concurrent, 8);
        assert_eq!(p.max_retries, Some(2));
        assert_eq!(
            p.backend.as_ref().and_then(BackendStepConfig::model),
            Some("opus")
        );
    }

    #[test]
    fn malformed_toml_returns_workflow_parse_error() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_workflow(dir.path(), "workflow.toml", "this is not valid toml [[[");

        let err = load_workflow(&path).unwrap_err();
        assert!(
            matches!(err, SmithersError::WorkflowParse { .. }),
            "expected SmithersError::WorkflowParse, got: {err:?}"
        );
    }

    #[test]
    fn step_with_neither_agent_nor_hook_fails() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_workflow(
            dir.path(),
            "workflow.toml",
            r#"
            name = "w"
            entry = "s"
            max_iterations = 1

            [steps.s]
            something_else = "not an agent or hook"

            [steps.s.transitions]
            done = "LOOP_COMPLETE"
            "#,
        );

        let err = load_workflow(&path).unwrap_err();
        assert!(
            matches!(err, SmithersError::WorkflowParse { .. }),
            "expected SmithersError::WorkflowParse, got: {err:?}"
        );
    }

    #[test]
    fn parse_tdd_workflow_from_prd() {
        let dir = tempfile::tempdir().unwrap();
        let path = write_workflow(
            dir.path(),
            "tdd.toml",
            r#"
            name = "tdd-workflow"
            entry = "planner"
            max_iterations = 15

            [steps.planner]
            agent = "agents/planner.md"
            backend = "claude"
            max_retries = 3

            [steps.planner.transitions]
            complete = "developer"

            [steps.developer]
            agent = "agents/developer.md"
            backend = "claude"
            max_retries = 5

            [steps.developer.transitions]
            complete = "run-tests"

            [steps.run-tests]
            hook = "hooks/test.sh"

            [steps.run-tests.transitions]
            pass = "reviewer"
            fail = "developer"

            [steps.reviewer]
            agent = "agents/code_reviewer.md"
            backend = "claude"
            max_retries = 3

            [steps.reviewer.transitions]
            pass = "LOOP_COMPLETE"
            fail = "developer"
            "#,
        );

        let workflow = load_workflow(&path).unwrap();
        assert_eq!(workflow.name, "tdd-workflow");
        assert_eq!(workflow.entry, "planner");
        assert_eq!(workflow.max_iterations, 15);
        assert_eq!(workflow.steps.len(), 4);

        // Planner
        if let Step::Agent(planner) = &workflow.steps["planner"] {
            assert_eq!(planner.agent, PathBuf::from("agents/planner.md"));
            assert_eq!(
                planner.backend,
                Some(BackendStepConfig::Name("claude".into()))
            );
            assert_eq!(planner.max_retries, Some(3));
            assert_eq!(planner.transitions["complete"], "developer");
        } else {
            panic!("expected Agent step for planner");
        }

        // Developer
        if let Step::Agent(developer) = &workflow.steps["developer"] {
            assert_eq!(developer.agent, PathBuf::from("agents/developer.md"));
            assert_eq!(
                developer.backend,
                Some(BackendStepConfig::Name("claude".into()))
            );
            assert_eq!(developer.max_retries, Some(5));
            assert_eq!(developer.transitions["complete"], "run-tests");
        } else {
            panic!("expected Agent step for developer");
        }

        // Run-tests (hook)
        if let Step::Hook(tests) = &workflow.steps["run-tests"] {
            assert_eq!(tests.hook, PathBuf::from("hooks/test.sh"));
            let keys: Vec<&String> = tests.transitions.keys().collect();
            assert_eq!(keys, vec!["pass", "fail"]);
            assert_eq!(tests.transitions["pass"], "reviewer");
            assert_eq!(tests.transitions["fail"], "developer");
        } else {
            panic!("expected Hook step for run-tests");
        }

        // Reviewer
        if let Step::Agent(reviewer) = &workflow.steps["reviewer"] {
            assert_eq!(reviewer.agent, PathBuf::from("agents/code_reviewer.md"));
            assert_eq!(
                reviewer.backend,
                Some(BackendStepConfig::Name("claude".into()))
            );
            assert_eq!(reviewer.max_retries, Some(3));
            assert_eq!(reviewer.transitions["pass"], "LOOP_COMPLETE");
            assert_eq!(reviewer.transitions["fail"], "developer");
        } else {
            panic!("expected Agent step for reviewer");
        }
    }
}
