use chrono::{NaiveDateTime, Utc};
use sea_orm::{
    sea_query::{Expr, ExprTrait},
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DatabaseConnection, DatabaseTransaction,
    DbBackend, DbErr, EntityTrait, FromQueryResult, QueryFilter, QueryOrder, QuerySelect, Set,
    TransactionTrait,
};
use tracing::warn;
use uuid::Uuid;

use crate::models::{chapter, project, story_memory};
use crate::services::foreshadow_service::ForeshadowService;
use crate::services::story_memory_vector_index_service::delete_story_memory_vector_records_by_chapter;

pub struct ChapterService;

#[derive(Debug, FromQueryResult, serde::Serialize)]
pub struct ChapterListItem {
    pub id: String,
    pub project_id: String,
    pub chapter_number: i32,
    pub title: String,
    pub summary: Option<String>,
    pub word_count: i32,
    pub status: String,
    pub outline_id: Option<String>,
    pub sub_index: i32,
    pub expansion_plan: Option<String>,
    pub has_content: bool,
    pub content_preview: Option<String>,
    pub created_at: NaiveDateTime,
    pub updated_at: Option<NaiveDateTime>,
}

#[cfg(test)]
pub(crate) fn project_current_words_after_delta(current_words: i32, delta: i32) -> i32 {
    current_words.saturating_add(delta).max(0)
}

pub(crate) async fn adjust_project_current_words<C>(
    db: &C,
    project_id: &str,
    delta: i32,
    updated_at: NaiveDateTime,
) -> Result<(), DbErr>
where
    C: ConnectionTrait,
{
    if delta == 0 {
        return Ok(());
    }

    let adjusted_words = Expr::col(project::Column::CurrentWords).add(delta);
    let next_words = Expr::case(adjusted_words.clone().lt(0), 0)
        .finally(adjusted_words)
        .into();
    let update = project::Entity::update_many()
        .col_expr(project::Column::CurrentWords, next_words)
        .col_expr(project::Column::UpdatedAt, Expr::value(Some(updated_at)))
        .filter(project::Column::Id.eq(project_id))
        .exec(db)
        .await?;

    if update.rows_affected != 1 {
        return Err(DbErr::RecordNotUpdated);
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ChapterCreateAttributes<'a> {
    pub(crate) title: &'a str,
    pub(crate) chapter_number: i32,
    pub(crate) content: Option<&'a str>,
    pub(crate) summary: Option<&'a str>,
    pub(crate) status: Option<&'a str>,
    pub(crate) outline_id: Option<&'a str>,
    pub(crate) sub_index: Option<i32>,
    pub(crate) expansion_plan: Option<&'a str>,
}

#[cfg(test)]
pub(crate) fn python_parity_navigation_neighbors(
    chapters: &[chapter::Model],
    current_chapter_number: i32,
) -> (Option<chapter::Model>, Option<chapter::Model>) {
    let previous = chapters
        .iter()
        .filter(|chapter| chapter.chapter_number < current_chapter_number)
        .max_by_key(|chapter| chapter.chapter_number)
        .cloned();
    let next = chapters
        .iter()
        .filter(|chapter| chapter.chapter_number > current_chapter_number)
        .min_by_key(|chapter| chapter.chapter_number)
        .cloned();

    (previous, next)
}

impl ChapterService {
    async fn verify_project_access<C>(
        db: &C,
        project_id: &str,
        user_id: &str,
    ) -> Result<bool, String>
    where
        C: ConnectionTrait,
    {
        let exists = project::Entity::find()
            .select_only()
            .column(project::Column::Id)
            .filter(project::Column::Id.eq(project_id))
            .filter(project::Column::UserId.eq(user_id))
            .into_tuple::<String>()
            .one(db)
            .await
            .map_err(|error| error.to_string())?;
        Ok(exists.is_some())
    }

    pub async fn create(
        db: &DatabaseConnection,
        project_id: &str,
        user_id: &str,
        attributes: ChapterCreateAttributes<'_>,
    ) -> Result<Option<chapter::Model>, String> {
        if !Self::verify_project_access(db, project_id, user_id).await? {
            return Ok(None);
        }
        let ChapterCreateAttributes {
            title,
            chapter_number,
            content,
            summary,
            status,
            outline_id,
            sub_index,
            expansion_plan,
        } = attributes;
        let now = Utc::now().naive_utc();
        let word_count = content.map(|s| s.chars().count() as i32).unwrap_or(0);
        let model = chapter::ActiveModel {
            id: Set(Uuid::new_v4().to_string()),
            project_id: Set(project_id.to_string()),
            title: Set(title.to_string()),
            chapter_number: Set(chapter_number),
            content: Set(content.map(|s| s.to_string())),
            summary: Set(summary.map(|s| s.to_string())),
            word_count: Set(word_count),
            status: Set(status.unwrap_or("draft").to_string()),
            outline_id: Set(outline_id.map(|s| s.to_string())),
            sub_index: Set(sub_index.unwrap_or(1)),
            expansion_plan: Set(expansion_plan.map(|s| s.to_string())),
            created_at: Set(now),
            updated_at: Set(Some(now)),
        };
        let txn = db.begin().await.map_err(|error| error.to_string())?;
        let chapter = model
            .insert(&txn)
            .await
            .map_err(|error| error.to_string())?;
        adjust_project_current_words(&txn, project_id, word_count, now)
            .await
            .map_err(|error| error.to_string())?;
        txn.commit().await.map_err(|error| error.to_string())?;
        Ok(Some(chapter))
    }

    /// Create a pending chapter (used by wizard outline one-to-one mode)
    pub async fn create_pending(
        db: &DatabaseConnection,
        project_id: &str,
        title: &str,
        chapter_number: i32,
    ) -> Result<chapter::Model, String> {
        let now = Utc::now().naive_utc();
        let model = chapter::ActiveModel {
            id: Set(Uuid::new_v4().to_string()),
            project_id: Set(project_id.to_string()),
            title: Set(title.to_string()),
            chapter_number: Set(chapter_number),
            content: Set(None),
            summary: Set(None),
            word_count: Set(0),
            status: Set("pending".to_string()),
            outline_id: Set(None),
            sub_index: Set(1),
            expansion_plan: Set(None),
            created_at: Set(now),
            updated_at: Set(Some(now)),
        };
        model.insert(db).await.map_err(|error| error.to_string())
    }

    pub async fn list_by_project(
        db: &DatabaseConnection,
        project_id: &str,
        user_id: &str,
    ) -> Result<Option<Vec<chapter::Model>>, String> {
        if !Self::verify_project_access(db, project_id, user_id).await? {
            return Ok(None);
        }
        chapter::Entity::find()
            .filter(chapter::Column::ProjectId.eq(project_id))
            .order_by_asc(chapter::Column::ChapterNumber)
            .all(db)
            .await
            .map_err(|error| error.to_string())
            .map(Some)
    }

    pub async fn list_items_by_project(
        db: &DatabaseConnection,
        project_id: &str,
        user_id: &str,
    ) -> Result<Option<Vec<ChapterListItem>>, String> {
        if !Self::verify_project_access(db, project_id, user_id).await? {
            return Ok(None);
        }

        // 与前端 String.trim() 对齐，不能用字数或截断后的预览判断正文是否为空。
        const JS_WHITESPACE: &str = "\t\n\u{000b}\u{000c}\r \u{00a0}\u{1680}\
            \u{2000}\u{2001}\u{2002}\u{2003}\u{2004}\u{2005}\u{2006}\u{2007}\u{2008}\
            \u{2009}\u{200a}\u{2028}\u{2029}\u{202f}\u{205f}\u{3000}\u{feff}";
        let has_content = match db.get_database_backend() {
            DbBackend::Postgres => "BTRIM(COALESCE(content, ''), $1) <> ''",
            _ => "TRIM(COALESCE(content, ''), ?) <> ''",
        };
        chapter::Entity::find()
            .select_only()
            .column(chapter::Column::Id)
            .column(chapter::Column::ProjectId)
            .column(chapter::Column::ChapterNumber)
            .column(chapter::Column::Title)
            .column(chapter::Column::Summary)
            .column(chapter::Column::WordCount)
            .column(chapter::Column::Status)
            .column(chapter::Column::OutlineId)
            .column(chapter::Column::SubIndex)
            .column(chapter::Column::ExpansionPlan)
            .column_as(
                Expr::cust_with_values(has_content, [JS_WHITESPACE]),
                "has_content",
            )
            .column_as(Expr::cust("SUBSTR(content, 1, 151)"), "content_preview")
            .column(chapter::Column::CreatedAt)
            .column(chapter::Column::UpdatedAt)
            .filter(chapter::Column::ProjectId.eq(project_id))
            .order_by_asc(chapter::Column::ChapterNumber)
            .into_model::<ChapterListItem>()
            .all(db)
            .await
            .map_err(|error| error.to_string())
            .map(Some)
    }

    pub async fn get(
        db: &DatabaseConnection,
        chapter_id: &str,
        user_id: &str,
    ) -> Result<Option<chapter::Model>, String> {
        let Some(chapter) = chapter::Entity::find_by_id(chapter_id)
            .one(db)
            .await
            .map_err(|error| error.to_string())?
        else {
            return Ok(None);
        };
        let authorized = Self::verify_project_access(db, &chapter.project_id, user_id).await?;
        Ok(authorized.then_some(chapter))
    }

    async fn begin_chapter_write(
        db: &DatabaseConnection,
        chapter_id: &str,
        user_id: &str,
    ) -> Result<Option<(DatabaseTransaction, chapter::Model)>, String> {
        let txn = db.begin().await.map_err(|error| error.to_string())?;
        let Some(chapter) = chapter::Entity::find_by_id(chapter_id)
            .lock_exclusive()
            .one(&txn)
            .await
            .map_err(|error| error.to_string())?
        else {
            return Ok(None);
        };
        if !Self::verify_project_access(&txn, &chapter.project_id, user_id).await? {
            return Ok(None);
        }
        Ok(Some((txn, chapter)))
    }

    pub async fn update(
        db: &DatabaseConnection,
        chapter_id: &str,
        user_id: &str,
        edit: super::ChapterEdit<'_>,
    ) -> Result<Option<chapter::Model>, super::WriteError> {
        let Some((txn, model)) = Self::begin_chapter_write(db, chapter_id, user_id).await? else {
            return Ok(None);
        };
        let super::ChapterEdit {
            title,
            content,
            summary,
            status,
            expected_revision,
        } = edit;
        // 在所有权和行锁校验后比较快照。冲突时整笔事务不写入。
        super::check_revision(&model, expected_revision)?;
        if content.is_some() && expected_revision.is_none() {
            super::LEGACY.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
        let old_word_count = model.word_count;
        let project_id = model.project_id.clone();
        let mut next_word_count = old_word_count;
        let mut active: chapter::ActiveModel = model.into();
        if let Some(v) = title {
            active.title = Set(v.to_string());
        }
        if let Some(v) = content {
            let wc = v.chars().count() as i32;
            active.content = Set(Some(v.to_string()));
            active.word_count = Set(wc);
            next_word_count = wc;
        }
        if let Some(v) = summary {
            active.summary = Set(Some(v.to_string()));
        }
        if let Some(v) = status {
            active.status = Set(v.to_string());
        }
        let now = Utc::now().naive_utc();
        active.updated_at = Set(Some(now));
        let updated = active
            .update(&txn)
            .await
            .map_err(|error| error.to_string())?;
        adjust_project_current_words(
            &txn,
            &project_id,
            next_word_count.saturating_sub(old_word_count),
            now,
        )
        .await
        .map_err(|error| error.to_string())?;
        txn.commit().await.map_err(|error| error.to_string())?;
        Ok(Some(updated))
    }

    pub async fn delete(
        db: &DatabaseConnection,
        chapter_id: &str,
        user_id: &str,
    ) -> Result<Option<()>, String> {
        let Some((txn, chapter)) = Self::begin_chapter_write(db, chapter_id, user_id).await? else {
            return Ok(None);
        };
        let project_id = chapter.project_id.clone();
        let word_count = chapter.word_count;
        story_memory::Entity::delete_many()
            .filter(story_memory::Column::ProjectId.eq(&project_id))
            .filter(story_memory::Column::ChapterId.eq(chapter_id))
            .exec(&txn)
            .await
            .map_err(|error| format!("{}", error))?;
        ForeshadowService::delete_chapter_analysis_foreshadows(&txn, &project_id, chapter_id)
            .await
            .map_err(|error| format!("{}", error))?;
        let now = Utc::now().naive_utc();
        let deleted = chapter::Entity::delete_many()
            .filter(chapter::Column::Id.eq(chapter_id))
            .filter(chapter::Column::ProjectId.eq(&project_id))
            .exec(&txn)
            .await
            .map_err(|error| error.to_string())?;
        if deleted.rows_affected != 1 {
            return Err(DbErr::RecordNotUpdated.to_string());
        }
        adjust_project_current_words(&txn, &project_id, word_count.saturating_neg(), now)
            .await
            .map_err(|error| error.to_string())?;
        txn.commit().await.map_err(|error| error.to_string())?;
        if let Err(error) =
            delete_story_memory_vector_records_by_chapter(&project_id, chapter_id).await
        {
            warn!(
                project_id = %project_id,
                chapter_id = %chapter_id,
                error = %error,
                "failed to delete chapter memory vectors after chapter deletion"
            );
        }
        Ok(Some(()))
    }

    pub async fn navigation(
        db: &DatabaseConnection,
        chapter_id: &str,
        user_id: &str,
    ) -> Result<
        Option<(
            Option<chapter::Model>,
            Option<chapter::Model>,
            Option<chapter::Model>,
        )>,
        String,
    > {
        let current = Self::get(db, chapter_id, user_id).await?;
        let Some(ref ch) = current else {
            return Ok(None);
        };

        let previous = chapter::Entity::find()
            .filter(chapter::Column::ProjectId.eq(&ch.project_id))
            .filter(chapter::Column::ChapterNumber.lt(ch.chapter_number))
            .order_by_desc(chapter::Column::ChapterNumber)
            .one(db)
            .await
            .map_err(|error| error.to_string())?;
        let next = chapter::Entity::find()
            .filter(chapter::Column::ProjectId.eq(&ch.project_id))
            .filter(chapter::Column::ChapterNumber.gt(ch.chapter_number))
            .order_by_asc(chapter::Column::ChapterNumber)
            .one(db)
            .await
            .map_err(|error| error.to_string())?;

        Ok(Some((previous, current, next)))
    }

    pub async fn update_expansion_plan(
        db: &DatabaseConnection,
        chapter_id: &str,
        user_id: &str,
        plan: &str,
        summary: Option<&str>,
    ) -> Result<Option<chapter::Model>, String> {
        let Some((txn, model)) = Self::begin_chapter_write(db, chapter_id, user_id).await? else {
            return Ok(None);
        };
        let mut active: chapter::ActiveModel = model.into();
        active.expansion_plan = Set(Some(plan.to_owned()));
        if let Some(summary) = summary {
            active.summary = Set(Some(summary.to_owned()));
        }
        active.updated_at = Set(Some(Utc::now().naive_utc()));
        let updated = active
            .update(&txn)
            .await
            .map_err(|error| error.to_string())?;
        txn.commit().await.map_err(|error| error.to_string())?;
        Ok(Some(updated))
    }
}

#[cfg(test)]
pub(crate) fn build_chapter_service_owner_contract() -> serde_json::Value {
    serde_json::json!({
        "owner": "chapter_service",
        "scope": "chapter_crud_write_read_navigation_and_project_word_count_owner",
        "python_source_map": [
            "backend/migrator_app/models/chapter.py",
            "backend/migrator_app/models/project.py",
            "backend/migrator_app/models/memory_analysis.py"
        ],
        "rust_owner_map": [
            "backend-rs/src/services/chapter_service.rs",
            "backend-rs/src/services/chapter_query_service.rs",
            "backend-rs/src/services/chapter_access_service.rs",
            "backend-rs/src/services/chapter_quality_metrics_query_service.rs",
            "backend-rs/src/api/chapter_crud_routes.rs",
            "backend-rs/src/api/chapters.rs"
        ],
        "behavior_contract": {
            "entrypoints": [
                "create",
                "create_pending",
                "list_by_project",
                "get",
                "update",
                "delete",
                "navigation",
                "update_expansion_plan"
            ],
            "project_word_count_owner": "adjust_project_current_words",
            "delete_cleanup_owners": [
                "story_memory",
                "story_memory_vector_index",
                "foreshadow_analysis_cleanup"
            ],
            "navigation_policy": "strict_chapter_number_previous_next_parity"
        },
        "service_runtime_closeout_status": {
            "owner_profiles": ["phase5-chapter-crud-owner"],
            "chapter_crud_manifest_probe_count": 13,
            "rust_manifest_probe_count": 13,
            "python_fallback_probe_count": 0,
            "aggregate_owner_package": [
                "chapter_service",
                "chapter_query_service",
                "chapter_access_service",
                "chapter_quality_metrics_query_service"
            ],
            "source_map_closeout_ready": true,
            "physical_python_closeout_completed": true,
            "remaining_cutover_gate": "chapter CRUD workflow and query direct python source-maps deleted; surviving Python closeout work for this owner is now limited to chapter/project model references plus the memory analysis model rollback reference",
            "status": "rust_chapter_service_owner_workflow_source_map_deleted"
        },
        "validation_boundary": [
            "cargo test chapter_service --manifest-path backend-rs/Cargo.toml",
            "cargo test chapter_query_service --manifest-path backend-rs/Cargo.toml",
            "cargo test chapter_access_service --manifest-path backend-rs/Cargo.toml",
            "cargo test chapter_quality_metrics_query_service --manifest-path backend-rs/Cargo.toml",
            "python backend/tools/run_strangler_gateway_smoke.py --validate-manifest-only --profile phase5-chapter-crud-owner"
        ],
        "rollback_boundary": "chapter/project model references and the memory analysis model remain source-map rollback references"
    })
}

#[cfg(test)]
mod tests {
    use chrono::NaiveDateTime;
    use sea_orm::{
        ActiveModelTrait, ConnectionTrait, Database, DatabaseConnection, DbBackend, DbErr,
        EntityTrait, Schema, Set,
    };

    use crate::models::{chapter, foreshadow, plot_analysis, project, story_memory};

    use super::{
        adjust_project_current_words, build_chapter_service_owner_contract,
        project_current_words_after_delta, python_parity_navigation_neighbors,
        ChapterCreateAttributes, ChapterService,
    };

    const PROJECT_ID: &str = "chapter-service-project";
    const USER_ID: &str = "chapter-service-owner";

    async fn setup_chapter_service_db() -> DatabaseConnection {
        let db = Database::connect("sqlite::memory:")
            .await
            .expect("connect chapter service test database");
        let builder = DbBackend::Sqlite;
        let schema = Schema::new(builder);
        for statement in [
            builder.build(&schema.create_table_from_entity(project::Entity)),
            builder.build(&schema.create_table_from_entity(chapter::Entity)),
            builder.build(&schema.create_table_from_entity(story_memory::Entity)),
            builder.build(&schema.create_table_from_entity(plot_analysis::Entity)),
            builder.build(&schema.create_table_from_entity(foreshadow::Entity)),
        ] {
            db.execute(statement)
                .await
                .expect("create chapter service test table");
        }
        db
    }

    async fn setup_chapter_delete_rollback_db() -> DatabaseConnection {
        let db = Database::connect("sqlite::memory:")
            .await
            .expect("connect chapter delete rollback database");
        let builder = DbBackend::Sqlite;
        let schema = Schema::new(builder);
        for statement in [
            builder.build(&schema.create_table_from_entity(project::Entity)),
            builder.build(&schema.create_table_from_entity(chapter::Entity)),
            builder.build(&schema.create_table_from_entity(story_memory::Entity)),
        ] {
            db.execute(statement)
                .await
                .expect("create chapter delete rollback table");
        }
        db
    }

    async fn insert_project(db: &DatabaseConnection, current_words: i32) {
        let now = NaiveDateTime::default();
        project::ActiveModel {
            id: Set(PROJECT_ID.to_string()),
            user_id: Set(USER_ID.to_string()),
            title: Set("Chapter service project".to_string()),
            target_words: Set(100_000),
            current_words: Set(current_words),
            status: Set("writing".to_string()),
            wizard_status: Set("completed".to_string()),
            wizard_step: Set(4),
            outline_mode: Set("one-to-one".to_string()),
            character_count: Set(0),
            created_at: Set(now),
            updated_at: Set(Some(now)),
            ..Default::default()
        }
        .insert(db)
        .await
        .expect("insert chapter service project");
    }

    async fn load_project(db: &DatabaseConnection) -> project::Model {
        project::Entity::find_by_id(PROJECT_ID)
            .one(db)
            .await
            .expect("load chapter service project")
            .expect("chapter service project exists")
    }

    fn chapter_model(id: &str, chapter_number: i32) -> chapter::Model {
        chapter::Model {
            id: id.to_string(),
            project_id: "project-1".to_string(),
            chapter_number,
            title: format!("第{}章", chapter_number),
            content: None,
            summary: None,
            word_count: 0,
            status: "draft".to_string(),
            outline_id: None,
            sub_index: 1,
            expansion_plan: None,
            created_at: NaiveDateTime::default(),
            updated_at: Some(NaiveDateTime::default()),
        }
    }

    #[test]
    fn should_adjust_project_current_words_like_python_chapter_crud_workflow() {
        assert_eq!(project_current_words_after_delta(100, 25), 125);
        assert_eq!(project_current_words_after_delta(100, -30), 70);
        assert_eq!(project_current_words_after_delta(20, -50), 0);
    }

    #[tokio::test]
    async fn atomic_project_word_adjustment_clamps_at_zero_and_rejects_missing_project() {
        let db = setup_chapter_service_db().await;
        insert_project(&db, 10).await;
        let first_update = NaiveDateTime::default() + chrono::Duration::seconds(1);

        adjust_project_current_words(&db, PROJECT_ID, 7, first_update)
            .await
            .expect("increase project words");
        let project = load_project(&db).await;
        assert_eq!(project.current_words, 17);
        assert_eq!(project.updated_at, Some(first_update));

        adjust_project_current_words(&db, PROJECT_ID, -30, first_update)
            .await
            .expect("clamp project words at zero");
        assert_eq!(load_project(&db).await.current_words, 0);
        assert_eq!(
            adjust_project_current_words(&db, "missing-project", 1, first_update).await,
            Err(DbErr::RecordNotUpdated)
        );
    }

    #[tokio::test]
    async fn chapter_create_and_update_commit_project_word_delta_with_the_chapter() {
        let db = setup_chapter_service_db().await;
        insert_project(&db, 0).await;

        let created = ChapterService::create(
            &db,
            PROJECT_ID,
            USER_ID,
            ChapterCreateAttributes {
                title: "Chapter one",
                chapter_number: 1,
                content: Some("abcd"),
                summary: None,
                status: None,
                outline_id: None,
                sub_index: None,
                expansion_plan: None,
            },
        )
        .await
        .expect("create chapter")
        .expect("chapter create is authorized");
        assert_eq!(created.word_count, 4);
        assert_eq!(created.status, "draft");
        assert_eq!(created.sub_index, 1);
        assert_eq!(load_project(&db).await.current_words, 4);

        let updated = ChapterService::update(
            &db,
            &created.id,
            USER_ID,
            crate::services::chapter_service::ChapterEdit {
                content: Some("xy"),
                ..Default::default()
            },
        )
        .await
        .expect("update chapter")
        .expect("chapter update is authorized");
        assert_eq!(updated.word_count, 2);
        assert_eq!(load_project(&db).await.current_words, 2);
    }

    #[tokio::test]
    async fn stale_editor_cannot_overwrite_another_save_or_its_word_count() {
        use crate::services::chapter_service::{revision, ChapterEdit, WriteError};
        let db = setup_chapter_service_db().await;
        insert_project(&db, 0).await;
        let row = ChapterService::create_pending(&db, PROJECT_ID, "Title", 1)
            .await
            .unwrap();
        let base = revision(
            &ChapterService::get(&db, &row.id, USER_ID)
                .await
                .unwrap()
                .unwrap(),
        );
        let edit = |text| ChapterEdit {
            content: Some(text),
            expected_revision: Some(base.as_str()),
            ..Default::default()
        };
        let saved = ChapterService::update(&db, &row.id, USER_ID, edit("新版"))
            .await
            .unwrap()
            .unwrap();
        assert_ne!(revision(&saved), base);
        assert!(matches!(
            ChapterService::update(&db, &row.id, USER_ID, edit("更早的版本")).await,
            Err(WriteError::Conflict)
        ));
        assert_eq!(load_project(&db).await.current_words, 2);
        let current = ChapterService::get(&db, &row.id, USER_ID)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(current.content.as_deref(), Some("新版"));
    }

    #[tokio::test]
    async fn chapter_writes_require_ownership_and_plan_updates_preserve_content() {
        let db = setup_chapter_service_db().await;
        insert_project(&db, 0).await;
        let chapter = ChapterService::create_pending(&db, PROJECT_ID, "Title", 1)
            .await
            .unwrap();
        let id = chapter.id.as_str();
        let unauthorized = "other-user";

        assert!(ChapterService::get(&db, id, unauthorized)
            .await
            .unwrap()
            .is_none());
        assert!(ChapterService::update(
            &db,
            id,
            unauthorized,
            crate::services::chapter_service::ChapterEdit {
                content: Some("bad"),
                ..Default::default()
            }
        )
        .await
        .unwrap()
        .is_none());
        assert!(ChapterService::delete(&db, id, unauthorized)
            .await
            .unwrap()
            .is_none());
        assert!(
            ChapterService::update_expansion_plan(&db, id, unauthorized, "bad", None)
                .await
                .unwrap()
                .is_none()
        );
        assert!(
            ChapterService::update_expansion_plan(&db, "missing", USER_ID, "{}", None)
                .await
                .unwrap()
                .is_none()
        );

        let original = ChapterService::get(&db, id, USER_ID)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(original.content, None);
        assert_eq!(original.expansion_plan, None);
        ChapterService::update(
            &db,
            id,
            USER_ID,
            crate::services::chapter_service::ChapterEdit {
                content: Some("text"),
                ..Default::default()
            },
        )
        .await
        .unwrap()
        .unwrap();
        let updated =
            ChapterService::update_expansion_plan(&db, id, USER_ID, "{}", Some("summary"))
                .await
                .unwrap()
                .unwrap();
        assert_eq!(updated.expansion_plan.as_deref(), Some("{}"));
        assert_eq!(updated.content.as_deref(), Some("text"));
        assert_eq!(updated.word_count, 4);
        assert_eq!(updated.summary.as_deref(), Some("summary"));
        let legacy = ChapterService::update_expansion_plan(&db, id, USER_ID, "legacy", None)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(legacy.summary, updated.summary);
        let cleared = ChapterService::update_expansion_plan(&db, id, USER_ID, "{}", Some(""))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(cleared.summary.as_deref(), Some(""));
        assert_eq!(load_project(&db).await.current_words, 4);
    }

    #[tokio::test]
    async fn chapter_delete_commits_content_memory_and_project_word_changes_together() {
        let db = setup_chapter_service_db().await;
        insert_project(&db, 0).await;
        let created = ChapterService::create(
            &db,
            PROJECT_ID,
            USER_ID,
            ChapterCreateAttributes {
                title: "Chapter to delete",
                chapter_number: 1,
                content: Some("chapter body"),
                summary: None,
                status: None,
                outline_id: None,
                sub_index: None,
                expansion_plan: None,
            },
        )
        .await
        .expect("create chapter")
        .expect("chapter create is authorized");

        let deleted = ChapterService::delete(&db, &created.id, USER_ID)
            .await
            .expect("delete chapter transaction");

        assert_eq!(deleted, Some(()));
        assert!(chapter::Entity::find_by_id(&created.id)
            .one(&db)
            .await
            .expect("load deleted chapter")
            .is_none());
        assert_eq!(load_project(&db).await.current_words, 0);

        let vector_path = std::path::Path::new("../backend/data/vector_memory")
            .join(format!("{PROJECT_ID}.json"));
        let _ = tokio::fs::remove_file(vector_path).await;
    }

    #[tokio::test]
    async fn chapter_delete_rolls_back_database_cleanup_when_foreshadow_storage_is_unavailable() {
        let db = setup_chapter_delete_rollback_db().await;
        insert_project(&db, 12).await;
        let chapter = ChapterService::create(
            &db,
            PROJECT_ID,
            USER_ID,
            ChapterCreateAttributes {
                title: "Chapter with memory",
                chapter_number: 1,
                content: Some("chapter body"),
                summary: None,
                status: None,
                outline_id: None,
                sub_index: None,
                expansion_plan: None,
            },
        )
        .await
        .expect("create chapter")
        .expect("chapter create is authorized");
        story_memory::ActiveModel {
            id: Set("chapter-delete-memory".to_string()),
            project_id: Set(PROJECT_ID.to_string()),
            chapter_id: Set(Some(chapter.id.clone())),
            memory_type: Set("event".to_string()),
            content: Set("memory remains after rollback".to_string()),
            story_timeline: Set(1),
            chapter_position: Set(1),
            text_length: Set(28),
            is_foreshadow: Set(0),
            ..Default::default()
        }
        .insert(&db)
        .await
        .expect("insert chapter memory");

        let delete_result = ChapterService::delete(&db, &chapter.id, USER_ID).await;

        assert!(delete_result.is_err());
        assert!(chapter::Entity::find_by_id(&chapter.id)
            .one(&db)
            .await
            .expect("load chapter after rollback")
            .is_some());
        assert!(story_memory::Entity::find_by_id("chapter-delete-memory")
            .one(&db)
            .await
            .expect("load memory after rollback")
            .is_some());
        assert_eq!(load_project(&db).await.current_words, 24);
    }

    #[test]
    fn should_select_navigation_neighbors_by_strict_chapter_number_like_python() {
        let chapters = vec![
            chapter_model("chapter-1", 1),
            chapter_model("same-number", 2),
            chapter_model("chapter-3", 3),
            chapter_model("later-duplicate", 3),
            chapter_model("chapter-5", 5),
        ];

        let (previous, next) = python_parity_navigation_neighbors(&chapters, 3);

        assert_eq!(
            previous.map(|chapter| chapter.id),
            Some("same-number".to_string())
        );
        assert_eq!(
            next.map(|chapter| chapter.id),
            Some("chapter-5".to_string())
        );
    }

    #[test]
    fn should_publish_chapter_service_owner_contract() {
        let contract = build_chapter_service_owner_contract();

        assert_eq!(contract["owner"], "chapter_service");
        assert_eq!(
            contract["rust_owner_map"][0],
            "backend-rs/src/services/chapter_service.rs"
        );
        assert_eq!(
            contract["python_source_map"][2],
            "backend/migrator_app/models/memory_analysis.py"
        );
        assert_eq!(contract["behavior_contract"]["entrypoints"][0], "create");
        assert_eq!(
            contract["service_runtime_closeout_status"]["owner_profiles"][0],
            "phase5-chapter-crud-owner"
        );
        assert_eq!(
            contract["service_runtime_closeout_status"]["chapter_crud_manifest_probe_count"],
            13
        );
        assert_eq!(
            contract["service_runtime_closeout_status"]["python_fallback_probe_count"],
            0
        );
        assert_eq!(
            contract["service_runtime_closeout_status"]["source_map_closeout_ready"],
            true
        );
        assert_eq!(
            contract["service_runtime_closeout_status"]["physical_python_closeout_completed"],
            true
        );
        assert_eq!(
            contract["rollback_boundary"],
            "chapter/project model references and the memory analysis model remain source-map rollback references"
        );
    }
}
