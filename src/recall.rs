use crate::error::AppResult;
use crate::store::{RecallRecord, Store};

#[derive(Debug, Clone, Default)]
pub struct RecallQuery {
    pub tokens: String,
    pub project: Option<String>,
    pub runtime: Option<String>,
    pub evidence: Option<String>,
}

/// Search the sanitised local recall index.
/// Raw source text is never indexed and search results never execute commands.
pub fn query_recall(store: &Store, q: &RecallQuery) -> AppResult<Vec<RecallRecord>> {
    store.search_recall(
        &q.tokens,
        q.project.as_deref(),
        q.runtime.as_deref(),
        q.evidence.as_deref(),
    )
}
