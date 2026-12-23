//! 章节业务。生成、草稿、分析分别管理各自的状态与持久化边界。

pub(crate) mod access;
pub(crate) mod analysis;
pub(crate) mod batch_generation;
pub(crate) mod candidate;
pub(crate) mod content_digest;
pub(crate) mod crud;
pub(crate) mod draft;
pub(crate) mod generation;
pub(crate) mod narrative_cleaner;
pub(crate) mod quality_metrics_query;
pub(crate) mod query;
pub(crate) mod regeneration;
pub(crate) mod repair_generation;
pub(crate) mod single_generation;
pub(crate) mod task_status;
#[cfg(test)]
mod test_support;
