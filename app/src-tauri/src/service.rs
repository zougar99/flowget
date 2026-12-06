//! The download service: the one place a `Download` becomes a thread.

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Completed,
    Failed(String),
}

impl Outcome {
    pub fn sha256(&self) -> Option<&str> {
        None
    }
}

pub struct DownloadService;

impl DownloadService {
    pub fn new() -> Self {
        Self
    }

    pub fn download_blocking(
        &self,
        url: &str,
        dir: &std::path::Path,
        name: &str,
        _timeout: std::time::Duration,
    ) -> Result<Outcome, String> {
        let _ = (url, dir, name);
        Err("not implemented yet".to_string())
    }

    pub fn download_blocking_unapproved(
        &self,
        url: &str,
        dir: &std::path::Path,
        name: &str,
    ) -> Result<Outcome, String> {
        let _ = (url, dir, name);
        Err("not implemented yet".to_string())
    }
}
