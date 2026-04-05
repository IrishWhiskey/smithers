use std::path::{Path, PathBuf};

use crate::error::SmithersError;

pub fn find_smithers_dir() -> Result<PathBuf, SmithersError> {
    let start = std::env::current_dir().map_err(SmithersError::Io)?;
    find_smithers_dir_from(&start)
}

fn find_smithers_dir_from(start: &Path) -> Result<PathBuf, SmithersError> {
    let mut dir = start.to_path_buf();
    loop {
        let candidate = dir.join(".smithers");
        if candidate.is_dir() {
            return Ok(candidate);
        }
        if !dir.pop() {
            return Err(SmithersError::SmithersDirNotFound);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn finds_smithers_in_current_dir() {
        let tmp = TempDir::new().unwrap();
        std::fs::create_dir(tmp.path().join(".smithers")).unwrap();

        let result = find_smithers_dir_from(tmp.path()).unwrap();
        assert_eq!(result, tmp.path().join(".smithers"));
    }

    #[test]
    fn finds_smithers_in_parent_dir() {
        let tmp = TempDir::new().unwrap();
        std::fs::create_dir(tmp.path().join(".smithers")).unwrap();
        let nested = tmp.path().join("a").join("b").join("c");
        std::fs::create_dir_all(&nested).unwrap();

        let result = find_smithers_dir_from(&nested).unwrap();
        assert_eq!(result, tmp.path().join(".smithers"));
    }

    #[test]
    fn returns_error_when_not_found() {
        let tmp = TempDir::new().unwrap();

        let result = find_smithers_dir_from(tmp.path());
        assert!(result.is_err());
        assert!(matches!(
            result.unwrap_err(),
            SmithersError::SmithersDirNotFound
        ));
    }

    #[test]
    fn skips_smithers_file_not_directory() {
        let tmp = TempDir::new().unwrap();
        std::fs::write(tmp.path().join(".smithers"), "not a directory").unwrap();

        let result = find_smithers_dir_from(tmp.path());
        assert!(matches!(
            result.unwrap_err(),
            SmithersError::SmithersDirNotFound
        ));
    }
}
