//! أدوات الرد: رؤوس واحدة لكل رد، وشكل خطأ واحد.

use serde::Serialize;
use worker::Response;

use crate::error::ApiError;

/// الرؤوس اللي بتروح مع كل رد، زي ما هي في عقد الـAPI.
pub const BASE_HEADERS: [(&str, &str); 8] = [
    ("content-type", "application/json; charset=utf-8"),
    ("cache-control", "no-store"),
    ("x-content-type-options", "nosniff"),
    ("x-frame-options", "DENY"),
    ("referrer-policy", "no-referrer"),
    ("cross-origin-resource-policy", "same-site"),
    ("permissions-policy", "geolocation=(), microphone=(), camera=()"),
    ("strict-transport-security", "max-age=31536000; includeSubDomains"),
];

#[derive(Serialize)]
struct ErrorEnvelope {
    error: ErrorDetail,
}

#[derive(Serialize)]
struct ErrorDetail {
    code: &'static str,
    message: &'static str,
    details: Option<()>,
}

pub fn json<T: Serialize>(body: &T, status: u16) -> Result<Response, ApiError> {
    let mut response = Response::from_json(body)
        .map_err(|_| ApiError::Internal("failed to serialize response body"))?
        .with_status(status);
    for (name, value) in BASE_HEADERS {
        response
            .headers_mut()
            .set(name, value)
            .map_err(|_| ApiError::Internal("failed to set response header"))?;
    }
    Ok(response)
}

pub fn error_response(err: &ApiError) -> Result<Response, ApiError> {
    let body = ErrorEnvelope {
        error: ErrorDetail {
            code: err.code(),
            message: err.client_message(),
            details: None,
        },
    };
    let mut response = json(&body, err.status())?;
    if let Some(allowed) = err.allow() {
        response
            .headers_mut()
            .set("allow", &allowed.join(", "))
            .map_err(|_| ApiError::Internal("failed to set allow header"))?;
    }
    Ok(response)
}
