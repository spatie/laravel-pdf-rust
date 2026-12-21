//! Contracts adapted from `ConfigurationTest`, `CacheBuilderTest`, `DefaultPdfTest`,
//! `EncryptsPdfTest`, and `QueuedPdfTest` in spatie/laravel-pdf at a89a85ba.

use std::{
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use laravel::{
    Application,
    config::Env,
    container::{self, Inject},
    queue::{self, Job, Queueable, job},
    testing::RunsJobs,
    time::ToSpan,
};
use spatie_pdf::{
    drivers::PdfDriver,
    testing::{FakeDriver, dummy_pdf},
    *,
};

#[derive(Clone)]
struct CountingDriver(Arc<AtomicUsize>);

impl PdfDriver for CountingDriver {
    fn generate_pdf(&self, _: &RenderRequest) -> Result<Vec<u8>> {
        self.0.fetch_add(1, Ordering::SeqCst);
        dummy_pdf()
    }
    fn cache_identity(&self) -> String {
        "configured-counter".into()
    }
}

fn application() -> Application {
    let count = Arc::new(AtomicUsize::new(0));
    let mut factory = PdfFactory::new(
        PdfBuilder::new(FakeDriver)
            .format(Format::A3)
            .job::<CustomPdfJob>(),
    );
    factory.register_driver("counter", CountingDriver(count.clone()));
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs([
            ("LARAVEL_PDF_DRIVER", "counter"),
            ("LARAVEL_PDF_CACHE_AUTOMATIC", "true"),
            ("LARAVEL_PDF_CACHE_STORE", "memory"),
            ("LARAVEL_PDF_CACHE_TTL", "7"),
            ("QUEUE_CONNECTION", "sync"),
        ])
        .with_providers(move |providers| {
            providers.add(service_provider(factory));
        })
        .with_config(|config, _| {
            config.section_mut::<PdfConfig>().cache.prefix = "invoices".into();
        })
        .with_services(move |app| {
            app.instance(count);
        })
        .create()
}

#[laravel::test(app = crate::application)]
async fn provider_selects_registered_driver_and_caches_with_configured_store_prefix_and_ttl(
    app: Application,
) -> Result<()> {
    let factory = container::resolve::<PdfFactory>().await?;
    let calls = container::resolve::<Arc<AtomicUsize>>().await?;
    let pdf = factory.html("Invoice 391");
    assert_eq!(pdf.queued("unused.pdf")?.driver, "configured-counter");
    assert_eq!(pdf.request()?.options.format, Some(Format::A3));
    let first = pdf.generate_pdf_content().await?;
    assert_eq!(pdf.generate_pdf_content().await?, first);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    app.travel(Duration::from_secs(8));
    pdf.generate_pdf_content().await?;
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    pdf.clone().dont_cache().generate_pdf_content().await?;
    assert_eq!(calls.load(Ordering::SeqCst), 3);
    pdf.generate_pdf_content().await?;
    assert_eq!(calls.load(Ordering::SeqCst), 3);
    pdf.clone().cache_key("391").generate_pdf_content().await?;
    assert!(
        laravel::cache::store("memory")?
            .get::<String>("invoices:391")
            .await?
            .is_some()
    );
    // Per-document options must not leak back into the singleton's defaults.
    let changed = pdf.landscape().name("changed").header_html("header");
    assert_eq!(
        changed.request()?.options.orientation,
        Orientation::Landscape
    );
    let fresh = factory.builder();
    assert_eq!(fresh.document.options.orientation, Orientation::Portrait);
    assert!(fresh.document.name.is_empty());
    assert!(fresh.document.header_html.is_none());
    Ok(())
}

#[laravel::test(app = crate::application)]
async fn explicit_cache_lifetime_overrides_config_defaults(app: Application) -> Result<()> {
    let factory = container::resolve::<PdfFactory>().await?;
    let calls = container::resolve::<Arc<AtomicUsize>>().await?;
    let pdf = factory.html("Invoice").cache_for(Duration::from_secs(20));
    pdf.generate_pdf_content().await?;
    app.travel(Duration::from_secs(8));
    pdf.generate_pdf_content().await?;
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    app.travel(Duration::from_secs(13));
    pdf.generate_pdf_content().await?;
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    Ok(())
}

#[laravel::test(app = crate::application)]
async fn cache_deadlines_follow_the_application_clock(app: Application) -> Result<()> {
    app.travel_to(
        "2001-02-03T04:05:06Z"
            .parse::<laravel::time::Timestamp>()
            .unwrap(),
    );
    let factory = container::resolve::<PdfFactory>().await?;
    let calls = container::resolve::<Arc<AtomicUsize>>().await?;
    let deadline = laravel::now().timestamp() + Duration::from_secs(20);
    let native = factory
        .html("Native deadline")
        .cache_until_timestamp(deadline);
    let system = factory
        .html("System deadline")
        .cache_until(std::time::SystemTime::UNIX_EPOCH + Duration::from_secs(981_173_126));
    for pdf in [&native, &system] {
        pdf.generate_pdf_content().await?;
        pdf.generate_pdf_content().await?;
    }
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    app.travel(Duration::from_secs(19));
    native.generate_pdf_content().await?;
    system.generate_pdf_content().await?;
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    app.travel(Duration::from_secs(2));
    native.generate_pdf_content().await?;
    system.generate_pdf_content().await?;
    assert_eq!(calls.load(Ordering::SeqCst), 4);
    let expired = factory
        .html("Expired deadline")
        .cache_until_timestamp(deadline);
    expired.generate_pdf_content().await?;
    expired.generate_pdf_content().await?;
    assert_eq!(calls.load(Ordering::SeqCst), 6);
    Ok(())
}

#[laravel::test(app = crate::application)]
async fn zero_cache_lifetime_and_past_deadlines_bypass_cached_entries(
    app: Application,
) -> Result<()> {
    app.travel_to(
        "2001-02-03T04:05:06Z"
            .parse::<laravel::time::Timestamp>()
            .unwrap(),
    );
    let factory = container::resolve::<PdfFactory>().await?;
    let calls = container::resolve::<Arc<AtomicUsize>>().await?;
    let cached = factory.html("Invoice").cache_for(Duration::from_secs(60));
    cached.generate_pdf_content().await?;
    cached.generate_pdf_content().await?;
    assert_eq!(calls.load(Ordering::SeqCst), 1);

    factory
        .html("Invoice")
        .cache_for(Duration::ZERO)
        .generate_pdf_content()
        .await?;
    assert_eq!(calls.load(Ordering::SeqCst), 2);

    let past = laravel::now().timestamp() - Duration::from_secs(1);
    factory
        .html("Invoice")
        .cache_until_timestamp(past)
        .generate_pdf_content()
        .await?;
    assert_eq!(calls.load(Ordering::SeqCst), 3);

    factory
        .html("Invoice")
        .cache_until(std::time::SystemTime::UNIX_EPOCH)
        .generate_pdf_content()
        .await?;
    assert_eq!(calls.load(Ordering::SeqCst), 4);

    factory
        .html("Keyed")
        .cache_key("invoice-1")
        .cache_for(Duration::from_secs(60))
        .generate_pdf_content()
        .await?;
    assert_eq!(calls.load(Ordering::SeqCst), 5);
    let store = laravel::cache::store("memory")?;
    let original = store.get::<String>("invoices:invoice-1").await?;
    assert!(original.is_some());

    factory
        .html("Keyed")
        .cache_key("invoice-1")
        .cache_for(Duration::ZERO)
        .generate_pdf_content()
        .await?;
    assert_eq!(calls.load(Ordering::SeqCst), 6);
    assert_eq!(store.get::<String>("invoices:invoice-1").await?, original);

    factory
        .html("Invoice")
        .cache_until_timestamp(laravel::now().timestamp())
        .generate_pdf_content()
        .await?;
    assert_eq!(calls.load(Ordering::SeqCst), 7);
    cached.generate_pdf_content().await?;
    assert_eq!(calls.load(Ordering::SeqCst), 7);
    Ok(())
}

#[tokio::test]
async fn zero_default_ttl_bypasses_store_until_positive_override() -> Result<()> {
    let app = Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_providers(|providers| {
            providers.add(service_provider(PdfFactory::new(PdfBuilder::new(
                FakeDriver,
            ))));
        })
        .with_config(|config, _| {
            let cache = &mut config.section_mut::<PdfConfig>().cache;
            cache.automatic = true;
            cache.ttl = Duration::ZERO;
            cache.store = Some("unavailable".into());
        })
        .create();
    app.scope(async || {
        let factory = container::resolve::<PdfFactory>().await?;
        let pdf = factory.html("Invoice");
        let bytes = pdf.generate_pdf_content().await?;
        assert_eq!(lopdf::Document::load_mem(&bytes)?.get_pages().len(), 1);
        assert_eq!(pdf.generate_pdf_content().await?, bytes);
        assert!(
            pdf.cache_for(Duration::from_secs(60))
                .generate_pdf_content()
                .await
                .is_err()
        );
        Ok(())
    })
    .await
}

#[derive(Clone, Queueable)]
struct CustomPdfJob {
    pdf: GeneratePdfJob,
}

impl From<GeneratePdfJob> for CustomPdfJob {
    fn from(pdf: GeneratePdfJob) -> Self {
        Self { pdf }
    }
}

#[job(name = "tests.pdf.custom", queue = "custom-pdfs", tries = 4, timeout = 2.minutes())]
impl CustomPdfJob {
    async fn handle(self, factory: Inject<PdfFactory>) -> laravel::Result<()> {
        self.pdf.run(&factory).await?;
        laravel::storage::disk("local")?
            .put("custom-handled", self.pdf.path)
            .await?;
        Ok(())
    }
}

#[laravel::test(app = crate::application)]
async fn configured_custom_job_retains_native_options_connection_and_payload_and_executes(
    app: Application,
) -> Result<()> {
    let disk = laravel::storage::fake("local")?;
    let fake = queue::fake();
    let factory = container::resolve::<PdfFactory>().await?;
    factory
        .html("Invoice 391")
        .disk("local")
        .on_connection("database")
        .enqueue("invoice.pdf")
        .await?;
    fake.assert_not_pushed::<GeneratePdfJob>()
        .assert_pushed_where::<CustomPdfJob>(|job| {
            job.connection() == "database"
                && job.queue() == "custom-pdfs"
                && job.pdf.request.html == "Invoice 391"
                && job.pdf.disk.as_deref() == Some("local")
        });
    assert_eq!(CustomPdfJob::options().tries, Some(4));
    assert_eq!(CustomPdfJob::options().timeout, Some(2.minutes().into()));
    disk.assert_missing("invoice.pdf").await;
    let custom = fake.pushed::<CustomPdfJob>()[0].job().clone();
    app.job(custom).await.assert_succeeded();
    assert_eq!(
        lopdf::Document::load_mem(&disk.get("invoice.pdf").await?)?
            .get_pages()
            .len(),
        1
    );
    assert_eq!(disk.get("custom-handled").await?, "invoice.pdf");
    factory
        .html("Other")
        .disk("local")
        .save_queued("urgent", "other.pdf")
        .await?;
    fake.assert_pushed_where::<CustomPdfJob>(|job| {
        job.queue() == "urgent" && job.connection() == "sync"
    });
    Ok(())
}

#[tokio::test]
async fn application_config_and_container_bindings_override_provider_defaults() -> Result<()> {
    let app = Application::configure()
        .replace_env(Env::from_iter([("LARAVEL_PDF_DRIVER", "not-a-driver")]))
        .with_providers(|providers| {
            providers.add(service_provider(PdfFactory::new(PdfBuilder::new(
                FakeDriver,
            ))));
        })
        .with_config(|config, _| {
            config.section_mut::<PdfConfig>().driver = None;
        })
        .create();
    app.scope(async || {
        let factory = container::resolve::<PdfFactory>().await?;
        assert_eq!(factory.builder().queued("unused.pdf")?.driver, "fake-v1");
        assert!(factory.driver("not-a-driver").is_err());
        Ok::<_, Error>(())
    })
    .await?;
    let app = Application::configure()
        .replace_env(Env::from_iter([("LARAVEL_PDF_DRIVER", "not-a-driver")]))
        .with_providers(|providers| {
            providers.add(service_provider(PdfFactory::new(PdfBuilder::new(
                FakeDriver,
            ))));
        })
        .with_services(|app| {
            app.instance(PdfFactory::new(PdfBuilder::new(FakeDriver).landscape()));
        })
        .create();
    app.scope(async || {
        let factory = container::resolve::<PdfFactory>().await?;
        assert_eq!(
            factory.builder().request()?.options.orientation,
            Orientation::Landscape
        );
        Ok(())
    })
    .await
}

#[test]
fn environment_parses_driver_options_and_reports_invalid_values_without_process_mutation() {
    let env = Env::from_iter([
        ("LARAVEL_PDF_DRIVER", "chrome"),
        ("LARAVEL_PDF_CHROME_BINARY", "/custom/chrome"),
        ("LARAVEL_PDF_CHROME_NO_SANDBOX", "true"),
        ("LARAVEL_PDF_CHROME_STARTUP_TIMEOUT", "19"),
        ("LARAVEL_PDF_CHROME_OPERATION_TIMEOUT", "2391"),
        ("LARAVEL_PDF_NODE_BINARY", "/custom/node"),
        ("LARAVEL_PDF_WRITE_OPTIONS_TO_FILE", "false"),
        ("LARAVEL_PDF_DOMPDF_REMOTE_ENABLED", "true"),
        ("LARAVEL_PDF_DOMPDF_FONT_CACHE", "/fonts/cache"),
        ("GOTENBERG_URL", "https://pdf.example.test"),
        ("CLOUDFLARE_API_TOKEN", "secret-fixture"),
    ]);
    let config = PdfConfig::from_env(&env);
    assert!(env.validate().is_ok());
    assert_eq!(config.chrome.binary.to_str(), Some("/custom/chrome"));
    assert!(config.chrome.no_sandbox);
    assert_eq!(config.chrome.startup_timeout, Duration::from_secs(19));
    assert_eq!(config.chrome.operation_timeout, Duration::from_millis(2391));
    assert_eq!(
        config.php.browsershot.node_binary.as_deref(),
        Some(std::path::Path::new("/custom/node"))
    );
    assert!(!config.php.browsershot.write_options_to_file);
    assert!(config.php.dompdf.is_remote_enabled);
    assert_eq!(
        config.php.dompdf.font_cache.as_deref(),
        Some(std::path::Path::new("/fonts/cache"))
    );
    assert_eq!(config.gotenberg.url, "https://pdf.example.test");
    assert!(!format!("{config:?}").contains("secret-fixture"));
    for (key, value) in [
        ("LARAVEL_PDF_CACHE_TTL", "-1"),
        ("LARAVEL_PDF_CHROME_NO_SANDBOX", "maybe"),
    ] {
        let env = Env::from_iter([(key, value)]);
        let _ = PdfConfig::from_env(&env);
        assert!(env.validate().is_err());
    }
}

struct CustomEncrypter;
impl PdfEncrypter for CustomEncrypter {
    fn encrypt(&self, pdf: &[u8], _: &PdfEncryption) -> Result<Vec<u8>> {
        Ok(pdf.to_vec())
    }
    fn decrypt(&self, _: &[u8], password: &str) -> Result<Vec<u8>> {
        Ok(format!("custom:{password}").into_bytes())
    }
    fn cache_identity(&self) -> String {
        "custom-encrypter".into()
    }
}

#[test]
fn factory_decryption_uses_the_configured_encrypter_for_bytes_and_files() -> Result<()> {
    let factory = PdfFactory::new(PdfBuilder::new(FakeDriver).encrypter(CustomEncrypter));
    assert_eq!(factory.decrypt(b"encrypted", "reader")?, b"custom:reader");
    let file = tempfile::NamedTempFile::new()?;
    std::fs::write(file.path(), b"encrypted")?;
    assert_eq!(factory.decrypt_file(file.path(), "owner")?, b"custom:owner");
    Ok(())
}

#[test]
fn provider_and_standalone_renderers_share_timeout_defaults() {
    let config = PdfConfig::from_env(&Env::default());
    assert_eq!(config.chrome.operation_timeout, Duration::from_secs(30));
    assert_eq!(config.weasyprint.timeout, Duration::from_secs(30));
    assert_eq!(
        config.chrome.operation_timeout,
        drivers::ChromeConfig::default().operation_timeout
    );
    assert_eq!(
        config.weasyprint.timeout,
        drivers::WeasyPrintDriver::default().timeout
    );
}

#[test]
fn debug_output_omits_renderer_credentials() -> Result<()> {
    let secret = "credential-fixture-391";
    let cloudflare = drivers::CloudflareDriver::new("account", secret)?;
    let gotenberg = drivers::GotenbergDriver::new(format!("https://user:{secret}@example.test"))
        .basic_auth("user", secret);
    let mut chrome = drivers::ChromeConfig::default();
    chrome.environment.insert("TOKEN".into(), secret.into());
    chrome.flags.push(format!("--proxy-server={secret}"));
    let mut php = drivers::PhpBridgeDriver::new(drivers::PhpEngine::Lambda, "vendor/autoload.php");
    php.config = serde_json::json!({"token": secret});
    let config = PdfConfig::from_env(&Env::from_iter([
        ("CLOUDFLARE_API_TOKEN", secret),
        ("GOTENBERG_PASSWORD", secret),
    ]));
    let debug = format!(
        "{cloudflare:?} {gotenberg:?} {chrome:?} {php:?} {:?} {:?}",
        config.cloudflare, config.gotenberg
    );
    assert!(!debug.contains(secret), "credentials leaked through Debug");
    Ok(())
}
