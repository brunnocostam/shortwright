//! [`ImageSearch`] adapter for Wikimedia Commons, where every file is under a
//! free license (or public domain) and carries author/license metadata.
//!
//! One `action=query` call does the search (`generator=search`) and fetches
//! each result's size, URLs and license (`prop=imageinfo`) at once.
//! API docs: <https://www.mediawiki.org/wiki/API:Imageinfo>

use async_trait::async_trait;
use serde::Deserialize;
use shortwright_application::ports::{ImageCandidate, ImageLicense, ImageSearch, ImageSearchError};

use crate::http::{HttpClient, HttpError, HttpResponse, ReqwestHttpClient};

#[cfg(test)]
mod tests;

const API_URL: &str = "https://commons.wikimedia.org/w/api.php";
/// Shorts are 1080×1920; asking for 1080px-wide renders keeps downloads small.
const RENDER_WIDTH: &str = "1080";
/// Below this the image looks blurry once scaled to fill a vertical frame.
const MIN_WIDTH: u32 = 640;
const ALLOWED_MIMES: [&str; 3] = ["image/jpeg", "image/png", "image/webp"];
/// We ask for more results than needed because some get filtered out.
const OVERFETCH: usize = 3;
const MAX_FETCH: usize = 50;

pub struct CommonsImageSearch<H = ReqwestHttpClient> {
    http: H,
}

impl<H: HttpClient> CommonsImageSearch<H> {
    pub fn new(http: H) -> Self {
        Self { http }
    }
}

#[async_trait]
impl<H: HttpClient> ImageSearch for CommonsImageSearch<H> {
    async fn search(
        &self,
        query: &str,
        limit: usize,
    ) -> Result<Vec<ImageCandidate>, ImageSearchError> {
        let query = query.trim();
        if query.is_empty() || limit == 0 {
            return Ok(Vec::new());
        }
        let search = format!("{query} filetype:bitmap");
        let fetch = (limit * OVERFETCH).clamp(10, MAX_FETCH).to_string();
        let params = [
            ("action", "query"),
            ("format", "json"),
            ("formatversion", "2"),
            ("generator", "search"),
            ("gsrnamespace", "6"), // the File: namespace
            ("gsrsearch", search.as_str()),
            ("gsrlimit", fetch.as_str()),
            ("prop", "imageinfo"),
            ("iiprop", "url|size|mime|extmetadata"),
            ("iiurlwidth", RENDER_WIDTH),
            ("iiextmetadatafilter", "Artist|LicenseShortName|LicenseUrl"),
        ];
        let response = self.http.get(API_URL, &params).await.map_err(transport)?;
        let body = ok_body(response)?;
        let parsed: ApiResponse = serde_json::from_slice(&body)
            .map_err(|e| ImageSearchError::Failed(format!("unexpected answer: {e}")))?;
        if let Some(error) = parsed.error {
            return Err(api_error(&error));
        }
        // No `query` key means the search found nothing.
        let mut pages = parsed.query.map_or_else(Vec::new, |q| q.pages);
        // formatversion=2 returns pages in arbitrary order; `index` is the search rank.
        pages.sort_by_key(|page| page.index.unwrap_or(u32::MAX));
        Ok(pages
            .into_iter()
            .filter_map(to_candidate)
            .take(limit)
            .collect())
    }

    async fn download(&self, candidate: &ImageCandidate) -> Result<Vec<u8>, ImageSearchError> {
        let response = self
            .http
            .get(&candidate.file_url, &[])
            .await
            .map_err(transport)?;
        let body = ok_body(response)?;
        if body.is_empty() {
            return Err(ImageSearchError::Failed(format!(
                "empty download: {}",
                candidate.file_url
            )));
        }
        Ok(body)
    }
}

/// Error codes that mean "busy right now, try later" rather than "bad request".
const TRANSIENT_API_ERRORS: [&str; 4] = [
    "cirrussearch-too-busy-error",
    "maxlag",
    "ratelimited",
    "readonly",
];

fn api_error(error: &ApiErrorDto) -> ImageSearchError {
    let message = format!("{}: {}", error.code, error.info);
    if TRANSIENT_API_ERRORS.contains(&error.code.as_str()) {
        ImageSearchError::Unavailable(message)
    } else {
        ImageSearchError::Failed(message)
    }
}

#[allow(clippy::needless_pass_by_value)] // used as `map_err(transport)`
fn transport(error: HttpError) -> ImageSearchError {
    ImageSearchError::Unavailable(error.to_string())
}

/// 429 (rate limited) and 5xx are worth retrying later; anything else is a bug or a bad URL.
fn ok_body(response: HttpResponse) -> Result<Vec<u8>, ImageSearchError> {
    match response.status {
        200 => Ok(response.body),
        status @ (429 | 500..=599) => Err(ImageSearchError::Unavailable(format!("HTTP {status}"))),
        status => Err(ImageSearchError::Failed(format!("HTTP {status}"))),
    }
}

fn to_candidate(page: PageDto) -> Option<ImageCandidate> {
    let info = page.imageinfo?.into_iter().next()?;
    if !ALLOWED_MIMES.contains(&info.mime.as_str()) || info.width < MIN_WIDTH {
        return None;
    }
    let meta = info.extmetadata.unwrap_or_default();
    let license_name = meta.license_short_name.map(|m| m.value)?;
    if !is_free_license(&license_name) {
        return None;
    }
    let author = meta
        .artist
        .map(|m| strip_html(&m.value))
        .filter(|a| !a.is_empty())
        .unwrap_or_else(|| "Unknown author".to_owned());
    Some(ImageCandidate {
        title: page
            .title
            .strip_prefix("File:")
            .unwrap_or(&page.title)
            .to_owned(),
        page_url: info.descriptionurl,
        file_url: info.thumburl.unwrap_or(info.url),
        width: info.width,
        height: info.height,
        author,
        license: ImageLicense {
            name: license_name,
            url: meta.license_url.map(|m| m.value),
        },
    })
}

/// Public domain, `CC0`, `CC BY` and `CC BY-SA` allow commercial use with credit.
/// `NonCommercial` / `NoDerivatives` variants would forbid a monetized, edited video.
fn is_free_license(name: &str) -> bool {
    let normalized = name.to_lowercase().replace(['-', '_'], " ");
    let words: Vec<&str> = normalized.split_whitespace().collect();
    if words.iter().any(|w| matches!(*w, "nc" | "nd")) {
        return false;
    }
    normalized.starts_with("cc0")
        || normalized.starts_with("cc by")
        || normalized.starts_with("public domain")
        || words.first().is_some_and(|w| w.starts_with("pd"))
}

/// Commons returns the author as HTML (usually a link). Keep only the text.
fn strip_html(html: &str) -> String {
    let mut text = String::with_capacity(html.len());
    let mut in_tag = false;
    for c in html.chars() {
        match c {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => text.push(c),
            _ => {}
        }
    }
    let text = text
        .replace("&nbsp;", " ")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&");
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[derive(Debug, Deserialize)]
struct ApiResponse {
    query: Option<QueryDto>,
    error: Option<ApiErrorDto>,
}

#[derive(Debug, Deserialize)]
struct ApiErrorDto {
    code: String,
    info: String,
}

#[derive(Debug, Deserialize)]
struct QueryDto {
    #[serde(default)]
    pages: Vec<PageDto>,
}

#[derive(Debug, Deserialize)]
struct PageDto {
    title: String,
    index: Option<u32>,
    imageinfo: Option<Vec<ImageInfoDto>>,
}

#[derive(Debug, Deserialize)]
struct ImageInfoDto {
    width: u32,
    height: u32,
    mime: String,
    url: String,
    thumburl: Option<String>,
    descriptionurl: String,
    extmetadata: Option<ExtMetadataDto>,
}

#[derive(Debug, Default, Deserialize)]
struct ExtMetadataDto {
    #[serde(rename = "Artist")]
    artist: Option<MetaValue>,
    #[serde(rename = "LicenseShortName")]
    license_short_name: Option<MetaValue>,
    #[serde(rename = "LicenseUrl")]
    license_url: Option<MetaValue>,
}

#[derive(Debug, Deserialize)]
struct MetaValue {
    value: String,
}
