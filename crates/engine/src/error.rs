use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
pub struct Error {
    pub code: &'static str,
    pub message: String,
    /// The underlying error text, unchanged.
    pub detail: String,
}

pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    pub fn new(code: &'static str, message: impl Into<String>, detail: impl ToString) -> Self {
        Self {
            code,
            message: message.into(),
            detail: detail.to_string(),
        }
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.detail.is_empty() {
            return f.write_str(&self.message);
        }
        write!(f, "{} ({})", self.message, self.detail)
    }
}

impl std::error::Error for Error {}
