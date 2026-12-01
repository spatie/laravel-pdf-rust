// Application fixtures for executable documentation, not package APIs.
use serde::{Deserialize, Serialize};
use spatie_pdf::{
    PdfBuilder, PdfFactory, Result,
    testing::{FakeDriver, PdfFake},
};

#[derive(Clone, Serialize, Deserialize)]
pub struct Invoice {
    pub id: u64,
    pub company: String,
}

impl Invoice {
    pub fn factory() -> Self {
        Self {
            id: 123,
            company: "Acme Corp".into(),
        }
    }
    pub fn create(self) -> Self {
        self
    }
    pub fn is_landscape(&self) -> bool {
        true
    }
    pub fn has_letterhead(&self) -> bool {
        true
    }
}

#[derive(Clone, Serialize)]
pub struct Report;
impl Report {
    pub fn is_compact(&self) -> bool {
        false
    }
}

pub fn run<F: AsyncFnOnce() -> Result<()>>(example: F) -> Result<()> {
    let root = tempfile::tempdir()?;
    let templates = root.path().join("resources/views");
    for name in ["invoice", "pdf.footer", "pdf.header", "pdf.invoice", "pdf.invoice.footer", "pdf.invoice.header", "pdf.letterhead", "pdf.receipt", "pdf.report", "pdfs.invoice", "pdfs.report", "test", "your-view"] {
        let path = templates.join(format!("{}.html", name.replace('.', "/")));
        std::fs::create_dir_all(path.parent().unwrap())?;
        std::fs::write(path, "<h1>Invoice {% if invoice is defined %}{{ invoice.id }}{% else %}123{% endif %}</h1><p>Your total for April is $10.00</p><p>Your total for May is $20.00</p><p>Total: test</p>")?;
    }
    std::fs::write(templates.join("view-with-multiple-pages.html"), format!("<div>Page 1</div>{}<div>Page 2</div>", spatie_pdf::PAGE_BREAK))?;
    std::fs::write(templates.join("footer-view.html"), format!("<div>This is page {} of {}</div>", spatie_pdf::PAGE_NUMBER, spatie_pdf::TOTAL_PAGES))?;
    let app = laravel::Application::configure()
        .for_testing(root.path())
        .create();
    tokio::runtime::Runtime::new().unwrap().block_on(app.scope(example))
}

pub fn setup() -> (PdfFactory, PdfFake) {
    let fake = PdfFake::default();
    let pdf = PdfFactory::new(PdfBuilder::new(FakeDriver).fake(&fake));
    (pdf, fake)
}

pub async fn protected_pdf() -> Result<Vec<u8>> {
    PdfBuilder::new(FakeDriver)
        .encrypt(spatie_pdf::PdfEncryption {
            user_password: "open-sesame".into(),
            owner_password: None,
            permissions: None,
        })
        .generate_pdf_content()
        .await
}
