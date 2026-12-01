//! Public PDF workflows through framework views, responses, disks, queues, and mail.

use base64::{Engine, engine::general_purpose::STANDARD};
use http_body_util::BodyExt;
use laravel::{
    Application,
    config::Env,
    container::Inject,
    testing::{MakesConsoleRequests, MakesHttpRequests, RunsJobs},
};
use serde_json::json;
use spatie_pdf::{
    drivers::PdfDriver,
    testing::{FakeDriver, PdfFake, dummy_pdf},
    *,
};
use std::{
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

#[derive(Clone)]
struct CountingDriver(Arc<AtomicUsize>);
impl PdfDriver for CountingDriver {
    fn generate_pdf(&self, _: &RenderRequest) -> Result<Vec<u8>> {
        self.0.fetch_add(1, Ordering::SeqCst);
        dummy_pdf()
    }
    fn cache_identity(&self) -> String {
        "counting".into()
    }
}

fn application(root: &std::path::Path, factory: PdfFactory) -> Application {
    Application::configure()
        .replace_env(Env::from_iter([("APP_BASE_PATH", root.to_str().unwrap())]))
        .with_config(|config, _| {
            config.queue.default = "sync".into();
        })
        .with_providers(move |providers| {
            providers.add(service_provider(factory));
        })
        .with_routing(|routing, _| {
            routing.routes(|route| {
                route.get("/invoice", |factory: Inject<PdfFactory>| async move {
                    factory
                        .view("invoice", json!({"total":391,"company":"A & B"}))
                        .name("résumé\".PDF")
                        .download()
                        .to_response()
                        .await
                        .map_err(laravel::Error::from)
                });
            });
        })
        .create()
}

#[tokio::test]
async fn real_views_render_layouts_headers_escaping_and_report_missing_templates() -> Result<()> {
    let root = tempfile::tempdir()?;
    std::fs::create_dir_all(root.path().join("resources/views"))?;
    for (name, template) in [
        ("layout", "<main>{% block body %}{% endblock %}</main>"),
        (
            "invoice",
            "{% extends 'layout' %}{% block body %}{{ company }}: {{ total * 2 }}{% endblock %}",
        ),
        ("header", "<header>{{ title }}</header>"),
    ] {
        std::fs::write(
            root.path().join(format!("resources/views/{name}.html")),
            template,
        )?;
    }
    let factory = PdfFactory::new(PdfBuilder::new(FakeDriver).format(Format::A3));
    let app = application(root.path(), factory.clone());
    app.scope(async || {
        let pdf = factory
            .view("invoice", json!({"company":"A & B","total":391}))
            .header_view("header", json!({"title":"Invoice"}))
            .footer_html("footer")
            .when(true, PdfBuilder::landscape);
        let request = pdf.request()?;
        assert_eq!(request.html, "<main>A &amp; B: 782</main>");
        assert_eq!(
            request.header_html.as_deref(),
            Some("<header>Invoice</header>")
        );
        assert_eq!(request.footer_html.as_deref(), Some("footer"));
        assert_eq!(request.options.orientation, Orientation::Landscape);
        assert_eq!(
            factory.builder().document.options.orientation,
            Orientation::Portrait
        );
        assert!(factory.view("absent", json!({})).request().is_err());
        assert_eq!(pdf.html("replacement").request()?.html, "replacement");
        Ok(())
    })
    .await
}

#[tokio::test]
async fn real_router_serves_binary_pdf_downloads_and_rejects_header_injection() -> Result<()> {
    let root = tempfile::tempdir()?;
    std::fs::create_dir_all(root.path().join("resources/views"))?;
    std::fs::write(
        root.path().join("resources/views/invoice.html"),
        "{{ total }}",
    )?;
    let app = application(root.path(), PdfFactory::new(PdfBuilder::new(FakeDriver)));
    app.get("/invoice")
        .await
        .assert_ok()
        .assert_header("content-type", "application/pdf")
        .assert_header(
            "content-disposition",
            "attachment; filename=\"r_sum__.PDF\"; filename*=UTF-8''r%C3%A9sum%C3%A9%22.PDF",
        );
    let response = PdfBuilder::new(FakeDriver).to_response().await?;
    let bytes = response
        .into_http()
        .into_body()
        .collect()
        .await
        .unwrap()
        .to_bytes();
    assert_eq!(lopdf::Document::load_mem(&bytes)?.get_pages().len(), 1);
    assert!(
        PdfBuilder::new(FakeDriver)
            .name("bad\r\nX-Injected: true")
            .to_response()
            .await
            .is_err()
    );
    let encoded = PdfBuilder::new(FakeDriver).base64().await?;
    assert_eq!(
        lopdf::Document::load_mem(&STANDARD.decode(encoded).unwrap())?
            .get_pages()
            .len(),
        1
    );
    Ok(())
}

#[tokio::test]
async fn framework_storage_writes_encrypted_pdfs_and_rejects_traversal() -> Result<()> {
    let root = tempfile::tempdir()?;
    let app = application(root.path(), PdfFactory::new(PdfBuilder::new(FakeDriver)));
    app.scope(async || {
        let builder = PdfBuilder::new(FakeDriver)
            .disk("local")
            .encrypt(PdfEncryption {
                user_password: "reader".into(),
                owner_password: None,
                permissions: None,
            });
        builder.save("reports/invoice.pdf").await?;
        let disk = laravel::storage::disk("local")?;
        let bytes = disk.get("reports/invoice.pdf").await?;
        assert_eq!(
            lopdf::Document::load_mem(&decrypt(&bytes, "reader")?)?
                .get_pages()
                .len(),
            1
        );
        assert!(builder.save_on_disk(&disk, "../escape.pdf").await.is_err());
        assert!(
            PdfBuilder::new(FakeDriver)
                .disk("absent")
                .save("x.pdf")
                .await
                .is_err()
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn real_queue_dispatch_and_job_roundtrip_resolve_factory_and_named_disk() -> Result<()> {
    let root = tempfile::tempdir()?;
    let app = application(root.path(), PdfFactory::new(PdfBuilder::new(FakeDriver)));
    app.scope(async || {
        PdfBuilder::new(FakeDriver)
            .html("Total 391")
            .disk("local")
            .save_queued("pdf", "queued.pdf")
            .await?;
        let bytes = laravel::storage::disk("local")?.get("queued.pdf").await?;
        assert_eq!(lopdf::Document::load_mem(&bytes)?.get_pages().len(), 1);
        Ok::<_, Error>(())
    })
    .await?;
    let path = root.path().join("roundtrip.pdf");
    let job = PdfBuilder::new(FakeDriver).queued(path.to_string_lossy())?;
    app.job(job).await.assert_succeeded();
    assert_eq!(lopdf::Document::load(path)?.get_pages().len(), 1);
    let mut wrong = PdfBuilder::new(FakeDriver).queued("must-not-write.pdf")?;
    wrong.driver = "unregistered".into();
    app.job(wrong).await.assert_failed();
    Ok(())
}

#[tokio::test]
async fn framework_cache_reuses_bytes_varies_render_inputs_and_expires() -> Result<()> {
    let root = tempfile::tempdir()?;
    let calls = Arc::new(AtomicUsize::new(0));
    let app = application(root.path(), PdfFactory::new(PdfBuilder::new(FakeDriver)));
    app.scope(async || {
        let builder = PdfBuilder::new(CountingDriver(calls.clone()))
            .html("invoice")
            .cache_store(DefaultPdfCache {
                store: laravel::cache::store("memory")?,
                prefix: "pdf".into(),
            })
            .cache_for(Duration::from_secs(10));
        let _ = builder.to_response().await?;
        let _ = builder
            .clone()
            .name("another")
            .download()
            .to_mail_attachment()
            .await?;
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        builder
            .clone()
            .header_html("changed")
            .generate_pdf_content()
            .await?;
        builder.clone().landscape().generate_pdf_content().await?;
        assert_eq!(calls.load(Ordering::SeqCst), 3);
        app.travel(Duration::from_secs(11));
        builder.generate_pdf_content().await?;
        assert_eq!(calls.load(Ordering::SeqCst), 4);
        let zero = builder.clone().cache_for(Duration::ZERO).cache_key("zero");
        zero.generate_pdf_content().await?;
        zero.generate_pdf_content().await?;
        assert_eq!(calls.load(Ordering::SeqCst), 6);
        laravel::cache::store("memory")?
            .put("pdf:bad", "not-base64!", Duration::from_secs(5))
            .await?;
        assert!(
            builder
                .cache_key("bad")
                .generate_pdf_content()
                .await
                .is_err()
        );
        Ok(())
    })
    .await
}

mod queue_tables {
    laravel::queue::tables!();
}

#[tokio::test]
async fn database_queue_persists_pdf_until_real_worker_handles_and_acknowledges_it() -> Result<()> {
    let root = tempfile::tempdir()?;
    let app = Application::configure()
        .replace_env(Env::from_iter([(
            "APP_BASE_PATH",
            root.path().to_str().unwrap(),
        )]))
        .with_config(|config, _| {
            config.database.default = "sqlite".into();
            let mut connection =
                laravel::config::database::ConnectionConfig::new("sqlite::memory:");
            connection.max_connections = 1;
            config.database.add_connection("sqlite", connection);
            config.queue.default = "database".into();
        })
        .with_providers(|providers| {
            providers.add(service_provider(PdfFactory::new(PdfBuilder::new(
                FakeDriver,
            ))));
        })
        .create();
    app.scope(async || {
        laravel::db::transaction(async |tx| queue_tables::migrate(tx).await).await?;
        PdfBuilder::new(FakeDriver)
            .disk("local")
            .meta(PdfMetadata {
                title: Some("Queued invoice 391".into()),
                ..Default::default()
            })
            .save_queued("invoices", "durable.pdf")
            .await?;
        assert_eq!(laravel::db::table("jobs").count().await?, 1);
        assert!(
            !laravel::storage::disk("local")?
                .exists("durable.pdf")
                .await?
        );
        Ok::<_, Error>(())
    })
    .await?;
    app.command("queue:work database --queue=invoices --stop-when-empty --max-time=15")
        .await
        .assert_successful();
    app.scope(async || {
        assert_eq!(laravel::db::table("jobs").count().await?, 0);
        assert_eq!(laravel::db::table("failed_jobs").count().await?, 0);
        let bytes = laravel::storage::disk("local")?.get("durable.pdf").await?;
        let document = lopdf::Document::load_mem(&bytes)?;
        assert_eq!(document.get_pages().len(), 1);
        let info = document.get_dictionary(document.trailer.get(b"Info")?.as_reference()?)?;
        assert_eq!(info.get(b"Title")?.as_str()?, b"Queued invoice 391");
        Ok(())
    })
    .await
}

#[tokio::test]
async fn real_mail_message_receives_pdf_attachment() -> Result<()> {
    let root = tempfile::tempdir()?;
    let app = application(root.path(), PdfFactory::new(PdfBuilder::new(FakeDriver)));
    app.scope(async || {
        let attachment = PdfBuilder::new(FakeDriver)
            .name("invoice")
            .to_mail_attachment()
            .await?;
        let message = laravel::mail::Message::new()
            .subject("Invoice")
            .html("Attached")
            .attach(attachment);
        let email = laravel::mail::render(message)?;
        assert_eq!(email.attachments().len(), 1);
        let attachment = &email.attachments()[0];
        assert_eq!(attachment.file_name(), "invoice.pdf");
        assert_eq!(attachment.mime_type(), "application/pdf");
        assert_eq!(
            lopdf::Document::load_mem(&attachment.bytes().await?)?
                .get_pages()
                .len(),
            1
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn invalid_options_are_rejected_before_rendering() {
    let calls = Arc::new(AtomicUsize::new(0));
    let builder = PdfBuilder::new(CountingDriver(calls.clone()));
    for scale in [f64::NAN, f64::INFINITY, 0.099, 2.001] {
        assert!(
            builder
                .clone()
                .scale(scale)
                .generate_pdf_content()
                .await
                .is_err()
        );
    }
    for ranges in ["", "0", "3-1", "1-2-3", "-1", "1,", "1--2", "4294967296"] {
        assert!(
            builder
                .clone()
                .page_ranges(ranges)
                .generate_pdf_content()
                .await
                .is_err()
        );
    }
    assert!(
        builder
            .clone()
            .paper_size(-3.0, 5.0, Unit::Inch)
            .generate_pdf_content()
            .await
            .is_err()
    );
    assert!(
        builder
            .margins(1.0, -2.0, 3.0, 4.0, Unit::Millimeter)
            .generate_pdf_content()
            .await
            .is_err()
    );
    assert_eq!(calls.load(Ordering::SeqCst), 0);
}

#[cfg(unix)]
#[tokio::test]
async fn renderer_process_failure_retains_exit_status_without_stderr() {
    let driver = drivers::WeasyPrintDriver {
        binary: "/bin/sh".into(),
        arguments: vec![
            "-c".into(),
            "echo credential-fixture-391 >&2; exit 23".into(),
        ],
        ..Default::default()
    };
    let error = PdfBuilder::new(driver)
        .html("Invoice 391")
        .generate_pdf_content()
        .await
        .unwrap_err();
    assert!(!error.to_string().contains("credential-fixture-391"));
    assert!(matches!(error, Error::Process(status) if status.code() == Some(23)));
}

#[tokio::test]
async fn renderer_panic_returns_a_typed_task_error() {
    struct PanickingDriver;

    impl PdfDriver for PanickingDriver {
        fn generate_pdf(&self, _: &RenderRequest) -> Result<Vec<u8>> {
            panic!("renderer fixture panic");
        }

        fn cache_identity(&self) -> String {
            "panicking-fixture".into()
        }
    }

    assert!(matches!(
        PdfBuilder::new(PanickingDriver).generate_pdf_content().await,
        Err(Error::Task(error)) if error.is_panic()
    ));
}

#[test]
fn valid_page_ranges_and_scale_boundaries_are_preserved() -> Result<()> {
    for scale in [0.1, 2.0] {
        let request = PdfBuilder::new(FakeDriver)
            .scale(scale)
            .page_ranges("1, 3-5, 8-8, 4294967295")
            .request()?;
        assert_eq!(request.options.scale, Some(scale));
        assert_eq!(
            request.options.page_ranges.as_deref(),
            Some("1, 3-5, 8-8, 4294967295")
        );
    }
    Ok(())
}

#[tokio::test]
async fn encryption_roundtrips_passwords_metadata_and_permissions() -> Result<()> {
    let pdf = PdfBuilder::new(FakeDriver)
        .meta(PdfMetadata {
            title: Some("Factuur café (391)".into()),
            author: Some("Spatie".into()),
            ..Default::default()
        })
        .encrypt(PdfEncryption {
            user_password: "reader-391".into(),
            owner_password: Some("owner-927".into()),
            permissions: Some(vec![Permission::Print, Permission::Copy]),
        })
        .generate_pdf_content()
        .await?;
    assert!(decrypt(&pdf, "wrong").is_err());
    for password in ["reader-391", "owner-927"] {
        let bytes = decrypt(&pdf, password)?;
        let document = lopdf::Document::load_mem(&bytes)?;
        assert!(!document.is_encrypted());
        assert_eq!(document.get_pages().len(), 1);
        let info = document.get_dictionary(document.trailer.get(b"Info")?.as_reference()?)?;
        let expected: Vec<u8> = [
            vec![0xfe, 0xff],
            "Factuur café (391)"
                .encode_utf16()
                .flat_map(u16::to_be_bytes)
                .collect(),
        ]
        .concat();
        assert_eq!(info.get(b"Title")?.as_str()?, expected);
    }
    let document = lopdf::Document::load_mem(&pdf)?;
    let encryption = document.get_dictionary(document.trailer.get(b"Encrypt")?.as_reference()?)?;
    assert_eq!(encryption.get(b"R")?.as_i64()?, 6);
    let permissions = encryption.get(b"P")?.as_i64()?;
    assert_ne!(permissions & 4, 0);
    assert_ne!(permissions & 16, 0);
    assert_eq!(permissions & 8, 0);
    Ok(())
}

#[tokio::test]
async fn pdf_fake_records_without_rendering_writing_or_dispatching() -> Result<()> {
    let fake = PdfFake::default();
    let pdf = PdfBuilder::new(FakeDriver)
        .fake(&fake)
        .html("Total 391")
        .disk("absent")
        .name("invoice");
    let root = tempfile::tempdir()?;
    pdf.save(root.path().join("not-written.pdf")).await?;
    let _ = pdf.to_response().await?;
    pdf.save_queued("pdf", "queued.pdf").await?;
    assert!(!root.path().join("not-written.pdf").exists());
    fake.assert_saved(|_, _| true);
    fake.assert_responded_with_pdf(|_| true);
    fake.assert_queued(|_, path| path == "queued.pdf");
    fake.assert_see(&["391"]);
    assert_eq!(fake.records().len(), 3);
    Ok(())
}

#[test]
fn helpers_emit_explicit_html_without_implicit_io() -> Result<()> {
    assert_eq!(
        inlined_image(b"abc", "image/png")?,
        "<img src=\"data:image/png;base64,YWJj\">"
    );
    assert!(inlined_image(b"abc", "image/png\" onerror=\"bad").is_err());
    assert!(PAGE_BREAK.contains("page-break-after"));
    assert!(PAGE_NUMBER.contains("pageNumber"));
    assert!(TOTAL_PAGES.contains("totalPages"));
    Ok(())
}

struct PngDriver;
impl PdfDriver for PngDriver {
    fn generate_pdf(&self, _: &RenderRequest) -> Result<Vec<u8>> {
        dummy_pdf()
    }
    fn generate_png(&self, _: &RenderRequest) -> Result<Vec<u8>> {
        Ok(STANDARD.decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+aQ1cAAAAASUVORK5CYII=").unwrap())
    }
    fn cache_identity(&self) -> String {
        "png-fixture".into()
    }
}

fn png_application() -> Application {
    Application::configure().create()
}

// Adapted from Integration/PdfTest's local and disk PNG saves.
#[laravel::test(app = crate::png_application)]
async fn png_save_selects_image_output_and_rejects_pdf_only_options() -> Result<()> {
    let root = tempfile::tempdir()?;
    let path = root.path().join("invoice.PNG");
    let disk = laravel::storage::fake("local")?;
    let pdf = PdfBuilder::new(PngDriver).html("Invoice 391");
    pdf.save(&path).await?;
    pdf.clone().disk("local").save("invoices/391.png").await?;
    let expected = PngDriver.generate_png(&pdf.request()?)?;
    assert_eq!(std::fs::read(&path)?, expected);
    assert_eq!(disk.get("invoices/391.png").await?, expected);
    for invalid in [
        pdf.clone().cache(),
        pdf.meta(PdfMetadata {
            title: Some("Invoice".into()),
            ..Default::default()
        }),
        PdfBuilder::new(FakeDriver).html("PNG unsupported"),
    ] {
        assert!(matches!(
            invalid.save(&path).await,
            Err(Error::Unsupported(_))
        ));
        assert_eq!(std::fs::read(&path)?, expected);
    }
    Ok(())
}
