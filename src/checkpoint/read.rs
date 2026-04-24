use std::path::Path;

use crate::error::SmithersError;

use super::Checkpoint;

pub fn read_checkpoint(feature_dir: &Path) -> Result<Checkpoint, SmithersError> {
    let path = feature_dir.join("checkpoint.toml");

    if !path.exists() {
        let feature = feature_dir
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("unknown")
            .to_string();
        return Err(SmithersError::CheckpointNotFound { feature });
    }

    let content = std::fs::read_to_string(&path)?;
    let checkpoint: Checkpoint = toml::from_str(&content)
        .map_err(|e| SmithersError::Checkpoint(format!("failed to parse checkpoint: {e}")))?;
    Ok(checkpoint)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checkpoint::write_checkpoint;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn read_nonexistent_returns_checkpoint_not_found() {
        let dir = tempdir().unwrap();
        let err = read_checkpoint(dir.path()).unwrap_err();

        assert!(
            matches!(err, SmithersError::CheckpointNotFound { .. }),
            "expected CheckpointNotFound, got: {err:?}"
        );
    }

    #[test]
    fn read_hand_written_toml() {
        let dir = tempdir().unwrap();
        fs::write(
            dir.path().join("checkpoint.toml"),
            r#"
loop = "tdd"
current_step = "run-tests"
last_signal = "pass"
iteration = 7
prompt = "Add OAuth login"
"#,
        )
        .unwrap();

        let checkpoint = read_checkpoint(dir.path()).unwrap();
        assert_eq!(checkpoint.loop_name, "tdd");
        assert_eq!(checkpoint.current_step, "run-tests");
        assert_eq!(checkpoint.last_signal, "pass");
        assert_eq!(checkpoint.iteration, 7);
        assert_eq!(checkpoint.prompt, "Add OAuth login");
    }

    #[test]
    fn round_trip_write_then_read() {
        let dir = tempdir().unwrap();
        let original = Checkpoint {
            loop_name: "review".into(),
            current_step: "lint".into(),
            last_signal: "clean".into(),
            iteration: 3,
            prompt: "Fix the login bug".into(),
            pass_counts: Default::default(),
        };

        write_checkpoint(dir.path(), &original).unwrap();
        let restored = read_checkpoint(dir.path()).unwrap();

        assert_eq!(original, restored);
    }

    #[test]
    fn pre_feature_checkpoint_loads_with_empty_pass_counts() {
        let dir = tempdir().unwrap();
        // Checkpoint written before `pass_counts` existed: no such field.
        fs::write(
            dir.path().join("checkpoint.toml"),
            r#"
loop = "tdd"
current_step = "review"
last_signal = "PASS"
iteration = 4
prompt = "Fix the bug"
"#,
        )
        .unwrap();

        let cp = read_checkpoint(dir.path()).unwrap();
        assert!(cp.pass_counts.is_empty());
    }

    #[test]
    fn pass_counts_round_trip() {
        let dir = tempdir().unwrap();
        let mut counts = indexmap::IndexMap::new();
        counts.insert("review".to_string(), 2u32);
        counts.insert("escalate".to_string(), 1u32);
        let original = Checkpoint {
            loop_name: "tdd".into(),
            current_step: "review".into(),
            last_signal: "FAIL".into(),
            iteration: 5,
            prompt: "Fix the bug".into(),
            pass_counts: counts,
        };
        write_checkpoint(dir.path(), &original).unwrap();
        let restored = read_checkpoint(dir.path()).unwrap();
        assert_eq!(original, restored);
        assert_eq!(restored.pass_counts["review"], 2);
        assert_eq!(restored.pass_counts["escalate"], 1);
    }

    #[test]
    fn checkpoint_not_found_includes_feature_name() {
        let dir = tempdir().unwrap();
        let feature_dir = dir.path().join("my-feature");
        fs::create_dir(&feature_dir).unwrap();

        let err = read_checkpoint(&feature_dir).unwrap_err();

        match err {
            SmithersError::CheckpointNotFound { feature } => {
                assert_eq!(feature, "my-feature");
            }
            other => panic!("expected CheckpointNotFound, got: {other:?}"),
        }
    }
}
