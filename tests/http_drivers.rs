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

fn server(status: u16, body: Vec<u8>) -> (String, thread::JoinHandle<String>) {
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
        write!(stream, "HTTP/1.1 {status} Test\r\nContent-Length: {}\r\nConnection: close\r\nContent-Type: application/pdf\r\n\r\n", body.len()).unwrap();
        stream.write_all(&body).unwrap();
        String::from_utf8(input).unwrap()
    });
    (url, handle)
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
