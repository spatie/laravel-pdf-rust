//! Render a two-page invoice with an installed Chromium executable.

use spatie_pdf::{
    drivers::{ChromeConfig, ChromeDriver},
    *,
};
use std::path::PathBuf;

#[tokio::main]
async fn main() -> Result<()> {
    let path = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| "invoice.pdf".into());
    let driver = ChromeDriver::trusted_network(ChromeConfig {
        binary: std::env::var_os("CHROME_PATH")
            .map(PathBuf::from)
            .unwrap_or_else(|| "chromium".into()),
        no_sandbox: std::env::var_os("PDF_CHROME_NO_SANDBOX").is_some(),
        ..Default::default()
    });
    let html = format!(
        r#"<!doctype html><html><head><style>
        body {{ font: 15px sans-serif; color: #24313b; }} h1 {{ font-size: 36px; }}
        table {{ width: 100%; border-collapse: collapse; margin-top: 36px; }}
        td, th {{ text-align: left; border-bottom: 1px solid #ddd; padding: 16px 0; }}
        .total {{ text-align: right; font-size: 24px; margin-top: 32px; }}
        </style></head><body><h1>Invoice #391</h1><p>Spatie · 23 November 2026</p>
        <p>Bill to<br>Example Company</p>
        <table><tr><th>Description</th><th>Quantity</th><th>Amount</th></tr>
        <tr><td>PDF integration</td><td>2</td><td>€300.00</td></tr>
        <tr><td>Document review</td><td>1</td><td>€91.00</td></tr></table>
        <p class="total">Total €391.00</p>{PAGE_BREAK}
        <h1>Payment details</h1><p>Please pay within 30 days.</p>
        <div id="status"></div><script>setTimeout(() => {{ document.getElementById('status').textContent = 'Invoice ready'; window.pdfReady = true; }}, 100)</script>
        </body></html>"#
    );
    PdfBuilder::new(driver).html(html).format(Format::A4)
        .margins(25.0, 20.0, 25.0, 20.0, Unit::Millimeter)
        .header_html("<div style='font:12px sans-serif;width:100%;padding:0 20mm'>SPATIE / INVOICES</div>")
        .footer_html(format!("<div style='font:11px sans-serif;width:100%;padding:0 20mm'>Invoice #391 · Page {PAGE_NUMBER} of {TOTAL_PAGES}</div>"))
        .meta(PdfMetadata { title: Some("Invoice #391".into()), author: Some("Spatie".into()), ..Default::default() })
        .tagged().document_outline().wait_until_ready().save(&path).await?;
    println!("Saved {}", path.display());
    Ok(())
}
