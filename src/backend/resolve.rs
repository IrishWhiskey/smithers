use crate::config::OutputFormat;
use crate::error::BackendError;

use super::Backend;

/// Resolve the output format for a backend.
///
/// Uses the first format from the backend's supported formats list.
pub fn resolve_format(backend: &dyn Backend) -> Result<OutputFormat, BackendError> {
    backend
        .supported_formats()
        .first()
        .copied()
        .ok_or(BackendError::NoSupportedFormats)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::r#trait::InvokeParams;
    use crate::error::BackendError;
    use async_trait::async_trait;

    struct MockBackend {
        formats: Vec<OutputFormat>,
    }

    #[async_trait]
    impl Backend for MockBackend {
        fn supported_formats(&self) -> &[OutputFormat] {
            &self.formats
        }

        fn command(&self) -> &str {
            "mock"
        }

        async fn invoke_quiet(
            &self,
            _prompt: &str,
            _format: OutputFormat,
            _streaming: bool,
            _quiet: bool,
            _params: &InvokeParams,
        ) -> Result<String, BackendError> {
            unimplemented!()
        }
    }

    #[test]
    fn returns_first_supported() {
        let backend = MockBackend {
            formats: vec![OutputFormat::Json, OutputFormat::Text],
        };
        assert_eq!(resolve_format(&backend).unwrap(), OutputFormat::Json);
    }

    #[test]
    fn empty_formats_returns_error() {
        let backend = MockBackend { formats: vec![] };
        assert!(matches!(
            resolve_format(&backend),
            Err(BackendError::NoSupportedFormats)
        ));
    }
}
