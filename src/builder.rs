use crate::{drivers::PdfDriver, *};
use laravel::cache::Repository;
use serde_json::Value;
use std::{collections::BTreeMap, sync::Arc, time::Duration};

mod generation;
mod output;
mod queue;

/// A framework cache repository and namespace for rendered PDFs.
#[derive(Clone)]
pub struct DefaultPdfCache {
    /// Application-owned cache repository.
    pub store: Repository,
    /// Namespace prepended to automatic and explicit keys.
    pub prefix: String,
}
/// Fluent PDF configuration. Setters consume the builder; output methods borrow it.
#[must_use]
#[derive(Clone)]
pub struct PdfBuilder {
    /// Serializable document settings, also available to fake assertions.
    pub document: PdfDocument,
    pub(crate) driver: Arc<dyn PdfDriver>,
    pub(crate) encrypter: Arc<dyn PdfEncrypter>,
    processors: Vec<Arc<dyn PdfPostProcessor>>,
    cache: Option<DefaultPdfCache>,
    pub(crate) cache_config: PdfCacheConfig,
    cache_enabled: Option<bool>,
    cache_ttl: Option<Duration>,
    cache_key: Option<String>,
    headers: http::HeaderMap,
    disposition: &'static str,
    pub(crate) disk_name: Option<String>,
    recorder: Option<testing::PdfFake>,
    dispatch: crate::queue::DispatchPdf,
    connection: Option<String>,
    queue: Option<String>,
}

impl std::fmt::Debug for PdfBuilder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PdfBuilder")
            .field("document", &self.document)
            .finish_non_exhaustive()
    }
}

impl PdfBuilder {
    /// Start a document using a concrete renderer.
    pub fn new(driver: impl PdfDriver + 'static) -> Self {
        Self::with_driver(Arc::new(driver))
    }
    /// Start a document using a shared renderer.
    pub fn with_driver(driver: Arc<dyn PdfDriver>) -> Self {
        Self {
            document: PdfDocument::default(),
            driver,
            encrypter: Arc::new(DefaultPdfEncrypter),
            processors: vec![],
            cache: None,
            cache_config: PdfCacheConfig::default(),
            cache_enabled: None,
            cache_ttl: None,
            cache_key: None,
            headers: http::HeaderMap::new(),
            disposition: "inline",
            disk_name: None,
            recorder: None,
            dispatch: crate::queue::dispatch::<GeneratePdfJob>,
            connection: None,
            queue: None,
        }
    }
    /// Replace this document's renderer.
    pub fn set_driver(mut self, driver: impl PdfDriver + 'static) -> Self {
        self.driver = Arc::new(driver);
        self
    }
    /// Set body HTML, replacing any body view.
    pub fn html(mut self, html: impl Into<String>) -> Self {
        self.document.html = html.into();
        self.document.view = None;
        self
    }
    /// Set header HTML, replacing any header view.
    pub fn header_html(mut self, html: impl Into<String>) -> Self {
        self.document.header_html = Some(html.into());
        self.document.header_view = None;
        self
    }
    /// Set footer HTML, replacing any footer view.
    pub fn footer_html(mut self, html: impl Into<String>) -> Self {
        self.document.footer_html = Some(html.into());
        self.document.footer_view = None;
        self
    }
    /// Select a body template, rendered in the framework application context.
    pub fn view(mut self, name: impl Into<String>, data: Value) -> Self {
        self.document.view = Some(View {
            name: name.into(),
            data,
        });
        self
    }
    /// Select a header template.
    pub fn header_view(mut self, name: impl Into<String>, data: Value) -> Self {
        self.document.header_view = Some(View {
            name: name.into(),
            data,
        });
        self
    }
    /// Select a footer template.
    pub fn footer_view(mut self, name: impl Into<String>, data: Value) -> Self {
        self.document.footer_view = Some(View {
            name: name.into(),
            data,
        });
        self
    }
    /// Set the response and attachment filename, appending `.pdf` if absent.
    pub fn name(mut self, name: impl Into<String>) -> Self {
        let mut name = name.into();
        if !name.to_ascii_lowercase().ends_with(".pdf") {
            name.push_str(".pdf");
        }
        self.document.name = name;
        self
    }
    /// Display HTTP responses inline. This is the default disposition.
    pub fn inline(mut self) -> Self {
        self.disposition = "inline";
        self
    }
    /// Download HTTP responses as attachments, defaulting to `download.pdf`.
    pub fn download(mut self) -> Self {
        self.disposition = "attachment";
        if self.document.name.is_empty() {
            self = self.name("download");
        }
        self
    }
    /// Whether HTTP responses use the inline disposition.
    pub fn is_inline(&self) -> bool {
        self.disposition == "inline"
    }
    /// Whether HTTP responses use the attachment disposition.
    pub fn is_download(&self) -> bool {
        self.disposition == "attachment"
    }
    /// Add response headers. PDF content type and disposition are always set by the package.
    pub fn headers(mut self, headers: http::HeaderMap) -> Self {
        self.headers.extend(headers);
        self
    }
    /// Select a standard paper format. An explicit paper size takes precedence.
    pub fn format(mut self, format: Format) -> Self {
        self.document.options.format = Some(format);
        self
    }
    /// Set custom paper dimensions, validated when preparing the render request.
    pub fn paper_size(mut self, width: f64, height: f64, unit: Unit) -> Self {
        self.document.options.paper_size = Some(PaperSize {
            width,
            height,
            unit,
        });
        self
    }
    /// Set page margins in clockwise order, validated when preparing the request.
    pub fn margins(mut self, top: f64, right: f64, bottom: f64, left: f64, unit: Unit) -> Self {
        self.document.options.margins = Some(Margins {
            top,
            right,
            bottom,
            left,
            unit,
        });
        self
    }
    /// Set the page orientation.
    pub fn orientation(mut self, orientation: Orientation) -> Self {
        self.document.options.orientation = orientation;
        self
    }
    /// Use landscape orientation.
    pub fn landscape(self) -> Self {
        self.orientation(Orientation::Landscape)
    }
    /// Use portrait orientation, the default.
    pub fn portrait(self) -> Self {
        self.orientation(Orientation::Portrait)
    }
    /// Set a rendering scale from 0.1 through 2.0, validated at request preparation.
    pub fn scale(mut self, scale: f64) -> Self {
        self.document.options.scale = Some(scale);
        self
    }
    /// Select one-based pages, for example `1,3-5`. Validated at request preparation.
    pub fn page_ranges(mut self, ranges: impl Into<String>) -> Self {
        self.document.options.page_ranges = Some(ranges.into());
        self
    }
    /// Request a tagged PDF from a supporting renderer.
    pub fn tagged(mut self) -> Self {
        self.document.options.tagged = true;
        self
    }
    /// Request a document outline from a supporting renderer.
    pub fn document_outline(mut self) -> Self {
        self.document.options.document_outline = true;
        self
    }
    /// Wait up to 30 seconds for `window.pdfReady === true`.
    pub fn wait_until_ready(self) -> Self {
        self.wait_for("window.pdfReady === true", Duration::from_secs(30))
    }
    /// Wait for a JavaScript expression on a supporting renderer.
    pub fn wait_for(mut self, expression: impl Into<String>, timeout: Duration) -> Self {
        self.document.options.readiness = Some(Readiness {
            expression: expression.into(),
            timeout_ms: timeout.as_millis().try_into().unwrap_or(u64::MAX),
        });
        self
    }
    /// Apply document metadata after rendering.
    pub fn meta(mut self, metadata: PdfMetadata) -> Self {
        self.document.metadata = Some(metadata);
        self
    }
    /// Encrypt after metadata and post-processors have been applied.
    pub fn encrypt(mut self, encryption: PdfEncryption) -> Self {
        self.document.encryption = Some(encryption);
        self
    }
    /// Replace the encryption implementation for this document.
    pub fn encrypter(mut self, encrypter: impl PdfEncrypter + 'static) -> Self {
        self.encrypter = Arc::new(encrypter);
        self
    }
    /// Append a post-processor, executed in registration order before encryption.
    pub fn post_process(mut self, processor: impl PdfPostProcessor + 'static) -> Self {
        self.processors.push(Arc::new(processor));
        self
    }
    /// Customize serializable Puppeteer options on a supporting renderer.
    pub fn browser_options(mut self, customize: impl FnOnce(&mut BTreeMap<String, Value>)) -> Self {
        customize(&mut self.document.options.browser_options);
        self
    }
    /// Apply configuration only when the condition is true.
    pub fn when(self, condition: bool, apply: impl FnOnce(Self) -> Self) -> Self {
        if condition { apply(self) } else { self }
    }
    /// Apply configuration only when the condition is false.
    pub fn unless(self, condition: bool, apply: impl FnOnce(Self) -> Self) -> Self {
        self.when(!condition, apply)
    }
    /// Select a cache repository without enabling caching.
    pub fn cache_store(mut self, cache: DefaultPdfCache) -> Self {
        self.cache = Some(cache);
        self
    }
    /// Enable caching using the configured lifetime, one day by default.
    pub fn cache(mut self) -> Self {
        self.cache_enabled = Some(true);
        self
    }
    /// Enable caching for a finite lifetime. A zero lifetime regenerates each time.
    pub fn cache_for(mut self, ttl: Duration) -> Self {
        self.cache_enabled = Some(true);
        self.cache_ttl = Some(ttl);
        self
    }
    /// Cache until a system-time deadline, relative to Laravel's application clock
    /// (or the system clock outside an application).
    /// A past deadline regenerates each time.
    pub fn cache_until(self, deadline: std::time::SystemTime) -> Self {
        let now = if laravel::context::Context::current().is_some() {
            let Ok(now) = std::time::SystemTime::try_from(laravel::now().timestamp()) else {
                return self.cache_for(Duration::ZERO);
            };
            now
        } else {
            std::time::SystemTime::now()
        };
        self.cache_for(deadline.duration_since(now).unwrap_or_default())
    }
    /// Cache until a native timestamp, relative to Laravel's application clock
    /// (or the system clock outside an application).
    /// A past or unrepresentable deadline regenerates each time.
    pub fn cache_until_timestamp(self, deadline: laravel::time::Timestamp) -> Self {
        match std::time::SystemTime::try_from(deadline) {
            Ok(deadline) => self.cache_until(deadline),
            Err(_) => self.cache_for(Duration::ZERO),
        }
    }
    /// Enable caching with a key that replaces the automatic content fingerprint.
    pub fn cache_key(mut self, key: impl Into<String>) -> Self {
        self.cache_enabled = Some(true);
        self.cache_key = Some(key.into());
        self
    }
    /// Disable caching, including automatic caching configured by the application.
    pub fn dont_cache(mut self) -> Self {
        self.cache_enabled = Some(false);
        self
    }
    /// Select the framework disk used by saves and queued generation.
    pub fn disk(mut self, name: impl Into<String>) -> Self {
        self.disk_name = Some(name.into());
        self
    }
    /// Record output operations without invoking renderers, disks, or queues.
    pub fn fake(mut self, fake: &testing::PdfFake) -> Self {
        self.recorder = Some(fake.clone());
        self
    }
    fn render_view(view: Option<&View>, html: Option<&str>) -> Result<Option<String>> {
        match view {
            Some(view) => Ok(Some(
                laravel::view::view(&view.name, view.data.clone())
                    .render()?
                    .into_string(),
            )),
            None => Ok(html.map(str::to_owned)),
        }
    }
    /// Resolve templates and validate formatting before invoking a renderer.
    pub fn request(&self) -> Result<RenderRequest> {
        self.document.options.validate()?;
        Ok(RenderRequest {
            html: Self::render_view(self.document.view.as_ref(), Some(&self.document.html))?
                .filter(|html| !html.is_empty())
                .unwrap_or_else(|| "&nbsp".into()),
            header_html: Self::render_view(
                self.document.header_view.as_ref(),
                self.document.header_html.as_deref(),
            )?,
            footer_html: Self::render_view(
                self.document.footer_view.as_ref(),
                self.document.footer_html.as_deref(),
            )?,
            options: self.document.options.clone(),
        })
    }
    /// Check resolved body, header, and footer HTML for a substring.
    pub fn contains(&self, text: &str) -> Result<bool> {
        let request = self.request()?;
        Ok(
            [Some(request.html), request.header_html, request.footer_html]
                .into_iter()
                .flatten()
                .any(|html| html.contains(text)),
        )
    }
}

/// Use `PdfFactory::builder` when an application sets defaults.
pub fn pdf(driver: impl PdfDriver + 'static) -> PdfBuilder {
    PdfBuilder::new(driver)
}

impl std::fmt::Debug for DefaultPdfCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DefaultPdfCache")
            .field("prefix", &self.prefix)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::FakeDriver;

    #[test]
    fn cache_deadlines_use_the_system_clock_outside_an_application() {
        let lifetime = Duration::from_secs(60);
        let deadline = std::time::SystemTime::now() + lifetime;
        let timestamp = laravel::time::Timestamp::try_from(deadline).unwrap();
        for builder in [
            PdfBuilder::new(FakeDriver).cache_until(deadline),
            PdfBuilder::new(FakeDriver).cache_until_timestamp(timestamp),
        ] {
            let ttl = builder.cache_ttl.unwrap();
            assert!(ttl > Duration::ZERO && ttl <= lifetime);
        }
        for builder in [
            PdfBuilder::new(FakeDriver).cache_until(std::time::SystemTime::UNIX_EPOCH),
            PdfBuilder::new(FakeDriver).cache_until_timestamp(laravel::time::Timestamp::UNIX_EPOCH),
        ] {
            assert_eq!(builder.cache_ttl, Some(Duration::ZERO));
        }
    }
}
