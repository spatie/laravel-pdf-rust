//! Opt-in tests that render documents with installed engines and inspect their output.

use spatie_pdf::{
    drivers::{ChromeConfig, ChromeDriver, PhpBridgeDriver, PhpEngine, WeasyPrintDriver},
    *,
};
use std::{path::PathBuf, time::Duration};

fn chrome() -> ChromeDriver {
    ChromeDriver::trusted_network(ChromeConfig {
        binary: std::env::var_os("CHROME_PATH")
            .map(PathBuf::from)
            .unwrap_or_else(|| "chromium".into()),
        no_sandbox: std::env::var_os("PDF_CHROME_NO_SANDBOX").is_some(),
        ..Default::default()
    })
}
fn text(bytes: &[u8]) -> String {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("test.pdf");
    std::fs::write(&path, bytes).unwrap();
    let result = std::process::Command::new("pdftotext")
        .arg(path)
        .arg("-")
        .output()
        .unwrap();
    assert!(result.status.success());
    String::from_utf8(result.stdout).unwrap()
}

#[tokio::test]
#[ignore = "requires Chromium and pdftotext"]
async fn real_framework_view_http_storage_and_queue_render_invoice_content() -> Result<()> {
    use http_body_util::BodyExt;
    use laravel::{
        Application,
        config::Env,
        container::Inject,
        testing::{MakesHttpRequests, RunsJobs},
    };
    use serde_json::json;

    let root = tempfile::tempdir()?;
    let views = root.path().join("resources/views");
    std::fs::create_dir_all(&views)?;
    std::fs::write(
        views.join("layout.html"),
        "<html><body>{% block body %}{% endblock %}</body></html>",
    )?;
    std::fs::write(
        views.join("invoice.html"),
        "{% extends 'layout' %}{% block body %}<h1>Invoice {{ number }}</h1><p>{{ company }} owes {{ total * 2 }}</p>{% endblock %}",
    )?;
    let app = Application::configure()
        .replace_env(Env::from_iter([(
            "APP_BASE_PATH",
            root.path().to_str().unwrap(),
        )]))
        .with_config(|config, _| {
            config.queue.default = "sync".into();
            let pdf = config.section_mut::<PdfConfig>();
            pdf.driver = Some("chrome".into());
            pdf.chrome = chrome().config;
        })
        .with_providers(|providers| {
            providers.add(service_provider(PdfFactory::new(PdfBuilder::new(
                testing::FakeDriver,
            ))));
        })
        .with_routing(|routing, _| {
            routing.routes(|route| {
                route.get("/invoice", |pdf: Inject<PdfFactory>| async move {
                    pdf.view(
                        "invoice",
                        json!({"number":391,"company":"A & B","total":127}),
                    )
                    .name("invoice-391")
                    .download()
                    .to_response()
                    .await
                    .map_err(laravel::Error::from)
                });
            });
        })
        .create();
    app.get("/invoice")
        .await
        .assert_ok()
        .assert_header("content-type", "application/pdf")
        .assert_see("%PDF-");
    let job = app
        .scope(async || {
            let pdf = PdfBuilder::new(chrome()).view(
                "invoice",
                json!({"number":391,"company":"A & B","total":127}),
            );
            let response = pdf.to_response().await?;
            let bytes = response
                .into_http()
                .into_body()
                .collect()
                .await
                .unwrap()
                .to_bytes();
            assert!(text(&bytes).contains("A & B owes 254"));
            assert!(!text(&bytes).contains("{{"));
            pdf.clone().disk("local").save("direct.pdf").await?;
            pdf.clone()
                .disk("local")
                .save_queued("pdfs", "sync.pdf")
                .await?;
            let disk = laravel::storage::disk("local")?;
            for path in ["direct.pdf", "sync.pdf"] {
                let bytes = disk.get(path).await?;
                assert_eq!(lopdf::Document::load_mem(&bytes)?.get_pages().len(), 1);
                let rendered = text(&bytes);
                assert!(rendered.contains("Invoice 391"));
                assert!(rendered.contains("A & B owes 254"));
            }
            pdf.disk("local").queued("restored.pdf")
        })
        .await?;
    app.job(job).await.assert_succeeded();
    app.scope(async || {
        let bytes = laravel::storage::disk("local")?.get("restored.pdf").await?;
        assert!(text(&bytes).contains("A & B owes 254"));
        Ok(())
    })
    .await
}

fn png_application() -> laravel::Application {
    laravel::Application::configure()
        .with_providers(|providers| {
            providers.add(service_provider(PdfFactory::new(PdfBuilder::new(chrome()))));
        })
        .create()
}

// Adapted from Integration/PdfTest's local and disk PNG save contracts.
#[laravel::test(app = crate::png_application)]
#[ignore = "requires Chromium"]
async fn real_framework_saves_png_to_local_path_and_disk(app: laravel::Application) -> Result<()> {
    use laravel::testing::RunsJobs;

    let directory = tempfile::tempdir()?;
    let local = directory.path().join("invoice.PNG");
    let disk = laravel::storage::fake("local")?;
    let pdf = PdfBuilder::new(chrome()).html("<h1>Invoice 391</h1>");
    pdf.save(&local).await?;
    pdf.clone().disk("local").save("invoice.png").await?;
    let job = pdf.disk("local").queued("queued.png")?;
    app.job(job).await.assert_succeeded();
    for bytes in [
        std::fs::read(local)?,
        disk.get("invoice.png").await?.to_vec(),
        disk.get("queued.png").await?.to_vec(),
    ] {
        assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
        assert!(u32::from_be_bytes(bytes[16..20].try_into().unwrap()) > 0);
        assert!(u32::from_be_bytes(bytes[20..24].try_into().unwrap()) > 0);
    }
    Ok(())
}

#[tokio::test]
#[ignore = "requires Chromium and pdftotext"]
async fn native_chrome_executes_javascript_waits_and_renders_paginated_headers() -> Result<()> {
    let bytes = PdfBuilder::new(chrome()).html(format!("<html><body><h1>First invoice</h1><a href='https://example.com/invoice/391'>Invoice link</a>{PAGE_BREAK}<h1>Second invoice</h1><div id='async'></div><script>setTimeout(() => {{ document.getElementById('async').textContent = 'ASYNC READY 391'; window.pdfReady = true; }}, 150)</script></body></html>"))
        .header_html("<div style='font-size:12px'>Spatie header</div>")
        .footer_html(format!("<div style='font-size:12px'>Page {PAGE_NUMBER} of {TOTAL_PAGES}</div>"))
        .margins(20.0, 11.0, 22.0, 13.0, Unit::Millimeter).format(Format::A4).landscape().tagged().document_outline().wait_until_ready().generate_pdf_content().await?;
    let document = lopdf::Document::load_mem(&bytes)?;
    assert_eq!(document.get_pages().len(), 2);
    let output = text(&bytes);
    for expected in [
        "First invoice",
        "Second invoice",
        "ASYNC READY 391",
        "Spatie header",
        "Page 1 of 2",
        "Page 2 of 2",
    ] {
        assert!(output.contains(expected), "missing {expected}: {output}");
    }
    let catalog = document.catalog()?;
    assert!(catalog.has(b"StructTreeRoot"));
    assert!(catalog.has(b"Outlines"));
    let page = document.get_dictionary(*document.get_pages().values().next().unwrap())?;
    let media = page.get(b"MediaBox")?.as_array()?;
    assert!(media[2].as_float()? > media[3].as_float()?);
    let encrypted = DefaultPdfEncrypter.encrypt(
        &bytes,
        &PdfEncryption {
            user_password: "document-reader".into(),
            owner_password: Some("document-owner".into()),
            permissions: Some(vec![Permission::Print]),
        },
    )?;
    let plain = decrypt(&encrypted, "document-reader")?;
    assert_eq!(text(&plain), output);
    let document = lopdf::Document::load_mem(&plain)?;
    assert!(document.catalog()?.has(b"StructTreeRoot"));
    assert!(document.catalog()?.has(b"Outlines"));
    let page = document.get_dictionary(*document.get_pages().values().next().unwrap())?;
    assert!(page.has(b"Annots"));
    Ok(())
}

#[tokio::test]
#[ignore = "requires Chromium"]
async fn readiness_timeout_is_an_error_and_page_ranges_select_pages() -> Result<()> {
    assert!(matches!(
        PdfBuilder::new(chrome())
            .html("<h1>Never ready</h1>")
            .wait_for("false", Duration::from_millis(120))
            .generate_pdf_content()
            .await,
        Err(Error::Timeout)
    ));
    let bytes = PdfBuilder::new(chrome())
        .html(format!("one{PAGE_BREAK}two{PAGE_BREAK}three"))
        .paper_size(100.0, 180.0, Unit::Millimeter)
        .page_ranges("2-3")
        .scale(0.7)
        .generate_pdf_content()
        .await?;
    assert_eq!(lopdf::Document::load_mem(&bytes)?.get_pages().len(), 2);
    let output = text(&bytes);
    assert!(!output.contains("one"));
    assert!(output.contains("two"));
    assert!(output.contains("three"));
    Ok(())
}

#[tokio::test]
#[ignore = "requires WeasyPrint and pdftotext"]
async fn weasyprint_renders_headers_footers_and_custom_paper() -> Result<()> {
    let bytes = PdfBuilder::new(WeasyPrintDriver::default())
        .html(format!("<h1>First</h1>{PAGE_BREAK}<h1>Second</h1>"))
        .header_html("Header 391")
        .footer_html(format!("Page {PAGE_NUMBER} of {TOTAL_PAGES}"))
        .paper_size(120.0, 200.0, Unit::Millimeter)
        .margins(20.0, 10.0, 20.0, 10.0, Unit::Millimeter)
        .generate_pdf_content()
        .await?;
    assert_eq!(lopdf::Document::load_mem(&bytes)?.get_pages().len(), 2);
    let output = text(&bytes);
    assert!(output.contains("Header 391"));
    assert!(output.contains("Page 2 of 2"));
    Ok(())
}

#[tokio::test]
#[ignore = "requires PHP, Composer engines, Puppeteer, Chromium and pdftotext"]
async fn php_bridges_use_the_real_dompdf_and_browsershot_engines() -> Result<()> {
    let autoload = std::env::var("PDF_PHP_AUTOLOAD").expect("set PDF_PHP_AUTOLOAD");
    for engine in [PhpEngine::Dompdf, PhpEngine::Browsershot] {
        let mut driver = PhpBridgeDriver::new(engine, &autoload);
        if engine == PhpEngine::Browsershot {
            driver.config = serde_json::json!({"chrome_path": "/usr/bin/chromium", "no_sandbox": std::env::var_os("PDF_CHROME_NO_SANDBOX").is_some(), "node_modules_path": std::env::var("PDF_NODE_MODULES").expect("set PDF_NODE_MODULES")});
        }
        let pdf = PdfBuilder::new(driver).html(format!(
            "<h1>Invoice 391</h1>{PAGE_BREAK}<h1>Second page</h1>"
        ));
        let default = lopdf::Document::load_mem(&pdf.generate_pdf_content().await?)?;
        let page = default.get_dictionary(*default.get_pages().values().next().unwrap())?;
        let media = page.get(b"MediaBox")?.as_array()?;
        assert_eq!(media[2].as_float()?, 612.0);
        assert_eq!(media[3].as_float()?, 792.0);
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("invoice.png");
        if engine == PhpEngine::Browsershot {
            pdf.save(&path).await?;
            assert!(std::fs::read(&path)?.starts_with(b"\x89PNG\r\n\x1a\n"));
        } else {
            assert!(matches!(pdf.save(&path).await, Err(Error::Unsupported(_))));
        }
        let bytes = pdf
            .format(Format::A5)
            .meta(PdfMetadata {
                title: Some("Bridge invoice".into()),
                ..Default::default()
            })
            .generate_pdf_content()
            .await?;
        assert_eq!(lopdf::Document::load_mem(&bytes)?.get_pages().len(), 2);
        let output = text(&bytes);
        assert!(output.contains("Invoice 391"));
        assert!(output.contains("Second page"));
    }
    Ok(())
}
