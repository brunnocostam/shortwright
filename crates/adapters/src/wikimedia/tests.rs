//! Unit tests for the Wikimedia Commons image search, using a fake HTTP client.
#![allow(clippy::unnecessary_wraps)] // helpers mirror the client's Result signature

use std::collections::VecDeque;
use std::sync::Mutex;

use async_trait::async_trait;
use serde_json::{Value, json};
use shortwright_application::ports::{ImageCandidate, ImageLicense, ImageSearch, ImageSearchError};

use super::{CommonsImageSearch, is_free_license, strip_html};
use crate::http::{HttpClient, HttpError, HttpResponse, ReqwestHttpClient};

type Call = (String, Vec<(String, String)>);

/// Fake client: plays queued responses and records `(url, query)` per call.
#[derive(Default)]
struct FakeHttp {
    responses: Mutex<VecDeque<Result<HttpResponse, HttpError>>>,
    calls: Mutex<Vec<Call>>,
}

impl FakeHttp {
    fn with(responses: Vec<Result<HttpResponse, HttpError>>) -> Self {
        Self {
            responses: Mutex::new(responses.into()),
            calls: Mutex::default(),
        }
    }

    fn calls(&self) -> Vec<Call> {
        self.calls.lock().unwrap().clone()
    }
}

#[async_trait]
impl HttpClient for FakeHttp {
    async fn get(&self, url: &str, query: &[(&str, &str)]) -> Result<HttpResponse, HttpError> {
        self.calls.lock().unwrap().push((
            url.to_owned(),
            query
                .iter()
                .map(|&(k, v)| (k.to_owned(), v.to_owned()))
                .collect(),
        ));
        self.responses
            .lock()
            .unwrap()
            .pop_front()
            .expect("unexpected extra HTTP call")
    }
}

fn json_ok(body: &Value) -> Result<HttpResponse, HttpError> {
    Ok(HttpResponse {
        status: 200,
        body: body.to_string().into_bytes(),
    })
}

fn status(code: u16) -> Result<HttpResponse, HttpError> {
    Ok(HttpResponse {
        status: code,
        body: Vec::new(),
    })
}

/// One search result page shaped like the real API (formatversion=2).
fn page(index: u32, name: &str, width: u32, mime: &str, license: Option<&str>) -> Value {
    let mut extmetadata = json!({
        "Artist": { "value": "<a href=\"https://www.flickr.com/photos/x\">Andre Oliveira</a>" },
        "LicenseUrl": { "value": "https://creativecommons.org/licenses/by/2.0" }
    });
    if let Some(license) = license {
        extmetadata["LicenseShortName"] = json!({ "value": license });
    }
    json!({
        "title": format!("File:{name}"),
        "index": index,
        "imageinfo": [{
            "width": width,
            "height": 1200,
            "mime": mime,
            "url": format!("https://upload.wikimedia.org/original/{name}"),
            "thumburl": format!("https://upload.wikimedia.org/thumb/1080px-{name}"),
            "descriptionurl": format!("https://commons.wikimedia.org/wiki/File:{name}"),
            "extmetadata": extmetadata
        }]
    })
}

fn results(pages: &[Value]) -> Value {
    json!({ "batchcomplete": true, "query": { "pages": pages } })
}

fn search(http: FakeHttp) -> CommonsImageSearch<FakeHttp> {
    CommonsImageSearch::new(http)
}

fn param<'a>(call: &'a Call, key: &str) -> &'a str {
    call.1
        .iter()
        .find(|(k, _)| k == key)
        .map_or_else(|| panic!("missing param {key}"), |(_, v)| v.as_str())
}

#[tokio::test]
async fn searches_bitmaps_in_the_file_namespace_with_license_metadata() {
    let images = search(FakeHttp::with(vec![json_ok(&results(&[]))]));

    images.search("Estádio dos Aflitos", 3).await.unwrap();

    let calls = images.http.calls();
    assert_eq!(calls.len(), 1);
    let call = &calls[0];
    assert_eq!(call.0, "https://commons.wikimedia.org/w/api.php");
    assert_eq!(
        param(call, "gsrsearch"),
        "Estádio dos Aflitos filetype:bitmap"
    );
    assert_eq!(param(call, "gsrnamespace"), "6");
    assert_eq!(param(call, "iiurlwidth"), "1080");
    assert!(param(call, "iiprop").contains("extmetadata"));
    // Overfetch: 3 wanted × 3, but never fewer than 10.
    assert_eq!(param(call, "gsrlimit"), "10");
}

#[tokio::test]
async fn maps_a_result_into_a_creditable_candidate() {
    let images = search(FakeHttp::with(vec![json_ok(&results(&[page(
        1,
        "Estádio dos Aflitos.jpg",
        1600,
        "image/jpeg",
        Some("CC BY 2.0"),
    )]))]));

    let found = images.search("Aflitos", 1).await.unwrap();

    assert_eq!(
        found,
        vec![ImageCandidate {
            title: "Estádio dos Aflitos.jpg".into(),
            page_url: "https://commons.wikimedia.org/wiki/File:Estádio dos Aflitos.jpg".into(),
            file_url: "https://upload.wikimedia.org/thumb/1080px-Estádio dos Aflitos.jpg".into(),
            width: 1600,
            height: 1200,
            author: "Andre Oliveira".into(),
            license: ImageLicense {
                name: "CC BY 2.0".into(),
                url: Some("https://creativecommons.org/licenses/by/2.0".into()),
            },
        }]
    );
}

#[tokio::test]
async fn orders_by_search_rank_not_by_response_order() {
    let images = search(FakeHttp::with(vec![json_ok(&results(&[
        page(3, "c.jpg", 1600, "image/jpeg", Some("CC0")),
        page(1, "a.jpg", 1600, "image/jpeg", Some("CC0")),
        page(2, "b.jpg", 1600, "image/jpeg", Some("CC0")),
    ]))]));

    let found = images.search("x", 3).await.unwrap();

    let titles: Vec<_> = found.iter().map(|c| c.title.as_str()).collect();
    assert_eq!(titles, vec!["a.jpg", "b.jpg", "c.jpg"]);
}

#[tokio::test]
async fn drops_unusable_results_and_respects_the_limit() {
    let images = search(FakeHttp::with(vec![json_ok(&results(&[
        page(1, "logo.svg.png", 1600, "image/png", Some("Non-free logo")),
        page(2, "anim.gif", 1600, "image/gif", Some("CC0")),
        page(3, "tiny.jpg", 320, "image/jpeg", Some("CC0")),
        page(4, "no-license.jpg", 1600, "image/jpeg", None),
        page(5, "good-1.jpg", 1600, "image/jpeg", Some("CC BY-SA 4.0")),
        page(6, "good-2.jpg", 1600, "image/jpeg", Some("Public domain")),
        page(7, "good-3.jpg", 1600, "image/jpeg", Some("CC0")),
        json!({ "title": "File:no-info.jpg", "index": 8 }),
    ]))]));

    let found = images.search("x", 2).await.unwrap();

    let titles: Vec<_> = found.iter().map(|c| c.title.as_str()).collect();
    assert_eq!(titles, vec!["good-1.jpg", "good-2.jpg"]);
}

#[tokio::test]
async fn missing_author_becomes_unknown() {
    let mut result = page(1, "a.jpg", 1600, "image/jpeg", Some("CC0"));
    result["imageinfo"][0]["extmetadata"]
        .as_object_mut()
        .unwrap()
        .remove("Artist");
    let images = search(FakeHttp::with(vec![json_ok(&results(&[result]))]));

    let found = images.search("x", 1).await.unwrap();

    assert_eq!(found[0].author, "Unknown author");
}

#[tokio::test]
async fn no_matches_is_an_empty_list() {
    // The API omits `query` entirely when nothing matches.
    let images = search(FakeHttp::with(vec![json_ok(
        &json!({ "batchcomplete": true }),
    )]));

    assert_eq!(images.search("xyzzy", 3).await.unwrap(), vec![]);
}

#[tokio::test]
async fn blank_query_does_not_call_the_api() {
    let images = search(FakeHttp::default());

    assert_eq!(images.search("   ", 3).await.unwrap(), vec![]);
    assert_eq!(images.http.calls().len(), 0);
}

#[tokio::test]
async fn api_error_is_a_failure() {
    let images = search(FakeHttp::with(vec![json_ok(&json!({
        "error": { "code": "badvalue", "info": "Unrecognized value" }
    }))]));

    assert_eq!(
        images.search("x", 1).await,
        Err(ImageSearchError::Failed(
            "badvalue: Unrecognized value".into()
        ))
    );
}

#[tokio::test]
async fn busy_search_backend_is_unavailable_not_failed() {
    // Seen for real: Commons answers HTTP 200 with this error under load.
    let images = search(FakeHttp::with(vec![json_ok(&json!({
        "error": {
            "code": "cirrussearch-too-busy-error",
            "info": "Search is currently too busy. Please try again later."
        }
    }))]));

    assert!(matches!(
        images.search("x", 1).await,
        Err(ImageSearchError::Unavailable(_))
    ));
}

#[tokio::test]
async fn rate_limits_outages_and_network_errors_mean_unavailable() {
    let images = search(FakeHttp::with(vec![
        status(429),
        status(503),
        Err(HttpError::Transport("dns".into())),
    ]));

    for _ in 0..3 {
        assert!(matches!(
            images.search("x", 1).await,
            Err(ImageSearchError::Unavailable(_))
        ));
    }
}

#[tokio::test]
async fn download_returns_the_file_bytes() {
    let images = search(FakeHttp::with(vec![Ok(HttpResponse {
        status: 200,
        body: vec![0xFF, 0xD8, 0xFF],
    })]));
    let candidate = candidate("https://upload.wikimedia.org/thumb/a.jpg");

    assert_eq!(
        images.download(&candidate).await.unwrap(),
        vec![0xFF, 0xD8, 0xFF]
    );
    assert_eq!(
        images.http.calls()[0].0,
        "https://upload.wikimedia.org/thumb/a.jpg"
    );
}

#[tokio::test]
async fn download_rejects_missing_or_empty_files() {
    let images = search(FakeHttp::with(vec![status(404), json_ok(&json!(null))]));
    let candidate = candidate("https://upload.wikimedia.org/thumb/a.jpg");

    assert_eq!(
        images.download(&candidate).await,
        Err(ImageSearchError::Failed("HTTP 404".into()))
    );
    // `null` is 4 bytes, so use a truly empty body instead.
    let images = search(FakeHttp::with(vec![Ok(HttpResponse {
        status: 200,
        body: vec![],
    })]));
    assert!(matches!(
        images.download(&candidate).await,
        Err(ImageSearchError::Failed(_))
    ));
}

#[test]
fn free_licenses_allow_commercial_use_with_edits() {
    for ok in [
        "CC0",
        "CC BY 2.0",
        "CC BY-SA 4.0",
        "CC-BY-SA-3.0",
        "Public domain",
        "PD-old",
    ] {
        assert!(is_free_license(ok), "{ok} should be accepted");
    }
    for bad in [
        "CC BY-NC 2.0",
        "CC BY-ND 4.0",
        "CC BY-NC-SA 2.0",
        "Fair use",
        "All rights reserved",
    ] {
        assert!(!is_free_license(bad), "{bad} should be rejected");
    }
}

#[test]
fn author_html_is_reduced_to_text() {
    assert_eq!(
        strip_html("<a href=\"x\">Andre&nbsp;Oliveira</a> &amp; <span>Clube</span>\n"),
        "Andre Oliveira & Clube"
    );
}

fn candidate(file_url: &str) -> ImageCandidate {
    ImageCandidate {
        title: "a.jpg".into(),
        page_url: "https://commons.wikimedia.org/wiki/File:a.jpg".into(),
        file_url: file_url.into(),
        width: 1080,
        height: 1920,
        author: "Someone".into(),
        license: ImageLicense {
            name: "CC0".into(),
            url: None,
        },
    }
}

/// Calls the real Commons API and downloads the top image. Run with:
/// `cargo test -p shortwright-adapters real_commons -- --ignored --nocapture`
#[tokio::test]
#[ignore = "network: calls the real Wikimedia Commons API"]
async fn real_commons_finds_and_downloads_a_free_image() {
    let http = ReqwestHttpClient::new(std::time::Duration::from_secs(30)).unwrap();
    let images = CommonsImageSearch::new(http);

    let found = images.search("Estádio dos Aflitos", 3).await.unwrap();
    for c in &found {
        println!("{}x{}  {}", c.width, c.height, c.credit_line());
    }
    assert_ne!(found.len(), 0);

    let bytes = images.download(&found[0]).await.unwrap();
    let path = std::env::temp_dir().join("shortwright-image.jpg");
    std::fs::write(&path, &bytes).unwrap();
    println!("downloaded {} bytes to {}", bytes.len(), path.display());
    assert!(bytes.len() > 10_000);
}
