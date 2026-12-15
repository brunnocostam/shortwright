//! Port for finding freely licensed images for a scene and downloading them.

use async_trait::async_trait;

/// The license an image is published under, e.g. `CC BY-SA 4.0`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageLicense {
    pub name: String,
    pub url: Option<String>,
}

/// A usable image found for a query, with everything needed to credit it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageCandidate {
    pub title: String,
    /// Human-facing page of the image (where its license is shown).
    pub page_url: String,
    /// Direct link to a render-sized version of the file.
    pub file_url: String,
    pub width: u32,
    pub height: u32,
    /// Plain-text author, `"Unknown author"` when the source has none.
    pub author: String,
    pub license: ImageLicense,
}

impl ImageCandidate {
    /// One line for the video description, as free licenses require attribution:
    /// `Title — Author, CC BY-SA 4.0 (https://...)`.
    pub fn credit_line(&self) -> String {
        format!(
            "{} — {}, {} ({})",
            self.title, self.author, self.license.name, self.page_url
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ImageSearchError {
    #[error("image service unavailable: {0}")]
    Unavailable(String),
    #[error("image search failed: {0}")]
    Failed(String),
}

#[async_trait]
pub trait ImageSearch: Send + Sync {
    /// Best matches first, at most `limit`. Only freely licensed images.
    ///
    /// # Errors
    /// [`ImageSearchError`] when the service fails or answers garbage.
    async fn search(
        &self,
        query: &str,
        limit: usize,
    ) -> Result<Vec<ImageCandidate>, ImageSearchError>;

    /// Downloads the candidate's `file_url`.
    ///
    /// # Errors
    /// [`ImageSearchError`] when the download fails or is empty.
    async fn download(&self, candidate: &ImageCandidate) -> Result<Vec<u8>, ImageSearchError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn credit_line_names_title_author_license_and_page() {
        let candidate = ImageCandidate {
            title: "Estádio dos Aflitos.jpg".into(),
            page_url: "https://commons.wikimedia.org/wiki/File:Est%C3%A1dio_dos_Aflitos.jpg".into(),
            file_url: "https://upload.wikimedia.org/x.jpg".into(),
            width: 1600,
            height: 1200,
            author: "Andre Oliveira".into(),
            license: ImageLicense {
                name: "CC BY 2.0".into(),
                url: None,
            },
        };
        assert_eq!(
            candidate.credit_line(),
            "Estádio dos Aflitos.jpg — Andre Oliveira, CC BY 2.0 \
             (https://commons.wikimedia.org/wiki/File:Est%C3%A1dio_dos_Aflitos.jpg)"
        );
    }
}
