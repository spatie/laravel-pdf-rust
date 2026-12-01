//! Prepare and dispatch native framework jobs.

use laravel::queue::Job;

use super::*;

impl PdfBuilder {
    /// Prepare a serializable job without dispatching it. Custom processors are unsupported.
    pub fn queued(&self, path: impl Into<String>) -> Result<GeneratePdfJob> {
        if !self.processors.is_empty() {
            return Err(Error::Unsupported(
                "queued custom post-processors; use a worker adapter",
            ));
        }
        Ok(GeneratePdfJob {
            request: self.request()?,
            metadata: self.document.metadata.clone(),
            encryption: self.document.encryption.clone(),
            path: path.into(),
            disk: self.disk_name.clone(),
            driver: self.driver.cache_identity(),
            encrypter: self.encrypter.cache_identity(),
        })
    }

    /// Dispatch a save onto a named queue.
    pub async fn save_queued(
        &self,
        queue_name: &str,
        path: impl Into<String>,
    ) -> Result<GeneratePdfJob> {
        self.clone().on_queue(queue_name).enqueue(path).await
    }

    /// Select an application job wrapping the serializable PDF payload.
    /// Its native `#[job]` options, handler, and failure hook belong to the application.
    pub fn job<J: Job + From<GeneratePdfJob>>(mut self) -> Self {
        self.dispatch = crate::queue::dispatch::<J>;
        self
    }

    /// Override the selected job's queue connection.
    pub fn on_connection(mut self, connection: impl Into<String>) -> Self {
        self.connection = Some(connection.into());
        self
    }

    /// Override the selected job's queue name.
    pub fn on_queue(mut self, queue: impl Into<String>) -> Self {
        self.queue = Some(queue.into());
        self
    }

    /// Dispatch using the selected job's native queue defaults unless explicitly overridden.
    pub async fn enqueue(&self, path: impl Into<String>) -> Result<GeneratePdfJob> {
        let job = self.queued(path)?;
        if let Some(fake) = &self.recorder {
            fake.record(
                testing::Operation::Queued(job.path.clone()),
                self,
                &job.request,
            )?;
            return Ok(job);
        }
        (self.dispatch)(job.clone(), self.connection.clone(), self.queue.clone()).await?;
        Ok(job)
    }
}
