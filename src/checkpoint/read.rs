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
last_output = "test output"
iteration = 7
prompt = "Add OAuth login"
"#,
        )
        .unwrap();

        let checkpoint = read_checkpoint(dir.path()).unwrap();
        assert_eq!(checkpoint.loop_name, "tdd");
        assert_eq!(checkpoint.current_step, "run-tests");
        assert_eq!(checkpoint.last_signal, "pass");
        assert_eq!(checkpoint.last_output, "test output");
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
            last_output: "output text".into(),
            iteration: 3,
            prompt: "Fix the login bug".into(),
        };

        write_checkpoint(dir.path(), &original).unwrap();
        let restored = read_checkpoint(dir.path()).unwrap();

        assert_eq!(original, restored);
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
