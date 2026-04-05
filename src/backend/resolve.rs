use crate::config::{BackendDef, OutputFormat};
use crate::error::BackendError;

use super::Backend;

pub fn resolve_format(
    backend_def: &BackendDef,
    backend: &dyn Backend,
) -> Result<OutputFormat, BackendError> {
    if let Some(format) = backend_def.output_format {
        return Ok(format);
    }
    backend
        .supported_formats()
        .first()
        .copied()
        .ok_or(BackendError::NoSupportedFormats)
}

#[cfg(test)]
mod tests {
    use super::*;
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

        async fn invoke(
            &self,
            _prompt: &str,
            _format: OutputFormat,
            _streaming: bool,
        ) -> Result<String, BackendError> {
            unimplemented!()
        }
    }

    #[test]
    fn explicit_format_overrides_supported() {
        let def = BackendDef {
            command: "test".into(),
            args: vec![],
            output_format: Some(OutputFormat::Text),
            streaming: true,
        };
        let backend = MockBackend {
            formats: vec![OutputFormat::Acp, OutputFormat::Json],
        };
        assert_eq!(resolve_format(&def, &backend).unwrap(), OutputFormat::Text);
    }

    #[test]
    fn none_format_returns_first_supported() {
        let def = BackendDef {
            command: "test".into(),
            args: vec![],
            output_format: None,
            streaming: true,
        };
        let backend = MockBackend {
            formats: vec![OutputFormat::Json, OutputFormat::Text],
        };
        assert_eq!(resolve_format(&def, &backend).unwrap(), OutputFormat::Json);
    }

    #[test]
    fn empty_formats_returns_error() {
        let def = BackendDef {
            command: "test".into(),
            args: vec![],
            output_format: None,
            streaming: true,
        };
        let backend = MockBackend { formats: vec![] };
        assert!(matches!(
            resolve_format(&def, &backend),
            Err(BackendError::NoSupportedFormats)
        ));
    }
}
