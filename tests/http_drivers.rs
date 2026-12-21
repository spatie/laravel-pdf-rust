//! HTTP renderer contracts exercised against local protocol fixtures.

use spatie_pdf::{
    drivers::{CloudflareDriver, GotenbergDriver},
    *,
};
use std::{
    io::{Read, Write},
    net::TcpListener,
    thread,
    time::Duration,
};

fn raw_server(status: u16, body: Vec<u8>) -> (String, thread::JoinHandle<Vec<u8>>) {
    raw_server_with_headers(status, "", body)
}

fn raw_server_with_headers(
    status: u16,
    extra_headers: &'static str,
    body: Vec<u8>,
) -> (String, thread::JoinHandle<Vec<u8>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let handle = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut input = Vec::new();
        let mut buffer = [0; 4096];
        loop {
            let length = stream.read(&mut buffer).unwrap();
            if length == 0 {
                break;
            }
            input.extend_from_slice(&buffer[..length]);
            if let Some(end) = input.windows(4).position(|window| window == b"\r\n\r\n") {
                let headers = String::from_utf8_lossy(&input[..end]);
                let length = headers
                    .lines()
                    .find_map(|line| {
                        line.to_lowercase()
                            .strip_prefix("content-length:")
                            .map(|value| value.trim().parse::<usize>().unwrap())
                    })
                    .unwrap_or(0);
                if input.len() >= end + 4 + length {
                    break;
                }
            }
        }
        write!(stream, "HTTP/1.1 {status} Test\r\n{extra_headers}Content-Length: {}\r\nConnection: close\r\nContent-Type: application/pdf\r\n\r\n", body.len()).unwrap();
        stream.write_all(&body).unwrap();
        input
    });
    (url, handle)
}

fn server(status: u16, body: Vec<u8>) -> (String, thread::JoinHandle<String>) {
    let (url, handle) = raw_server(status, body);
    let handle = thread::spawn(move || String::from_utf8(handle.join().unwrap()).unwrap());
    (url, handle)
}

fn contains_bytes(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}

#[tokio::test]
async fn cloudflare_maps_puppeteer_options_and_custom_css_without_width_fields() -> Result<()> {
    let expected = testing::dummy_pdf()?;
    let (url, request) = server(200, expected.clone());
    let pdf = PdfBuilder::new(CloudflareDriver::new("account391", "test-token")?.endpoint(url))
        .html("<h1>Invoice</h1>")
        .header_html("Header")
        .paper_size(123.0, 245.0, Unit::Millimeter)
        .margins(1.0, 2.0, 3.0, 4.0, Unit::Centimeter)
        .scale(0.7)
        .page_ranges("2-4")
        .landscape()
        .tagged()
        .document_outline()
        .generate_pdf_content()
        .await?;
    assert_eq!(pdf, expected);
    let request = request.join().unwrap();
    assert!(request.contains("authorization: Bearer test-token"));
    let body: serde_json::Value = serde_json::from_str(request.split_once("\r\n\r\n").unwrap().1)?;
    assert!(body["html"].as_str().unwrap().contains("size: 123mm 245mm"));
    let options = &body["pdfOptions"];
    assert_eq!(options["preferCSSPageSize"], true);
    assert!(options.get("width").is_none());
    assert_eq!(options["margin"]["right"], "2cm");
    assert_eq!(options["margin"]["left"], "4cm");
    assert_eq!(options["scale"], 0.7);
    assert_eq!(options["pageRanges"], "2-4");
    assert_eq!(options["landscape"], true);
    assert_eq!(options["tagged"], true);
    assert_eq!(options["outline"], true);
    assert_eq!(options["headerTemplate"], "Header");
    Ok(())
}

async fn cloudflare_html_with_paper_size(html: &str) -> Result<String> {
    let (url, request) = server(200, testing::dummy_pdf()?);
    PdfBuilder::new(CloudflareDriver::new("account", "token")?.endpoint(url))
        .html(html)
        .paper_size(100.0, 200.0, Unit::Millimeter)
        .generate_pdf_content()
        .await?;
    let request = request.join().unwrap();
    let body: serde_json::Value = serde_json::from_str(request.split_once("\r\n\r\n").unwrap().1)?;
    Ok(body["html"].as_str().unwrap().to_owned())
}

#[tokio::test]
async fn cloudflare_puts_the_page_size_after_the_doctype() -> Result<()> {
    let style = "<style>@page { size: 100mm 200mm; }</style>";
    assert_eq!(
        cloudflare_html_with_paper_size(
            "<!DOCTYPE html><html><head><title>Invoice</title></HEAD><body>Total</body></html>"
        )
        .await?,
        format!(
            "<!DOCTYPE html><html><head><title>Invoice</title>{style}</HEAD><body>Total</body></html>"
        )
    );
    assert_eq!(
        cloudflare_html_with_paper_size("\n<!doctype html>\n<p>Total</p>").await?,
        format!("\n<!doctype html>{style}\n<p>Total</p>")
    );
    assert_eq!(
        cloudflare_html_with_paper_size("<p>Total</p>").await?,
        format!("{style}<p>Total</p>")
    );
    Ok(())
}

#[tokio::test]
async fn cloudflare_page_size_preserves_scripts_comments_and_tag_whitespace() -> Result<()> {
    let style = "<style>@page { size: 100mm 200mm; }</style>";
    assert_eq!(
        cloudflare_html_with_paper_size(
            "<!DOCTYPE html><head><script>window.template = '</head>';</script></head><p>Invoice</p>"
        )
        .await?,
        format!(
            "<!DOCTYPE html><head><script>window.template = '</head>';</script>{style}</head><p>Invoice</p>"
        )
    );
    assert_eq!(
        cloudflare_html_with_paper_size("<!-- </head> -->\n<!DOCTYPE html><p>Factuur €391</p>")
            .await?,
        format!("<!-- </head> -->\n<!DOCTYPE html>{style}<p>Factuur €391</p>")
    );
    assert_eq!(
        cloudflare_html_with_paper_size(
            "<!DOCTYPE html><head><title>€391</title></HeAd ><p>Total</p>"
        )
        .await?,
        format!("<!DOCTYPE html><head><title>€391</title>{style}</HeAd ><p>Total</p>")
    );
    Ok(())
}

#[tokio::test]
async fn gotenberg_sends_real_multipart_files_options_auth_and_readiness() -> Result<()> {
    let (url, request) = server(200, testing::dummy_pdf()?);
    PdfBuilder::new(GotenbergDriver::new(url).basic_auth("user", "pass"))
        .html("<h1>Invoice 391</h1>")
        .header_html("HEAD")
        .footer_html("FOOT")
        .paper_size(4.0, 7.0, Unit::Inch)
        .margins(1.0, 2.0, 3.0, 4.0, Unit::Millimeter)
        .scale(0.6)
        .page_ranges("1-2")
        .tagged()
        .document_outline()
        .wait_until_ready()
        .generate_pdf_content()
        .await?;
    let request = request.join().unwrap();
    assert!(request.starts_with("POST /forms/chromium/convert/html HTTP/1.1"));
    assert!(request.contains("authorization: Basic dXNlcjpwYXNz"));
    for expected in [
        "filename=\"index.html\"",
        "filename=\"header.html\"",
        "filename=\"footer.html\"",
        "Invoice 391",
        "HEAD",
        "FOOT",
        "name=\"paperWidth\"\r\n\r\n4in",
        "name=\"paperHeight\"\r\n\r\n7in",
        "name=\"marginRight\"\r\n\r\n2mm",
        "name=\"marginLeft\"\r\n\r\n4mm",
        "name=\"nativePageRanges\"\r\n\r\n1-2",
        "name=\"waitForExpression\"\r\n\r\nwindow.pdfReady === true",
        "name=\"generateTaggedPdf\"\r\n\r\ntrue",
    ] {
        assert!(request.contains(expected), "missing {expected}");
    }
    Ok(())
}

#[tokio::test]
async fn http_response_limits_accept_the_full_u64_range_and_exact_pdf_size() -> Result<()> {
    let expected = testing::dummy_pdf()?;
    for limit in [expected.len() as u64, u64::MAX] {
        let (url, request) = server(200, expected.clone());
        let mut driver = GotenbergDriver::new(url);
        driver.max_bytes = limit;
        assert_eq!(
            PdfBuilder::new(driver).generate_pdf_content().await?,
            expected
        );
        request.join().unwrap();
    }
    Ok(())
}

#[tokio::test]
async fn http_failures_are_redacted_and_invalid_or_oversized_pdfs_are_rejected() -> Result<()> {
    let (url, request) = server(500, b"secret-token-in-body".to_vec());
    let error = PdfBuilder::new(CloudflareDriver::new("account", "secret-token")?.endpoint(url))
        .generate_pdf_content()
        .await
        .unwrap_err();
    assert!(!error.to_string().contains("secret-token"));
    assert!(matches!(
        error,
        Error::HttpStatus(http::StatusCode::INTERNAL_SERVER_ERROR)
    ));
    request.join().unwrap();
    let (url, request) = server(200, b"<html>not PDF</html>".to_vec());
    assert!(matches!(
        PdfBuilder::new(GotenbergDriver::new(url))
            .generate_pdf_content()
            .await,
        Err(Error::InvalidOutput("PDF"))
    ));
    request.join().unwrap();
    let (url, request) = server(200, testing::dummy_pdf()?);
    let mut driver = CloudflareDriver::new("account", "token")?.endpoint(url);
    driver.max_bytes = 10;
    assert!(matches!(
        PdfBuilder::new(driver).generate_pdf_content().await,
        Err(Error::ResponseTooLarge { limit: 10 })
    ));
    request.join().unwrap();
    assert!(
        PdfBuilder::new(CloudflareDriver::new("account", "token")?)
            .wait_until_ready()
            .generate_pdf_content()
            .await
            .is_err()
    );
    Ok(())
}

#[test]
fn gotenberg_converts_office_documents_with_binary_payload_auth_and_options() -> Result<()> {
    let expected = testing::dummy_pdf()?;
    let payload: &[u8] = b"PK\x03\x04\xff\xfe\x00\x80binary-docx";
    let (url, request) = raw_server(200, expected.clone());
    let driver = GotenbergDriver::new(url).basic_auth("user", "pass");
    let options = drivers::OfficeConversionOptions::new()
        .landscape()
        .page_ranges("1-3,5-")
        .pdfa("PDF/A-2b")
        .pdfua();
    let pdf = driver.convert_office_with_options("quote.docx", payload, &options)?;
    assert_eq!(pdf, expected);
    let request = request.join().unwrap();
    assert!(request.starts_with(b"POST /forms/libreoffice/convert HTTP/1.1"));
    assert!(contains_bytes(
        &request,
        b"authorization: Basic dXNlcjpwYXNz"
    ));
    assert!(contains_bytes(&request, payload));
    for expected in [
        b"name=\"files\"; filename=\"quote.docx\"".as_slice(),
        b"name=\"landscape\"\r\n\r\ntrue",
        b"name=\"nativePageRanges\"\r\n\r\n1-3,5-",
        b"name=\"pdfa\"\r\n\r\nPDF/A-2b",
        b"name=\"pdfua\"\r\n\r\ntrue",
    ] {
        assert!(
            contains_bytes(&request, expected),
            "missing {:?}",
            String::from_utf8_lossy(expected)
        );
    }
    assert!(!contains_bytes(&request, b"name=\"singlePageSheets\""));

    let (url, request) = raw_server(200, expected.clone());
    let sheet_options = drivers::OfficeConversionOptions::new()
        .single_page_sheets()
        .pdfa("PDF/A-4");
    let sheet_pdf = GotenbergDriver::new(url).convert_office_with_options(
        "summary.xlsx",
        b"PK\x03\x04\xfe\xffxlsx",
        &sheet_options,
    )?;
    assert_eq!(sheet_pdf, expected);
    let request = request.join().unwrap();
    for expected in [
        b"name=\"files\"; filename=\"summary.xlsx\"".as_slice(),
        b"name=\"singlePageSheets\"\r\n\r\ntrue",
        b"name=\"pdfa\"\r\n\r\nPDF/A-4",
    ] {
        assert!(
            contains_bytes(&request, expected),
            "missing {:?}",
            String::from_utf8_lossy(expected)
        );
    }
    assert!(!contains_bytes(&request, b"name=\"nativePageRanges\""));
    Ok(())
}

#[test]
fn gotenberg_office_conversion_validates_inputs_and_enforces_response_guards() -> Result<()> {
    let driver = GotenbergDriver::new("http://127.0.0.1:1");
    for bad_name in [
        "",
        "   ",
        ".",
        "..",
        "dir/file.docx",
        "dir\\file.docx",
        "a\"b.docx",
        "a\nb.docx",
        "a\rb.docx",
        "a\0b.docx",
        "a\u{7f}b.docx",
        " lead.docx",
        "trailing.docx ",
    ] {
        assert!(
            matches!(
                driver.convert_office(bad_name, b"bytes"),
                Err(Error::Invalid(_))
            ),
            "expected invalid filename error for {bad_name:?}"
        );
    }
    assert!(matches!(
        driver.convert_office("quote.docx", b""),
        Err(Error::Invalid(_))
    ));
    for valid_ranges in ["1", "1-3", "1,3-5", "3-", "-3", "1,3-5,7-"] {
        drivers::OfficeConversionOptions::new()
            .page_ranges(valid_ranges)
            .validate()
            .unwrap_or_else(|err| panic!("expected valid ranges {valid_ranges:?}: {err}"));
    }
    for bad_ranges in [
        "", "   ", "0", "0-2", "3-1", "+1", "+1-2", "1-+2", "-", "1,,2", ",1", "1,",
    ] {
        assert!(
            matches!(
                driver.convert_office_with_options(
                    "quote.docx",
                    b"bytes",
                    &drivers::OfficeConversionOptions::new().page_ranges(bad_ranges)
                ),
                Err(Error::Invalid(_))
            ),
            "expected invalid page ranges error for {bad_ranges:?}"
        );
    }
    assert!(matches!(
        driver.convert_office_with_options(
            "summary.xlsx",
            b"bytes",
            &drivers::OfficeConversionOptions::new()
                .single_page_sheets()
                .page_ranges("1-2")
        ),
        Err(Error::Invalid(_))
    ));
    assert!(matches!(
        driver.convert_office_with_options(
            "quote.docx",
            b"bytes",
            &drivers::OfficeConversionOptions::new()
                .pdfa("PDF/A-1b")
                .pdfua()
        ),
        Err(Error::Invalid(_))
    ));
    assert!(matches!(
        driver.convert_office_with_options(
            "quote.docx",
            b"bytes",
            &drivers::OfficeConversionOptions::new().pdfa("PDF/A-9z")
        ),
        Err(Error::Invalid(_))
    ));

    let (url, request) = server(500, b"secret-upstream-detail".to_vec());
    let err = GotenbergDriver::new(url)
        .convert_office("quote.docx", b"bytes")
        .unwrap_err();
    assert!(!err.to_string().contains("secret-upstream-detail"));
    assert!(matches!(
        err,
        Error::HttpStatus(http::StatusCode::INTERNAL_SERVER_ERROR)
    ));
    request.join().unwrap();

    let (url, request) = server(200, b"not-a-pdf".to_vec());
    assert!(matches!(
        GotenbergDriver::new(url).convert_office("quote.docx", b"bytes"),
        Err(Error::InvalidOutput("PDF"))
    ));
    request.join().unwrap();

    let (url, request) = server(200, testing::dummy_pdf()?);
    let mut limited = GotenbergDriver::new(url);
    limited.max_bytes = 10;
    assert!(matches!(
        limited.convert_office("quote.docx", b"bytes"),
        Err(Error::ResponseTooLarge { limit: 10 })
    ));
    request.join().unwrap();

    // A response that sends headers and stalls mid-body must report Error::Timeout.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let stall_url = format!("http://{}", listener.local_addr().unwrap());
    let (done_tx, done_rx) = std::sync::mpsc::channel::<()>();
    let stall_server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut buf = [0u8; 4096];
        let _ = stream.read(&mut buf);
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Length: 1024\r\nConnection: close\r\nContent-Type: application/pdf\r\n\r\n%PDF-"
        )
        .unwrap();
        let _ = stream.flush();
        let _ = done_rx.recv_timeout(Duration::from_secs(5));
    });
    let mut short_timeout = GotenbergDriver::new(stall_url);
    short_timeout.timeout = Duration::from_millis(100);
    assert!(matches!(
        short_timeout.convert_office("quote.docx", b"bytes"),
        Err(Error::Timeout)
    ));
    let _ = done_tx.send(());
    stall_server.join().unwrap();
    Ok(())
}

#[test]
fn gotenberg_office_conversion_does_not_follow_redirects() {
    let (url, request) = raw_server_with_headers(
        307,
        "Location: http://127.0.0.1:1/stolen-upload\r\n",
        Vec::new(),
    );
    let result = GotenbergDriver::new(url)
        .basic_auth("user", "pass")
        .convert_office("private.docx", b"private document");
    assert!(matches!(
        result,
        Err(Error::HttpStatus(http::StatusCode::TEMPORARY_REDIRECT))
    ));
    request.join().unwrap();
}

#[test]
#[ignore = "requires GOTENBERG_URL pointing to Gotenberg 8.39 or newer"]
fn real_gotenberg_converts_office_documents_and_applies_options() -> Result<()> {
    let driver = GotenbergDriver::new(std::env::var("GOTENBERG_URL").expect("GOTENBERG_URL"));
    let rtf = br"{\rtf1\ansi\paperw11906\paperh16838 First page\page Second page\page Third page}";
    let full = lopdf::Document::load_mem(&driver.convert_office("report.rtf", rtf)?)?;
    assert_eq!(full.get_pages().len(), 3);
    assert!(full.extract_text(&[1, 2, 3])?.contains("Third page"));

    let selected = lopdf::Document::load_mem(
        &driver.convert_office_with_options(
            "report.rtf",
            rtf,
            &drivers::OfficeConversionOptions::new()
                .landscape()
                .page_ranges("2-3")
                .pdfa("PDF/A-2b")
                .pdfua(),
        )?,
    )?;
    assert_eq!(selected.get_pages().len(), 2);
    let text = selected.extract_text(&[1, 2])?;
    assert!(text.contains("Second page") && text.contains("Third page"));
    assert!(!text.contains("First page"));
    let page = selected.get_dictionary(*selected.get_pages().get(&1).unwrap())?;
    let media_box = page.get(b"MediaBox")?.as_array()?;
    assert!(media_box[2].as_float()? > media_box[3].as_float()?);
    let catalog = selected.catalog()?;
    let metadata = selected.get_object(catalog.get(b"Metadata")?.as_reference()?)?;
    let metadata = String::from_utf8_lossy(&metadata.as_stream()?.content);
    assert!(metadata.contains("<pdfaid:part>2</pdfaid:part>"));
    assert!(metadata.contains("<pdfuaid:part>1</pdfuaid:part>"));

    let spreadsheet = br#"<?xml version="1.0" encoding="UTF-8"?>
<office:document xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0"
 xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0"
 xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0"
 office:version="1.3" office:mimetype="application/vnd.oasis.opendocument.spreadsheet">
 <office:body><office:spreadsheet>
  <table:table table:name="Summary"><table:table-column table:number-columns-repeated="40"/><table:table-row><table:table-cell table:number-columns-repeated="40" office:value-type="string"><text:p>Summary sheet</text:p></table:table-cell></table:table-row></table:table>
  <table:table table:name="Details"><table:table-row><table:table-cell office:value-type="string"><text:p>Details sheet</text:p></table:table-cell></table:table-row></table:table>
 </office:spreadsheet></office:body>
</office:document>"#;
    let tiled = lopdf::Document::load_mem(&driver.convert_office("summary.fods", spreadsheet)?)?;
    assert!(tiled.get_pages().len() > 2);
    let sheets = lopdf::Document::load_mem(
        &driver.convert_office_with_options(
            "summary.fods",
            spreadsheet,
            &drivers::OfficeConversionOptions::new()
                .single_page_sheets()
                .pdfa("PDF/A-4"),
        )?,
    )?;
    assert_eq!(sheets.get_pages().len(), 2);
    let text = sheets.extract_text(&[1, 2])?;
    assert!(text.contains("Summary sheet") && text.contains("Details sheet"));
    let catalog = sheets.catalog()?;
    let metadata = sheets.get_object(catalog.get(b"Metadata")?.as_reference()?)?;
    assert!(
        String::from_utf8_lossy(&metadata.as_stream()?.content)
            .contains("<pdfaid:part>4</pdfaid:part>")
    );
    Ok(())
}
