use crate::fault::Fail;
use axum::body::Bytes;
use axum::extract::{FromRequest, Request};
use axum::http::header::CONTENT_TYPE;
use axum::response::{IntoResponse, Response};
use serde::{Serialize, de::DeserializeOwned};
use vibesync_talk::{Fault, PACKED, pack, unpack};

pub struct Packed<T>(pub T);

impl<T: DeserializeOwned, S: Send + Sync> FromRequest<S> for Packed<T> {
    type Rejection = Fail;

    async fn from_request(request: Request, state: &S) -> Result<Self, Fail> {
        let data = Bytes::from_request(request, state).await.map_err(|_| Fault::Large)?;
        unpack(&data).map(Self).ok_or_else(|| Fault::Bad.into())
    }
}

impl<T: Serialize> IntoResponse for Packed<T> {
    fn into_response(self) -> Response {
        ([(CONTENT_TYPE, PACKED)], pack(&self.0)).into_response()
    }
}

pub struct Input<T>(pub T);

impl<T: DeserializeOwned, S: Send + Sync> FromRequest<S> for Input<T> {
    type Rejection = Fail;

    async fn from_request(request: Request, state: &S) -> Result<Self, Fail> {
        let data = Bytes::from_request(request, state).await.map_err(|_| Fault::Large)?;
        serde_json::from_slice(&data).map(Self).map_err(|error| Fail::with(Fault::Bad, error))
    }
}
