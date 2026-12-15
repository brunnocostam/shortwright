//! Minimal HTTP GET seam, so adapters that call web APIs can be unit tested
//! with canned responses. [`ReqwestHttpClient`] is the real implementation.

use std::time::Duration;

use async_trait::async_trait;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse {
    pub status: u16,
    pub body: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum HttpError {
    /// DNS, TLS, connection refused, timeout... the request never got an answer.
    #[error("request failed: {0}")]
    Transport(String),
}

#[async_trait]
pub trait HttpClient: Send + Sync {
    /// `query` pairs are URL-encoded and appended to `url`.
    async fn get(&self, url: &str, query: &[(&str, &str)]) -> Result<HttpResponse, HttpError>;
}

/// Identifies the app to the APIs we call, as Wikimedia's policy asks.
/// Deliberately generic: no personal contact details are sent.
pub const USER_AGENT: &str = concat!(
    "Shortwright/",
    env!("CARGO_PKG_VERSION"),
    " (open-source Shorts generator)"
);

#[derive(Debug, Clone)]
pub struct ReqwestHttpClient {
    client: reqwest::Client,
}

impl ReqwestHttpClient {
    /// # Errors
    /// [`HttpError::Transport`] if the TLS backend cannot be initialised.
    pub fn new(timeout: Duration) -> Result<Self, HttpError> {
        let client = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .timeout(timeout)
            .build()
            .map_err(|e| HttpError::Transport(e.to_string()))?;
        Ok(Self { client })
    }
}

#[async_trait]
impl HttpClient for ReqwestHttpClient {
    async fn get(&self, url: &str, query: &[(&str, &str)]) -> Result<HttpResponse, HttpError> {
        let response = self
            .client
            .get(url)
            .query(query)
            .send()
            .await
            .map_err(|e| HttpError::Transport(e.to_string()))?;
        let status = response.status().as_u16();
        let body = response
            .bytes()
            .await
            .map_err(|e| HttpError::Transport(e.to_string()))?;
        Ok(HttpResponse {
            status,
            body: body.to_vec(),
        })
    }
}
