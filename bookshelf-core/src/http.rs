use std::sync::Arc;

use base64::Engine;
use chrono::{DateTime, Local, NaiveDate, NaiveDateTime, SecondsFormat, TimeZone, Utc};
use url::Url;

use crate::error::{CoreError, Result};

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, uniffi::Record)]
#[serde(rename_all = "camelCase")]
pub struct HttpHeader {
    pub name: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, uniffi::Record)]
#[serde(rename_all = "camelCase")]
pub struct HttpRequest {
    pub method: String,
    pub url: String,
    pub headers: Vec<HttpHeader>,
    pub body: Option<Vec<u8>>,
    /// When false the transport must return 3xx responses as they are.
    /// It must never store or send cookies on its own.
    pub follow_redirects: bool,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, uniffi::Record)]
#[serde(rename_all = "camelCase")]
pub struct HttpResponse {
    pub status: u16,
    /// The final address after redirects.
    pub url: String,
    pub headers: Vec<HttpHeader>,
    pub body: Vec<u8>,
}

/// Sends HTTP requests for the core. Implemented by each app.
#[uniffi::export(with_foreign)]
pub trait HttpTransport: Send + Sync {
    fn send(&self, request: HttpRequest) -> std::result::Result<HttpResponse, CoreError>;
}

impl HttpRequest {
    pub fn new(method: &str, url: impl Into<String>) -> Self {
        HttpRequest {
            method: method.into(),
            url: url.into(),
            headers: Vec::new(),
            body: None,
            follow_redirects: true,
        }
    }

    pub fn get(url: impl Into<String>) -> Self {
        Self::new("GET", url)
    }

    pub fn header(mut self, name: &str, value: impl Into<String>) -> Self {
        let value = value.into();
        self.headers.retain(|h| !h.name.eq_ignore_ascii_case(name));
        self.headers.push(HttpHeader {
            name: name.into(),
            value,
        });
        self
    }

    pub fn headers(mut self, headers: &[HttpHeader]) -> Self {
        for h in headers {
            self = self.header(&h.name, h.value.clone());
        }
        self
    }

    pub fn json(self, value: &serde_json::Value) -> Self {
        let mut request = self.header("Content-Type", "application/json");
        request.body = Some(value.to_string().into_bytes());
        request
    }

    pub fn form(self, fields: &[(&str, &str)]) -> Self {
        let mut request = self.header("Content-Type", "application/x-www-form-urlencoded");
        request.body = Some(form_encode(fields).into_bytes());
        request
    }
}

impl HttpResponse {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|h| h.name.eq_ignore_ascii_case(name))
            .map(|h| h.value.as_str())
    }

    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

/// Sends a request and turns non-2xx answers into errors.
pub fn send(transport: &Arc<dyn HttpTransport>, request: HttpRequest) -> Result<HttpResponse> {
    let response = transport.send(request)?;
    check(response)
}

pub fn check(response: HttpResponse) -> Result<HttpResponse> {
    match response.status {
        200..=299 => Ok(response),
        401 => Err(CoreError::Unauthorized),
        403 => Err(CoreError::Forbidden),
        404 => Err(CoreError::NotFound {
            path: Url::parse(&response.url)
                .map(|u| u.path().to_string())
                .unwrap_or_default(),
        }),
        500..=599 => Err(CoreError::Server {
            status: response.status,
        }),
        status => Err(CoreError::UnexpectedStatus { status }),
    }
}

pub fn send_json<T: serde::de::DeserializeOwned>(
    transport: &Arc<dyn HttpTransport>,
    request: HttpRequest,
) -> Result<T> {
    let response = send(transport, request.header("Accept", "application/json"))?;
    Ok(serde_json::from_slice(&response.body)?)
}

pub fn basic_auth(user: &str, password: &str) -> String {
    format!(
        "Basic {}",
        base64::engine::general_purpose::STANDARD.encode(format!("{user}:{password}"))
    )
}

/// Appends `path` to the base address, keeping the base's own path
/// (a server under `https://host/komga` stays there).
pub fn api_url(base: &str, path: &str, query: &[(&str, &str)]) -> Result<String> {
    let mut url = Url::parse(base.trim()).map_err(|e| CoreError::Invalid {
        detail: format!("{base}: {e}"),
    })?;
    let joined = format!("{}{}", url.path().trim_end_matches('/'), path);
    url.set_path(&joined);
    url.set_query(None);
    if !query.is_empty() {
        let mut sorted = query.to_vec();
        sorted.sort_by(|a, b| a.0.cmp(b.0));
        url.query_pairs_mut().extend_pairs(sorted);
    }
    Ok(url.to_string())
}

pub fn resolve(base: &str, href: &str) -> Option<String> {
    Url::parse(base)
        .ok()?
        .join(href)
        .ok()
        .map(|u| u.to_string())
}

const FORM: &percent_encoding::AsciiSet = &percent_encoding::NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');

pub fn form_encode(fields: &[(&str, &str)]) -> String {
    fields
        .iter()
        .map(|(k, v)| format!("{k}={}", percent_encoding::utf8_percent_encode(v, FORM)))
        .collect::<Vec<_>>()
        .join("&")
}

/// Parses the date formats the servers send into Unix milliseconds.
/// Komga sometimes sends local date-times without a zone.
pub fn parse_date(value: &str) -> Option<i64> {
    let value = value.trim();
    if let Ok(date) = DateTime::parse_from_rfc3339(value) {
        return Some(date.timestamp_millis());
    }
    for format in ["%Y-%m-%dT%H:%M:%S%.f", "%Y-%m-%dT%H:%M:%S"] {
        if let Ok(naive) = NaiveDateTime::parse_from_str(value, format) {
            return Local
                .from_local_datetime(&naive)
                .earliest()
                .map(|d| d.timestamp_millis());
        }
    }
    NaiveDate::parse_from_str(value, "%Y-%m-%d")
        .ok()
        .and_then(|d| d.and_hms_opt(0, 0, 0))
        .map(|d| Utc.from_utc_datetime(&d).timestamp_millis())
}

pub fn iso_date(millis: i64) -> String {
    Utc.timestamp_millis_opt(millis)
        .single()
        .unwrap_or_default()
        .to_rfc3339_opts(SecondsFormat::Millis, true)
}

pub fn now_millis() -> i64 {
    Utc::now().timestamp_millis()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn api_url_keeps_base_path() {
        assert_eq!(
            api_url(
                "https://host/komga/",
                "/api/v1/books",
                &[("size", "20"), ("page", "0")]
            )
            .unwrap(),
            "https://host/komga/api/v1/books?page=0&size=20"
        );
        assert_eq!(
            api_url("http://h:8083", "/opds", &[]).unwrap(),
            "http://h:8083/opds"
        );
    }

    #[test]
    fn dates() {
        assert_eq!(parse_date("2024-01-02T03:04:05Z"), Some(1704164645000));
        assert_eq!(
            parse_date("2024-01-02T03:04:05.250+00:00"),
            Some(1704164645250)
        );
        assert!(parse_date("2024-01-02T03:04:05.123456").is_some());
        assert_eq!(iso_date(1704164645250), "2024-01-02T03:04:05.250Z");
    }

    #[test]
    fn form() {
        assert_eq!(
            form_encode(&[("a", "x y&z"), ("b", "ä")]),
            "a=x%20y%26z&b=%C3%A4"
        );
        assert_eq!(basic_auth("test", "test"), "Basic dGVzdDp0ZXN0");
    }
}
