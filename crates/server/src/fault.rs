use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use vibesync_talk::{Failed, Fault};

#[derive(Debug)]
pub struct Fail {
    pub fault: Fault,
    pub text: Option<String>,
}

pub type Result<T> = std::result::Result<T, Fail>;

impl Fail {
    pub fn inside(error: &dyn std::fmt::Display) -> Self {
        tracing::error!("{error}");
        Fault::Server.into()
    }

    pub fn with(fault: Fault, text: impl ToString) -> Self {
        Self { fault, text: Some(text.to_string()) }
    }

    fn status(&self) -> StatusCode {
        match self.fault {
            Fault::Bad | Fault::Code => StatusCode::BAD_REQUEST,
            Fault::Login => StatusCode::UNAUTHORIZED,
            Fault::Closed | Fault::Forbidden | Fault::State => StatusCode::FORBIDDEN,
            Fault::Missing => StatusCode::NOT_FOUND,
            Fault::Epoch | Fault::LastAdmin | Fault::Taken => StatusCode::CONFLICT,
            Fault::Full => StatusCode::INSUFFICIENT_STORAGE,
            Fault::Large => StatusCode::PAYLOAD_TOO_LARGE,
            Fault::Often => StatusCode::TOO_MANY_REQUESTS,
            Fault::Mail => StatusCode::BAD_GATEWAY,
            Fault::Server => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }
}

impl From<Fault> for Fail {
    fn from(fault: Fault) -> Self {
        Self { fault, text: None }
    }
}

impl From<rusqlite::Error> for Fail {
    fn from(error: rusqlite::Error) -> Self {
        match error {
            rusqlite::Error::QueryReturnedNoRows => Fault::Missing.into(),
            other => Self::inside(&other),
        }
    }
}

impl From<std::io::Error> for Fail {
    fn from(error: std::io::Error) -> Self {
        Self::inside(&error)
    }
}

impl From<vibesync_keys::Error> for Fail {
    fn from(error: vibesync_keys::Error) -> Self {
        Self::inside(&error)
    }
}

impl IntoResponse for Fail {
    fn into_response(self) -> Response {
        (self.status(), Json(Failed { error: self.fault, text: self.text })).into_response()
    }
}

pub fn need(fine: bool, fault: Fault) -> Result<()> {
    if fine { Ok(()) } else { Err(fault.into()) }
}
