use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, OnceLock, Weak},
};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::{io::AsyncWriteExt, sync::Mutex};
use uuid::Uuid;

use crate::ai::clients::openai::OpenAIClient;
use crate::models::story_memory;
use crate::services::system::settings::SettingsService;

const DEFAULT_EMBEDDING_MODEL: &str = "text-embedding-3-large";
const DEFAULT_EMBEDDING_DIMENSION: usize = 256;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct StoredVectorMemoryRecord {
    id: String,
    project_id: String,
    chapter_id: String,
    memory_type: String,
    content: String,
    metadata: Value,
    embedding: Vec<f32>,
    embedding_model: String,
    created_at: String,
}

#[derive(Debug, Clone)]
pub(crate) struct StoryMemoryVectorRecordInput {
    pub(crate) memory: story_memory::Model,
    pub(crate) content_for_embedding: String,
    pub(crate) metadata: Value,
}

fn vector_index_root() -> PathBuf {
    PathBuf::from("../backend/data/vector_memory")
}

fn vector_index_path(project_id: &str) -> PathBuf {
    vector_index_root().join(format!("{project_id}.json"))
}

async fn load_project_records(project_id: &str) -> Result<Vec<StoredVectorMemoryRecord>, String> {
    let path = vector_index_path(project_id);
    if !path.exists() {
        return Ok(Vec::new());
    }

    let content = tokio::fs::read_to_string(&path)
        .await
        .map_err(|error| format!("read vector index failed: {}", error))?;
    serde_json::from_str::<Vec<StoredVectorMemoryRecord>>(&content)
        .map_err(|error| format!("decode vector index failed: {}", error))
}

async fn save_project_records(
    project_id: &str,
    records: &[StoredVectorMemoryRecord],
) -> Result<(), String> {
    let path = vector_index_path(project_id);
    save_project_records_to_path(&path, records).await
}

async fn save_project_records_to_path(
    path: &Path,
    records: &[StoredVectorMemoryRecord],
) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|error| format!("create vector index dir failed: {}", error))?;
    }

    let content = serde_json::to_string_pretty(records)
        .map_err(|error| format!("encode vector index failed: {}", error))?;
    let file_name = path
        .file_name()
        .and_then(|value| value.to_str())
        .ok_or_else(|| "vector index path is missing a valid file name".to_string())?;
    let temp_path = path.with_file_name(format!(".{file_name}.{}.tmp", Uuid::new_v4()));
    save_project_records_to_path_with_temp_path(path, &temp_path, content.as_bytes()).await
}

async fn save_project_records_to_path_with_temp_path(
    path: &Path,
    temp_path: &Path,
    content: &[u8],
) -> Result<(), String> {
    let mut temp_file = tokio::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(temp_path)
        .await
        .map_err(|error| format!("create vector index temp file failed: {}", error))?;
    if let Err(error) = temp_file.write_all(content).await {
        drop(temp_file);
        let _ = tokio::fs::remove_file(temp_path).await;
        return Err(format!("write vector index temp file failed: {}", error));
    }
    if let Err(error) = temp_file.sync_all().await {
        drop(temp_file);
        let _ = tokio::fs::remove_file(temp_path).await;
        return Err(format!("sync vector index temp file failed: {}", error));
    }
    drop(temp_file);

    if let Err(error) = tokio::fs::rename(temp_path, path).await {
        let _ = tokio::fs::remove_file(temp_path).await;
        return Err(format!("replace vector index failed: {}", error));
    }
    Ok(())
}

fn fallback_embedding(content: &str) -> Vec<f32> {
    let mut values = vec![0.0_f32; DEFAULT_EMBEDDING_DIMENSION];
    for (index, byte) in content.as_bytes().iter().enumerate() {
        values[index % DEFAULT_EMBEDDING_DIMENSION] += (*byte as f32) / 255.0;
    }
    values
}

async fn request_openai_embedding(
    api_key: &str,
    base_url: &str,
    model: &str,
    content: &str,
) -> Result<Vec<f32>, String> {
    let client = reqwest::Client::new();
    let response = client
        .post(format!("{}/embeddings", base_url.trim_end_matches('/')))
        .header("Authorization", format!("Bearer {}", api_key))
        .json(&json!({
            "model": model,
            "input": content,
        }))
        .send()
        .await
        .map_err(|error| format!("embedding request failed: {}", error))?;

    let status = response.status();
    let body = response
        .text()
        .await
        .map_err(|error| format!("embedding response read failed: {}", error))?;
    if !status.is_success() {
        return Err(format!(
            "embedding request failed with status {}: {}",
            status, body
        ));
    }

    let payload: Value = serde_json::from_str(&body)
        .map_err(|error| format!("decode embedding failed: {}", error))?;
    let data = payload
        .get("data")
        .and_then(Value::as_array)
        .and_then(|items| items.first())
        .and_then(|item| item.get("embedding"))
        .and_then(Value::as_array)
        .ok_or_else(|| "embedding payload missing data[0].embedding".to_string())?;

    let embedding = data
        .iter()
        .filter_map(Value::as_f64)
        .map(|value| value as f32)
        .collect::<Vec<_>>();
    if embedding.is_empty() {
        return Err("embedding payload was empty".to_string());
    }
    Ok(embedding)
}

async fn build_embedding_for_memory(
    db: &sea_orm::DatabaseConnection,
    user_id: &str,
    content: &str,
) -> Result<(Vec<f32>, String), String> {
    let ai_config = SettingsService::build_ai_config(db, user_id, None, None, None)
        .await
        .map_err(|error| error.to_string())?;
    let embedding_model = DEFAULT_EMBEDDING_MODEL.to_string();

    if OpenAIClient::is_official_openai_base_url(&ai_config.base_url)
        || ai_config.base_url.contains("/v1")
    {
        if let Ok(embedding) = request_openai_embedding(
            &ai_config.api_key,
            &ai_config.base_url,
            &embedding_model,
            content,
        )
        .await
        {
            return Ok((embedding, embedding_model));
        }
    }

    Ok((
        fallback_embedding(content),
        "fallback-hash-embedding".to_string(),
    ))
}

fn cosine_similarity(left: &[f32], right: &[f32]) -> f64 {
    if left.is_empty() || right.is_empty() || left.len() != right.len() {
        return 0.0;
    }

    let mut dot = 0.0_f64;
    let mut left_norm = 0.0_f64;
    let mut right_norm = 0.0_f64;
    for (left_value, right_value) in left.iter().zip(right.iter()) {
        let left_value = *left_value as f64;
        let right_value = *right_value as f64;
        dot += left_value * right_value;
        left_norm += left_value * left_value;
        right_norm += right_value * right_value;
    }

    if left_norm == 0.0 || right_norm == 0.0 {
        return 0.0;
    }
    dot / (left_norm.sqrt() * right_norm.sqrt())
}

fn record_matches_types(
    record: &StoredVectorMemoryRecord,
    chapter_id: Option<&str>,
    memory_types: &[String],
) -> bool {
    let chapter_matches = record.chapter_id == chapter_id.unwrap_or_default();
    let type_matches = memory_types.iter().any(|item| item == &record.memory_type);
    chapter_matches && type_matches
}

static PROJECT_INDEX_LOCKS: OnceLock<Mutex<HashMap<String, Weak<Mutex<()>>>>> = OnceLock::new();

async fn project_index_lock(project_id: &str) -> Arc<Mutex<()>> {
    let registry = PROJECT_INDEX_LOCKS.get_or_init(|| Mutex::new(HashMap::new()));
    let mut locks = registry.lock().await;
    locks.retain(|_, lock| lock.strong_count() > 0);
    if let Some(lock) = locks.get(project_id).and_then(Weak::upgrade) {
        return lock;
    }

    let lock = Arc::new(Mutex::new(()));
    locks.insert(project_id.to_string(), Arc::downgrade(&lock));
    lock
}

async fn build_stored_vector_memory_record(
    db: &sea_orm::DatabaseConnection,
    user_id: &str,
    memory: &story_memory::Model,
    content_for_embedding: &str,
    metadata: Value,
) -> Result<StoredVectorMemoryRecord, String> {
    let (embedding, embedding_model) =
        build_embedding_for_memory(db, user_id, content_for_embedding).await?;
    Ok(StoredVectorMemoryRecord {
        id: memory.id.clone(),
        project_id: memory.project_id.clone(),
        chapter_id: memory.chapter_id.clone().unwrap_or_default(),
        memory_type: memory.memory_type.clone(),
        content: content_for_embedding.to_string(),
        metadata,
        embedding,
        embedding_model,
        created_at: chrono::Utc::now().to_rfc3339(),
    })
}

fn replace_chapter_records(
    mut records: Vec<StoredVectorMemoryRecord>,
    chapter_id: &str,
    replacement_records: Vec<StoredVectorMemoryRecord>,
) -> Vec<StoredVectorMemoryRecord> {
    records.retain(|item| item.chapter_id != chapter_id);
    records.extend(replacement_records);
    records
}

pub(crate) async fn upsert_story_memory_vector_record(
    db: &sea_orm::DatabaseConnection,
    user_id: &str,
    memory: &story_memory::Model,
    content_for_embedding: &str,
    metadata: Value,
) -> Result<(), String> {
    let replacement =
        build_stored_vector_memory_record(db, user_id, memory, content_for_embedding, metadata)
            .await?;
    let project_lock = project_index_lock(&memory.project_id).await;
    let _guard = project_lock.lock().await;
    let mut records = load_project_records(&memory.project_id).await?;
    records.retain(|item| item.id != memory.id);
    records.push(replacement);
    save_project_records(&memory.project_id, &records).await
}

pub(crate) async fn replace_story_memory_vector_records_by_chapter(
    db: &sea_orm::DatabaseConnection,
    user_id: &str,
    project_id: &str,
    chapter_id: &str,
    inputs: Vec<StoryMemoryVectorRecordInput>,
) -> Result<(), String> {
    if inputs.iter().any(|input| {
        input.memory.project_id != project_id
            || input.memory.chapter_id.as_deref() != Some(chapter_id)
    }) {
        return Err("vector memory replacement scope mismatch".to_string());
    }

    let mut replacement_records = Vec::with_capacity(inputs.len());
    for input in inputs {
        replacement_records.push(
            build_stored_vector_memory_record(
                db,
                user_id,
                &input.memory,
                &input.content_for_embedding,
                input.metadata,
            )
            .await?,
        );
    }

    let project_lock = project_index_lock(project_id).await;
    let _guard = project_lock.lock().await;
    let records = load_project_records(project_id).await?;
    let replaced = replace_chapter_records(records, chapter_id, replacement_records);
    save_project_records(project_id, &replaced).await
}

pub(crate) async fn delete_story_memory_vector_records_by_types(
    project_id: &str,
    chapter_id: Option<&str>,
    memory_types: &[String],
) -> Result<(), String> {
    let project_lock = project_index_lock(project_id).await;
    let _guard = project_lock.lock().await;
    let records = load_project_records(project_id).await?;
    let filtered = records
        .into_iter()
        .filter(|item| !record_matches_types(item, chapter_id, memory_types))
        .collect::<Vec<_>>();
    save_project_records(project_id, &filtered).await
}

pub(crate) async fn delete_story_memory_vector_records_by_chapter(
    project_id: &str,
    chapter_id: &str,
) -> Result<(), String> {
    let project_lock = project_index_lock(project_id).await;
    let _guard = project_lock.lock().await;
    let records = load_project_records(project_id).await?;
    let filtered = records
        .into_iter()
        .filter(|item| item.chapter_id != chapter_id)
        .collect::<Vec<_>>();
    save_project_records(project_id, &filtered).await
}

#[derive(Debug, Clone)]
pub(crate) struct VectorMemorySearchHit {
    pub(crate) memory_id: String,
    pub(crate) similarity: f64,
}

pub(crate) async fn search_story_memory_vector_records(
    db: &sea_orm::DatabaseConnection,
    user_id: &str,
    project_id: &str,
    query: &str,
    memory_types: &[String],
    min_importance: f64,
    limit: usize,
) -> Result<Vec<VectorMemorySearchHit>, String> {
    if query.trim().is_empty() {
        return Ok(Vec::new());
    }

    let records = {
        let project_lock = project_index_lock(project_id).await;
        let _guard = project_lock.lock().await;
        load_project_records(project_id).await?
    };
    if records.is_empty() {
        return Ok(Vec::new());
    }
    let (query_embedding, _embedding_model) =
        build_embedding_for_memory(db, user_id, query).await?;

    let mut hits = records
        .into_iter()
        .filter(|record| {
            memory_types.is_empty() || memory_types.iter().any(|item| item == &record.memory_type)
        })
        .filter(|record| {
            record
                .metadata
                .get("importance_score")
                .and_then(Value::as_f64)
                .unwrap_or(0.5)
                >= min_importance
        })
        .map(|record| VectorMemorySearchHit {
            memory_id: record.id,
            similarity: cosine_similarity(&query_embedding, &record.embedding),
        })
        .filter(|item| item.similarity > 0.0)
        .collect::<Vec<_>>();

    hits.sort_by(|left, right| {
        right
            .similarity
            .partial_cmp(&left.similarity)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    hits.truncate(limit);
    Ok(hits)
}

#[cfg(test)]
mod tests {
    use super::{
        cosine_similarity, fallback_embedding, project_index_lock, record_matches_types,
        replace_chapter_records, save_project_records_to_path,
        save_project_records_to_path_with_temp_path, StoredVectorMemoryRecord,
    };
    use serde_json::json;
    use std::path::PathBuf;
    use uuid::Uuid;

    fn test_record(id: &str, chapter_id: &str, content: &str) -> StoredVectorMemoryRecord {
        StoredVectorMemoryRecord {
            id: id.to_string(),
            project_id: "p-1".to_string(),
            chapter_id: chapter_id.to_string(),
            memory_type: "plot".to_string(),
            content: content.to_string(),
            metadata: json!({"title": id}),
            embedding: vec![0.1, 0.2],
            embedding_model: "fallback".to_string(),
            created_at: "2026-08-10T00:00:00Z".to_string(),
        }
    }

    fn unique_test_dir() -> PathBuf {
        std::env::temp_dir().join(format!("mumu-vector-index-{}", Uuid::new_v4()))
    }

    #[test]
    fn should_build_deterministic_fallback_embedding() {
        let left = fallback_embedding("memory content");
        let right = fallback_embedding("memory content");
        assert_eq!(left, right);
        assert_eq!(left.len(), 256);
    }

    #[test]
    fn should_match_vector_record_by_chapter_and_type() {
        let record = StoredVectorMemoryRecord {
            id: "m-1".to_string(),
            project_id: "p-1".to_string(),
            chapter_id: "c-1".to_string(),
            memory_type: "research_reference".to_string(),
            content: "content".to_string(),
            metadata: json!({"title": "x"}),
            embedding: vec![0.1, 0.2],
            embedding_model: "fallback".to_string(),
            created_at: "2026-05-29T16:00:00+08:00".to_string(),
        };

        assert!(record_matches_types(
            &record,
            Some("c-1"),
            &["research_reference".to_string()]
        ));
        assert!(!record_matches_types(
            &record,
            Some("c-2"),
            &["research_reference".to_string()]
        ));
        assert!(!record_matches_types(
            &record,
            Some("c-1"),
            &["foreshadow".to_string()]
        ));
    }

    #[test]
    fn should_compute_cosine_similarity_for_same_and_different_vectors() {
        let same = cosine_similarity(&[1.0, 2.0], &[1.0, 2.0]);
        let different = cosine_similarity(&[1.0, 0.0], &[0.0, 1.0]);

        assert!(same > 0.99);
        assert!(different < 0.01);
    }

    #[test]
    fn should_replace_only_the_target_chapter_records() {
        let records = vec![
            test_record("old-target", "chapter-1", "old"),
            test_record("other", "chapter-2", "keep"),
        ];
        let replaced = replace_chapter_records(
            records,
            "chapter-1",
            vec![test_record("new-target", "chapter-1", "new")],
        );

        assert_eq!(replaced.len(), 2);
        assert!(replaced.iter().any(|record| record.id == "other"));
        assert!(replaced.iter().any(|record| record.id == "new-target"));
        assert!(!replaced.iter().any(|record| record.id == "old-target"));
    }

    #[tokio::test]
    async fn should_atomically_replace_an_existing_vector_index_file() {
        let directory = unique_test_dir();
        let path = directory.join("project.json");
        tokio::fs::create_dir_all(&directory)
            .await
            .expect("create test directory");
        save_project_records_to_path(&path, &[test_record("old", "chapter-1", "old")])
            .await
            .expect("write initial index");

        save_project_records_to_path(&path, &[test_record("new", "chapter-1", "new")])
            .await
            .expect("replace index");

        let content = tokio::fs::read_to_string(&path)
            .await
            .expect("read replaced index");
        let records = serde_json::from_str::<Vec<StoredVectorMemoryRecord>>(&content)
            .expect("decode replaced index");
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].id, "new");
        tokio::fs::remove_dir_all(directory)
            .await
            .expect("remove test directory");
    }

    #[tokio::test]
    async fn should_preserve_existing_index_when_staging_fails() {
        let directory = unique_test_dir();
        let path = directory.join("project.json");
        let blocked_temp_path = directory.join("blocked.tmp");
        tokio::fs::create_dir_all(&blocked_temp_path)
            .await
            .expect("create blocked temp path");
        tokio::fs::write(&path, b"existing-index")
            .await
            .expect("write existing index");

        let error = save_project_records_to_path_with_temp_path(
            &path,
            &blocked_temp_path,
            b"replacement-index",
        )
        .await
        .expect_err("directory temp path must reject staging");

        assert!(error.starts_with("create vector index temp file failed:"));
        assert_eq!(
            tokio::fs::read(&path).await.expect("read existing index"),
            b"existing-index"
        );
        tokio::fs::remove_dir_all(directory)
            .await
            .expect("remove test directory");
    }

    #[tokio::test]
    async fn should_reuse_locks_per_project_without_serializing_other_projects() {
        let project_id = format!("project-{}", Uuid::new_v4());
        let other_project_id = format!("project-{}", Uuid::new_v4());
        let first = project_index_lock(&project_id).await;
        let second = project_index_lock(&project_id).await;
        let other = project_index_lock(&other_project_id).await;

        assert!(std::sync::Arc::ptr_eq(&first, &second));
        assert!(!std::sync::Arc::ptr_eq(&first, &other));
    }
}
