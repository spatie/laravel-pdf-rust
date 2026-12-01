//! PDF rendering, post-processing, and finite-lifetime caching.

use base64::{Engine, engine::general_purpose::STANDARD};
use sha2::{Digest, Sha256};

use super::*;

impl PdfBuilder {
    fn generate(&self, request: &RenderRequest) -> Result<Vec<u8>> {
        if request.options.readiness.is_some() && !self.driver.supports_readiness() {
            return Err(Error::Unsupported("readiness"));
        }
        let mut bytes = self.driver.generate_pdf(request)?;
        if !bytes.starts_with(b"%PDF-") {
            return Err(Error::InvalidOutput("PDF"));
        }
        if let Some(metadata) = &self.document.metadata {
            bytes = processing::metadata(&bytes, metadata)?;
        }
        for processor in &self.processors {
            bytes = processor.process(bytes)?;
        }
        if let Some(encryption) = &self.document.encryption {
            bytes = self.encrypter.encrypt(&bytes, encryption)?;
        }
        Ok(bytes)
    }

    /// Render PDF bytes, applying cache, metadata, post-processors, and encryption.
    pub async fn generate_pdf_content(&self) -> Result<Vec<u8>> {
        let request = self.request()?;
        if let Some(fake) = &self.recorder {
            fake.record(testing::Operation::Generated, self, &request)?;
            return testing::dummy_pdf();
        }
        let cache = if self.cache_enabled.unwrap_or(self.cache_config.automatic) {
            Some(match &self.cache {
                Some(cache) => cache.clone(),
                None => DefaultPdfCache {
                    store: match &self.cache_config.store {
                        Some(name) => laravel::cache::store(name)?,
                        None => laravel::cache::manager().default_store()?,
                    },
                    prefix: self.cache_config.prefix.clone(),
                },
            })
        } else {
            None
        };
        let key = if let Some(cache) = &cache {
            let fingerprint = if let Some(key) = &self.cache_key {
                key.clone()
            } else {
                let input = serde_json::to_vec(&(
                    &request,
                    &self.document.metadata,
                    &self.document.encryption,
                    self.driver.cache_identity(),
                    self.encrypter.cache_identity(),
                    self.processors
                        .iter()
                        .map(|processor| processor.cache_identity())
                        .collect::<Vec<_>>(),
                ))?;
                format!("{:x}", Sha256::digest(input))
            };
            Some(format!("{}:{fingerprint}", cache.prefix))
        } else {
            None
        };
        if let (Some(cache), Some(key)) = (&cache, &key)
            && let Some(encoded) = cache.store.get::<String>(key).await?
        {
            return STANDARD
                .decode(encoded)
                .map_err(|_| Error::Invalid("invalid cached PDF encoding".into()));
        }
        let builder = self.clone();
        let bytes = tokio::task::spawn_blocking(move || builder.generate(&request)).await??;
        if let (Some(cache), Some(key)) = (&cache, &key) {
            cache
                .store
                .put(
                    key,
                    STANDARD.encode(&bytes),
                    self.cache_ttl.unwrap_or(self.cache_config.ttl),
                )
                .await?;
        }
        Ok(bytes)
    }

    /// Render PDF content and encode it with standard Base64.
    pub async fn base64(&self) -> Result<String> {
        Ok(STANDARD.encode(self.generate_pdf_content().await?))
    }
}
