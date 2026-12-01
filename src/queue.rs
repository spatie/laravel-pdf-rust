//! Serializable PDF generation and the native job extension point.

use std::{future::Future, pin::Pin, sync::Arc};

use laravel::{
    container::Inject,
    queue::{self, Job, Queueable, job},
};
use serde::{Deserialize, Serialize};

use crate::{drivers::PdfDriver, *};

pub(crate) type DispatchPdf = fn(
    GeneratePdfJob,
    Option<String>,
    Option<String>,
) -> Pin<Box<dyn Future<Output = laravel::Result<()>> + Send>>;

pub(crate) fn dispatch<J: Job + From<GeneratePdfJob>>(
    payload: GeneratePdfJob,
    connection: Option<String>,
    queue: Option<String>,
) -> Pin<Box<dyn Future<Output = laravel::Result<()>> + Send>> {
    Box::pin(async move {
        let mut dispatch = queue::dispatch(J::from(payload));
        if let Some(connection) = connection {
            dispatch = dispatch.on_connection(connection);
        }
        if let Some(queue) = queue {
            dispatch = dispatch.on_queue(queue);
        }
        dispatch.await?;
        Ok(())
    })
}

/// Rendered input stored by the framework queue. Use native job chains for follow-ups.
#[derive(Debug, Clone, Serialize, Deserialize, Queueable)]
pub struct GeneratePdfJob {
    /// HTML and renderer options resolved by the producer.
    pub request: RenderRequest,
    /// Metadata applied by the worker.
    pub metadata: Option<PdfMetadata>,
    /// Encryption settings. Queue backends must protect serialized passwords.
    pub encryption: Option<PdfEncryption>,
    /// Output path, local or relative to the selected disk.
    pub path: String,
    /// Framework disk name. Unset saves to the worker's filesystem.
    pub disk: Option<String>,
    /// Expected renderer configuration identity.
    pub driver: String,
    /// Expected encrypter configuration identity.
    pub encrypter: String,
}

impl GeneratePdfJob {
    /// Run from an application job while retaining configured driver and encrypter selection.
    pub async fn run(&self, factory: &PdfFactory) -> Result<()> {
        self.generate(
            factory.resolve_driver(&self.driver)?,
            factory.builder().encrypter,
        )
        .await
    }

    /// Save using explicit worker adapters, rejecting configuration identity mismatches.
    pub async fn generate(
        &self,
        driver: Arc<dyn PdfDriver>,
        encrypter: Arc<dyn PdfEncrypter>,
    ) -> Result<()> {
        if driver.cache_identity() != self.driver {
            return Err(Error::Invalid(
                "queued PDF driver configuration does not match".into(),
            ));
        }
        if encrypter.cache_identity() != self.encrypter {
            return Err(Error::Invalid(
                "queued PDF encrypter configuration does not match".into(),
            ));
        }
        let mut builder = PdfBuilder::with_driver(driver).html(&self.request.html);
        builder.document.header_html = self.request.header_html.clone();
        builder.document.footer_html = self.request.footer_html.clone();
        builder.document.options = self.request.options.clone();
        builder.document.metadata = self.metadata.clone();
        builder.document.encryption = self.encryption.clone();
        builder.encrypter = encrypter;
        builder.disk_name = self.disk.clone();
        builder.save(&self.path).await
    }
}

#[job(name = "spatie.pdf.generate")]
impl GeneratePdfJob {
    async fn handle(self, factory: Inject<PdfFactory>) -> laravel::Result<()> {
        self.run(&factory).await?;
        Ok(())
    }
}
