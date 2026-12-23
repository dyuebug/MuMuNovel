pub(crate) mod service_owner;

pub(crate) use service_owner::{
    adjust_project_current_words, ChapterCreateAttributes, ChapterService,
};

#[cfg(test)]
#[allow(unused_imports)]
pub(crate) use service_owner::{
    build_chapter_service_owner_contract, project_current_words_after_delta,
    python_parity_navigation_neighbors,
};

use crate::models::chapter;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

static CONFLICTS: AtomicU64 = AtomicU64::new(0);
static LEGACY: AtomicU64 = AtomicU64::new(0);

pub(crate) fn record_unversioned_attempt() {
    LEGACY.fetch_add(1, Relaxed);
}

pub(crate) fn write_stats() -> serde_json::Value {
    serde_json::json!({"conflicts":CONFLICTS.load(Relaxed),"unversioned_content_attempts":LEGACY.load(Relaxed)})
}

#[derive(Debug)]
pub(crate) enum WriteError {
    Conflict,
    Storage(String),
}
impl From<String> for WriteError {
    fn from(reason: String) -> Self {
        Self::Storage(reason)
    }
}

#[derive(Default)]
pub(crate) struct ChapterEdit<'a> {
    pub title: Option<&'a str>,
    pub content: Option<&'a str>,
    pub summary: Option<&'a str>,
    pub status: Option<&'a str>,
    pub expected_revision: Option<&'a str>,
}

pub(crate) fn revision(row: &chapter::Model) -> String {
    use crate::services::chapters::content_digest::chapter_content_digest;
    let fields = serde_json::json!([
        row.id,
        row.updated_at,
        row.title,
        row.status,
        row.summary,
        row.content
    ]);
    chapter_content_digest(&fields.to_string())
}

pub(crate) fn check_revision(
    row: &chapter::Model,
    expected: Option<&str>,
) -> Result<(), WriteError> {
    if expected.is_some_and(|value| value != revision(row)) {
        CONFLICTS.fetch_add(1, Relaxed);
        return Err(WriteError::Conflict);
    }
    Ok(())
}
