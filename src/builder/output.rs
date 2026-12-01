//! Storage, HTTP responses, and mail attachments use native framework types.

use laravel::{http::Response, mail::Attachment, storage::Disk};
use std::path::Path;

use super::*;

impl PdfBuilder {
    async fn content_for_path(&self, path: &Path) -> Result<Vec<u8>> {
        if !path
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("png"))
        {
            return self.generate_pdf_content().await;
        }
        if self.document.metadata.is_some()
            || self.document.encryption.is_some()
            || !self.processors.is_empty()
            || self.cache_enabled.unwrap_or(self.cache_config.automatic)
        {
            return Err(Error::Unsupported(
                "PDF metadata, encryption, post-processing, or caching on PNG output",
            ));
        }
        let request = self.request()?;
        if request.options.readiness.is_some() && !self.driver.supports_readiness() {
            return Err(Error::Unsupported("readiness"));
        }
        let driver = self.driver.clone();
        let bytes = tokio::task::spawn_blocking(move || driver.generate_png(&request)).await??;
        if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            return Err(Error::InvalidOutput("PNG"));
        }
        Ok(bytes)
    }

    /// Save locally or on the selected disk. A `.png` extension requests a screenshot.
    pub async fn save(&self, path: impl AsRef<Path>) -> Result<()> {
        if let Some(fake) = &self.recorder {
            return fake.record(
                testing::Operation::Saved(path.as_ref().to_string_lossy().into()),
                self,
                &self.request()?,
            );
        }
        if let Some(name) = &self.disk_name {
            let disk = laravel::storage::disk(name)?;
            return self
                .save_on_disk(
                    &disk,
                    path.as_ref()
                        .to_str()
                        .ok_or_else(|| Error::Invalid("disk path must be UTF-8".into()))?,
                )
                .await;
        }
        std::fs::write(&path, self.content_for_path(path.as_ref()).await?)?;
        Ok(())
    }

    /// Save through an explicit framework disk, using its path validation.
    pub async fn save_on_disk(&self, disk: &Disk, path: &str) -> Result<()> {
        if let Some(fake) = &self.recorder {
            return fake.record(
                testing::Operation::Saved(path.into()),
                self,
                &self.request()?,
            );
        }
        disk.put(path, self.content_for_path(Path::new(path)).await?)
            .await?;
        Ok(())
    }

    /// Render a binary HTTP response. Filenames containing control characters are rejected.
    pub async fn to_response(&self) -> Result<Response> {
        let name = if self.document.name.is_empty() {
            "document.pdf"
        } else {
            &self.document.name
        };
        if name.chars().any(char::is_control) {
            return Err(Error::Invalid("control character in PDF filename".into()));
        }
        let fallback: String = name
            .chars()
            .map(|character| {
                if character.is_ascii_alphanumeric() || matches!(character, '.' | '-' | '_') {
                    character
                } else {
                    '_'
                }
            })
            .collect();
        let encoded: String = name
            .as_bytes()
            .iter()
            .map(|byte| {
                if byte.is_ascii_alphanumeric() || b".-_".contains(byte) {
                    (*byte as char).to_string()
                } else {
                    format!("%{byte:02X}")
                }
            })
            .collect();
        let bytes = if let Some(fake) = &self.recorder {
            fake.record(testing::Operation::Responded, self, &self.request()?)?;
            testing::dummy_pdf()?
        } else {
            self.generate_pdf_content().await?
        };
        let mut response = Response::new(bytes);
        *response.headers_mut() = self.headers.clone();
        response.headers_mut().insert(
            http::header::CONTENT_TYPE,
            http::HeaderValue::from_static("application/pdf"),
        );
        response.headers_mut().insert(
            http::header::CONTENT_DISPOSITION,
            http::HeaderValue::from_str(&format!(
                "{}; filename=\"{fallback}\"; filename*=UTF-8''{encoded}",
                self.disposition
            ))
            .map_err(|_| Error::Invalid("invalid filename".into()))?,
        );
        Ok(response)
    }

    /// Render a framework mail attachment with the configured filename.
    pub async fn to_mail_attachment(&self) -> Result<Attachment> {
        Ok(Attachment::from_bytes(
            self.generate_pdf_content().await?,
            if self.document.name.is_empty() {
                "document.pdf".to_owned()
            } else {
                self.document.name.clone()
            },
        )
        .content_type("application/pdf"))
    }
}
