use clap::Parser;

use smithers::checkpoint::read_checkpoint;
use smithers::config::{find_smithers_dir, load_config};
use smithers::engine;
use smithers::error::SmithersError;
use smithers::validation::validate;
use smithers::workflow::load_workflow;

#[derive(Parser, Debug)]
#[command(name = "smithers")]
enum Cli {
    /// Scaffold a new .smithers/ directory with agents and loop
    Init,
    /// Run a workflow loop
    Run {
        /// Loop definition name (looks in .smithers/loops/<name>.toml)
        #[arg(long = "loop")]
        loop_name: Option<String>,
        /// Feature name (working directory: .smithers/features/<name>/)
        #[arg(long)]
        feature: String,
        /// Task prompt describing what needs to be done
        #[arg(long)]
        prompt: Option<String>,
        /// Resume from last checkpoint
        #[arg(long, default_value_t = false)]
        resume: bool,
    },
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let cli = Cli::parse();
    let code = match cli {
        Cli::Init => {
            let cwd = match std::env::current_dir() {
                Ok(dir) => dir,
                Err(e) => {
                    eprintln!("error: failed to determine current directory: {e}");
                    std::process::exit(3);
                }
            };
            match smithers::init::init(&cwd) {
                Ok(()) => {
                    eprintln!("created .smithers/ directory with config, agents, and loop");
                    0
                }
                Err(e) => {
                    eprintln!("error: {e}");
                    1
                }
            }
        }
        Cli::Run {
            loop_name,
            feature,
            prompt,
            resume,
        } => execute_run(loop_name, feature, prompt, resume).await,
    };
    std::process::exit(code);
}

async fn execute_run(
    loop_name: Option<String>,
    feature: String,
    prompt: Option<String>,
    resume: bool,
) -> i32 {
    // Find .smithers/ directory.
    let smithers_dir = match find_smithers_dir() {
        Ok(dir) => dir,
        Err(e) => {
            eprintln!("error: {e}");
            return 3;
        }
    };

    // Load config.
    let config = match load_config(&smithers_dir) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("error: {e}");
            return 3;
        }
    };

    // Load checkpoint if resuming (needed for loop name resolution and validation).
    let checkpoint = if resume {
        let feature_dir = smithers_dir.join("features").join(&feature);
        match read_checkpoint(&feature_dir) {
            Ok(cp) => Some(cp),
            Err(e) => {
                eprintln!("error: {e}");
                return 3;
            }
        }
    } else {
        None
    };

    // Resolve loop name: --loop flag takes precedence, otherwise infer from checkpoint.
    let resolved_loop_name = match (&loop_name, &checkpoint) {
        (Some(name), _) => name.clone(),
        (None, Some(cp)) => cp.loop_name.clone(),
        (None, None) => {
            eprintln!("error: --loop is required unless --resume is set");
            return 1;
        }
    };

    // Resolve prompt: --prompt flag takes precedence, otherwise infer from checkpoint.
    let resolved_prompt = match (&prompt, &checkpoint) {
        (Some(p), _) => p.clone(),
        (None, Some(cp)) => cp.prompt.clone(),
        (None, None) => {
            eprintln!("error: --prompt is required unless --resume is set");
            return 1;
        }
    };

    // Load workflow TOML.
    let workflow_path = smithers_dir
        .join("loops")
        .join(format!("{resolved_loop_name}.toml"));
    let workflow = match load_workflow(&workflow_path) {
        Ok(w) => w,
        Err(e) => {
            eprintln!("error: {e}");
            return 3;
        }
    };

    // Pre-run validation.
    let result = validate(&config, &workflow, &smithers_dir, checkpoint.as_ref());
    if !result.warnings.is_empty() || result.has_errors() {
        eprintln!("{result}");
    }
    if result.has_errors() {
        return 1;
    }

    // Run engine loop.
    match engine::run(
        &workflow,
        &config,
        &smithers_dir,
        &feature,
        &resolved_prompt,
        checkpoint,
    )
    .await
    {
        Ok(()) => 0,
        Err(e) => {
            let code = match &e {
                SmithersError::MaxRetries { .. }
                | SmithersError::MaxIterations { .. }
                | SmithersError::NoTransitionForSignal { .. } => 2,
                _ => 3,
            };
            eprintln!("error: {e}");
            code
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_run_with_loop_and_feature() {
        let cli = Cli::try_parse_from([
            "smithers",
            "run",
            "--loop",
            "tdd",
            "--feature",
            "add-login",
            "--prompt",
            "Add OAuth login",
        ])
        .unwrap();
        match cli {
            Cli::Run {
                loop_name,
                feature,
                prompt,
                resume,
            } => {
                assert_eq!(loop_name, Some("tdd".to_string()));
                assert_eq!(feature, "add-login");
                assert_eq!(prompt, Some("Add OAuth login".to_string()));
                assert!(!resume);
            }
            _ => panic!("expected Run"),
        }
    }

    #[test]
    fn parse_run_with_all_args() {
        let cli = Cli::try_parse_from([
            "smithers",
            "run",
            "--loop",
            "tdd",
            "--feature",
            "add-login",
            "--prompt",
            "Add OAuth login",
            "--resume",
        ])
        .unwrap();
        match cli {
            Cli::Run {
                loop_name,
                feature,
                prompt,
                resume,
            } => {
                assert_eq!(loop_name, Some("tdd".to_string()));
                assert_eq!(feature, "add-login");
                assert_eq!(prompt, Some("Add OAuth login".to_string()));
                assert!(resume);
            }
            _ => panic!("expected Run"),
        }
    }

    #[test]
    fn parse_run_missing_feature_is_clap_error() {
        let result = Cli::try_parse_from(["smithers", "run", "--loop", "tdd"]);
        assert!(result.is_err());
    }

    #[test]
    fn parse_run_neither_loop_nor_resume_accepted_by_clap() {
        // Clap can't express the "at least one of --loop/--prompt or --resume" constraint,
        // so this parses successfully. The manual errors are emitted in execute_run().
        let cli = Cli::try_parse_from(["smithers", "run", "--feature", "add-login"]).unwrap();
        match cli {
            Cli::Run {
                loop_name,
                feature,
                prompt,
                resume,
            } => {
                assert_eq!(loop_name, None);
                assert_eq!(feature, "add-login");
                assert_eq!(prompt, None);
                assert!(!resume);
            }
            _ => panic!("expected Run"),
        }
    }

    #[test]
    fn parse_run_resume_without_loop_accepted() {
        let cli =
            Cli::try_parse_from(["smithers", "run", "--feature", "add-login", "--resume"]).unwrap();
        match cli {
            Cli::Run {
                loop_name,
                feature,
                prompt,
                resume,
            } => {
                assert_eq!(loop_name, None);
                assert_eq!(feature, "add-login");
                assert_eq!(prompt, None);
                assert!(resume);
            }
            _ => panic!("expected Run"),
        }
    }

    #[test]
    fn parse_init() {
        let cli = Cli::try_parse_from(["smithers", "init"]).unwrap();
        assert!(matches!(cli, Cli::Init));
    }
}
