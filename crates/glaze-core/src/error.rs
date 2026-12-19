//! Error type shared by every Glaze crate.

use std::fmt;

/// Broad error classes. They map to stable error codes in CLI output and MCP responses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    Io,
    Parse,
    Version,
    Format,
    Validation,
    Evaluation,
    Render,
    Usage,
    NotFound,
}

impl ErrorKind {
    /// Stable machine readable code, for example `E_VALIDATION`.
    pub fn code(self) -> &'static str {
        match self {
            ErrorKind::Io => "E_IO",
            ErrorKind::Parse => "E_PARSE",
            ErrorKind::Version => "E_VERSION",
            ErrorKind::Format => "E_FORMAT",
            ErrorKind::Validation => "E_VALIDATION",
            ErrorKind::Evaluation => "E_EVALUATION",
            ErrorKind::Render => "E_RENDER",
            ErrorKind::Usage => "E_USAGE",
            ErrorKind::NotFound => "E_NOT_FOUND",
        }
    }
}

/// A Glaze error with an optional subject (file, node, port or parameter) and
/// optional structured editor location (node id, port name, parameter name).
#[derive(Debug, Clone)]
pub struct GlazeError {
    pub kind: ErrorKind,
    pub message: String,
    pub subject: Option<String>,
    /// Node id that caused or owns this error, when known.
    pub node: Option<String>,
    /// Port name on `node` that caused this error, when known.
    pub port: Option<String>,
    /// Parameter name on `node` that caused this error, when known.
    pub param: Option<String>,
}

impl GlazeError {
    pub fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
            subject: None,
            node: None,
            port: None,
            param: None,
        }
    }

    pub fn with_subject(mut self, subject: impl Into<String>) -> Self {
        self.subject = Some(subject.into());
        self
    }

    /// Attach the node that owns this error (used by the editor error list).
    pub fn with_node(mut self, node: impl Into<String>) -> Self {
        let node = node.into();
        if !node.is_empty() {
            self.node = Some(node);
        }
        self
    }

    /// Attach the port on the owning node that caused this error.
    pub fn with_port(mut self, port: impl Into<String>) -> Self {
        let port = port.into();
        if !port.is_empty() {
            self.port = Some(port);
        }
        self
    }

    /// Attach the parameter on the owning node that caused this error.
    pub fn with_param(mut self, param: impl Into<String>) -> Self {
        let param = param.into();
        if !param.is_empty() {
            self.param = Some(param);
        }
        self
    }

    pub fn io(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Io, message)
    }

    pub fn parse(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Parse, message)
    }

    pub fn validation(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Validation, message)
    }

    pub fn evaluation(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Evaluation, message)
    }

    pub fn render(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Render, message)
    }

    pub fn usage(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Usage, message)
    }

    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::NotFound, message)
    }

    /// Code such as `E_VALIDATION`.
    pub fn code(&self) -> &'static str {
        self.kind.code()
    }

    /// Single line form used by CLI diagnostics and tests.
    pub fn one_line(&self) -> String {
        match &self.subject {
            Some(s) => format!("{}: {}: {}", self.code(), s, self.message),
            None => format!("{}: {}", self.code(), self.message),
        }
    }

    /// Combine several validation errors into one report.
    pub fn combine(mut errors: Vec<GlazeError>) -> GlazeError {
        if errors.len() == 1 {
            return errors.remove(0);
        }
        let mut kind = ErrorKind::Validation;
        if let Some(first) = errors.first() {
            kind = first.kind;
        }
        let text = errors
            .iter()
            .map(|e| e.one_line())
            .collect::<Vec<_>>()
            .join("\n");
        GlazeError::new(kind, format!("{} problems found:\n{}", errors.len(), text))
    }
}

impl fmt::Display for GlazeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.one_line())
    }
}

impl std::error::Error for GlazeError {}

pub type Result<T> = std::result::Result<T, GlazeError>;
