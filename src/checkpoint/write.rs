use std::fs;
use std::path::Path;

use crate::error::SmithersError;

use super::Checkpoint;

pub fn write_checkpoint(feature_dir: &Path, checkpoint: &Checkpoint) -> Result<(), SmithersError> {
    let content = toml::to_string(checkpoint)
        .map_err(|e| SmithersError::Checkpoint(format!("failed to serialize checkpoint: {e}")))?;
    let tmp_path = feature_dir.join("checkpoint.toml.tmp");
    let final_path = feature_dir.join("checkpoint.toml");
    fs::write(&tmp_path, content)?;
    fs::rename(&tmp_path, &final_path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn sample_checkpoint() -> Checkpoint {
        Checkpoint {
            loop_name: "tdd".into(),
            current_step: "run-tests".into(),
            last_signal: "pass".into(),
            last_output: "test output".into(),
            iteration: 7,
            prompt: "Add OAuth login".into(),
        }
    }

    #[test]
    fn write_creates_valid_toml_file() {
        let dir = tempdir().unwrap();
        let checkpoint = sample_checkpoint();

        write_checkpoint(dir.path(), &checkpoint).unwrap();

        let content = fs::read_to_string(dir.path().join("checkpoint.toml")).unwrap();
        let parsed: toml::Value = toml::from_str(&content).unwrap();
        assert_eq!(parsed["loop"].as_str().unwrap(), "tdd");
        assert_eq!(parsed["current_step"].as_str().unwrap(), "run-tests");
        assert_eq!(parsed["last_signal"].as_str().unwrap(), "pass");
        assert_eq!(parsed["last_output"].as_str().unwrap(), "test output");
        assert_eq!(parsed["iteration"].as_integer().unwrap(), 7);
    }

    #[test]
    fn toml_uses_renamed_keys() {
        let dir = tempdir().unwrap();
        let checkpoint = sample_checkpoint();

        write_checkpoint(dir.path(), &checkpoint).unwrap();

        let content = fs::read_to_string(dir.path().join("checkpoint.toml")).unwrap();
        assert!(content.contains("loop = "));
        assert!(content.contains("last_signal = "));
        assert!(content.contains("last_output = "));
        assert!(!content.contains("loop_name"));
    }

    #[test]
    fn temp_file_cleaned_up_after_write() {
        let dir = tempdir().unwrap();
        let checkpoint = sample_checkpoint();

        write_checkpoint(dir.path(), &checkpoint).unwrap();

        assert!(!dir.path().join("checkpoint.toml.tmp").exists());
        assert!(dir.path().join("checkpoint.toml").exists());
    }

    #[test]
    fn round_trip_preserves_fields() {
        let dir = tempdir().unwrap();
        let checkpoint = sample_checkpoint();

        write_checkpoint(dir.path(), &checkpoint).unwrap();

        let content = fs::read_to_string(dir.path().join("checkpoint.toml")).unwrap();
        let restored: Checkpoint = toml::from_str(&content).unwrap();
        assert_eq!(checkpoint, restored);
    }
}
