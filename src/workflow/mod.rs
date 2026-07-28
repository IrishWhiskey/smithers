mod load;
mod step;
mod types;

/// The reserved transition target that terminates the loop.
pub const LOOP_COMPLETE: &str = "LOOP_COMPLETE";

pub use load::load_workflow;
pub use step::{AgentStep, BackendStepConfig, BackendStepOverride, HookStep, ParallelStep, Step};
pub use types::Workflow;
