/// Errors the core reports. The apps turn each variant into a localized message.
#[derive(Debug, Clone, PartialEq, thiserror::Error, serde::Serialize, uniffi::Error)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum CoreError {
    /// The transport could not reach the server.
    #[error("network error: {detail}")]
    Network { detail: String },
    /// 401: wrong user name, password or API key.
    #[error("sign-in failed")]
    Unauthorized,
    /// 403.
    #[error("access denied")]
    Forbidden,
    /// 404.
    #[error("not found: {path}")]
    NotFound { path: String },
    /// 5xx.
    #[error("server error ({status})")]
    Server { status: u16 },
    /// Any other status outside 2xx.
    #[error("unexpected response ({status})")]
    UnexpectedStatus { status: u16 },
    /// The server's answer could not be read.
    #[error("could not read the response: {detail}")]
    Parse { detail: String },
    /// Calibre-Web's web login did not work.
    #[error("Calibre-Web sign-in failed")]
    CalibreLogin,
    /// The read flag could not be found on the book's page.
    #[error("the read status could not be changed")]
    ReadState,
    /// A bad address or argument.
    #[error("invalid: {detail}")]
    Invalid { detail: String },
    /// Reading or writing a local file failed.
    #[error("file error: {detail}")]
    Io { detail: String },
}

impl From<uniffi::UnexpectedUniFFICallbackError> for CoreError {
    fn from(error: uniffi::UnexpectedUniFFICallbackError) -> Self {
        CoreError::Network {
            detail: error.reason,
        }
    }
}

impl From<std::io::Error> for CoreError {
    fn from(error: std::io::Error) -> Self {
        CoreError::Io {
            detail: error.to_string(),
        }
    }
}

impl From<serde_json::Error> for CoreError {
    fn from(error: serde_json::Error) -> Self {
        CoreError::Parse {
            detail: error.to_string(),
        }
    }
}

pub type Result<T> = std::result::Result<T, CoreError>;
