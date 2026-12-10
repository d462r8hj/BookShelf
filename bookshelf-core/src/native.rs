//! A blocking [`HttpTransport`] on ureq with rustls, for desktop apps.

use std::io::Read;
use std::time::Duration;

use ureq::ResponseExt;

use crate::error::CoreError;
use crate::http::{HttpHeader, HttpRequest, HttpResponse, HttpTransport};

pub struct NativeTransport {
    follow: ureq::Agent,
    manual: ureq::Agent,
}

impl Default for NativeTransport {
    fn default() -> Self {
        Self::new()
    }
}

fn agent(redirects: u32) -> ureq::Agent {
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .max_redirects(redirects)
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_response(Some(Duration::from_secs(60)))
        .user_agent("BookShelf")
        .build()
        .into()
}

fn network(error: impl std::fmt::Display) -> CoreError {
    CoreError::Network {
        detail: error.to_string(),
    }
}

impl NativeTransport {
    pub fn new() -> Self {
        NativeTransport {
            follow: agent(10),
            manual: agent(0),
        }
    }

    /// Sends a request and returns the open response, for streaming downloads.
    pub fn open(
        &self,
        request: &HttpRequest,
    ) -> Result<ureq::http::Response<ureq::Body>, CoreError> {
        let agent = if request.follow_redirects {
            &self.follow
        } else {
            &self.manual
        };
        let mut builder = ureq::http::Request::builder()
            .method(request.method.as_str())
            .uri(request.url.as_str());
        for h in &request.headers {
            builder = builder.header(h.name.as_str(), h.value.as_str());
        }
        let body = request.body.clone().unwrap_or_default();
        let built = builder.body(body).map_err(|e| CoreError::Invalid {
            detail: e.to_string(),
        })?;
        agent.run(built).map_err(network)
    }
}

impl HttpTransport for NativeTransport {
    fn send(&self, request: HttpRequest) -> Result<HttpResponse, CoreError> {
        let mut response = self.open(&request)?;
        let url = response.get_uri().to_string();
        let headers = response
            .headers()
            .iter()
            .map(|(n, v)| HttpHeader {
                name: n.to_string(),
                value: String::from_utf8_lossy(v.as_bytes()).into_owned(),
            })
            .collect();
        let status = response.status().as_u16();
        let mut body = Vec::new();
        response
            .body_mut()
            .as_reader()
            .read_to_end(&mut body)
            .map_err(network)?;
        Ok(HttpResponse {
            status,
            url,
            headers,
            body,
        })
    }
}
