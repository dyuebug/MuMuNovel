pub(crate) mod persistence_owner;
#[cfg(test)]
pub(crate) use persistence_owner::build_generated_history_payload;
#[cfg(test)]
pub(crate) use persistence_owner::persist_single_generation_generated_result;
pub(crate) use persistence_owner::{
    build_applied_chapter_generation_history_active_model,
    build_chapter_generation_history_persistence_owner_contract,
    build_single_generation_candidate_draft_attempt_active_model, chapter_snapshot_condition,
    persist_applied_chapter_content, persist_single_generation_candidate_draft_attempt,
    validated_generation_payload, AppliedChapterGenerationHistoryContext,
    AppliedChapterPersistenceContext, AppliedChapterPersistenceError,
    SINGLE_GENERATION_BUSINESS_DATA_CHANGED_ERROR,
};

#[cfg(test)]
mod tests {
    use super::{
        build_chapter_generation_history_persistence_owner_contract,
        persist_single_generation_generated_result,
        persistence_owner::persist_single_generation_generated_result_with_contract_and_audit,
        SINGLE_GENERATION_BUSINESS_DATA_CHANGED_ERROR,
    };
    use crate::ai::execution_trace::{
        AIExecutionOutcome, AIExecutionTraceV1, AI_EXECUTION_TRACE_SCHEMA_VERSION,
    };
    use crate::models::{chapter, chapter_draft_attempt, generation_history, project};
    use crate::services::chapters::generation::runtime::GeneratedChapterResult;
    use crate::services::generation::contract::{
        build_generation_contract_snapshot, read_generation_contract_history_summary,
        GenerationIntentKind, GenerationIntentV1, GenerationTarget, StoryPacketV1,
        GENERATION_CONTRACT_SCHEMA_VERSION,
    };
    use crate::services::generation::execution_audit::{
        build_generation_execution_audit, read_generation_execution_audit,
        GENERATION_EXECUTION_AUDIT_SCHEMA_VERSION,
    };
    use crate::services::generation::role_model_policy::{
        GenerationRole, ModelSelectionSource, ResolvedRoleModelPolicyV1,
        ROLE_MODEL_POLICY_SCHEMA_VERSION,
    };
    use sea_orm::{
        ActiveModelTrait, ConnectionTrait, Database, EntityTrait, IntoActiveModel, Schema, Set,
    };
    use serde_json::json;

    fn build_chapter() -> chapter::Model {
        chapter::Model {
            id: "chapter-history-1".to_string(),
            project_id: "project-history-1".to_string(),
            title: "历史章节".to_string(),
            chapter_number: 3,
            content: Some("上一版正文".to_string()),
            summary: None,
            expansion_plan: None,
            status: "writing".to_string(),
            word_count: 12,
            outline_id: None,
            sub_index: 0,
            created_at: test_datetime("2026-08-10T08:00:00"),
            updated_at: Some(test_datetime("2026-08-10T08:00:00")),
        }
    }

    fn test_datetime(value: &str) -> chrono::NaiveDateTime {
        chrono::NaiveDateTime::parse_from_str(value, "%Y-%m-%dT%H:%M:%S")
            .expect("valid test datetime")
    }

    async fn create_persistence_tables(db: &sea_orm::DatabaseConnection) {
        let schema = Schema::new(db.get_database_backend());
        let builder = db.get_database_backend();
        for statement in [
            builder.build(&schema.create_table_from_entity(project::Entity)),
            builder.build(&schema.create_table_from_entity(chapter::Entity)),
            builder.build(&schema.create_table_from_entity(generation_history::Entity)),
            builder.build(&schema.create_table_from_entity(chapter_draft_attempt::Entity)),
        ] {
            db.execute(statement)
                .await
                .expect("create persistence test table");
        }
    }

    async fn insert_project(db: &sea_orm::DatabaseConnection) {
        let now = test_datetime("2026-08-10T08:00:00");
        project::ActiveModel {
            id: Set("project-history-1".to_string()),
            user_id: Set("history-owner".to_string()),
            title: Set("History project".to_string()),
            target_words: Set(100_000),
            current_words: Set(12),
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
        .expect("insert persistence test project");
    }

    async fn load_project_current_words(db: &sea_orm::DatabaseConnection) -> i32 {
        project::Entity::find_by_id("project-history-1")
            .one(db)
            .await
            .expect("load persistence test project")
            .expect("persistence test project exists")
            .current_words
    }

    #[tokio::test]
    async fn batch_commit_is_atomic_and_recoverable() {
        assert_batch_commit(Database::connect("sqlite::memory:").await.unwrap()).await;
    }

    #[tokio::test]
    #[ignore = "requires a fresh isolated PostgreSQL database"]
    async fn postgres_batch_commit_is_atomic_and_recoverable() {
        assert_batch_commit(
            Database::connect(std::env::var("MUMU_R3_POSTGRES_URL").unwrap())
                .await
                .unwrap(),
        )
        .await;
    }

    async fn assert_batch_commit(db: sea_orm::DatabaseConnection) {
        use super::persistence_owner::persist_generation_attempt;
        use crate::models::batch_generation_task as task;
        use crate::services::chapters::batch_generation::runtime_state::chapter_commit::{
            restore, ChapterAttempt, CHANGED, STALE,
        };
        use crate::services::chapters::generation::GenerationAttempt;
        create_persistence_tables(&db).await;
        crate::services::chapters::test_support::create_task_tables(&db).await;
        insert_project(&db).await;
        let chapter = build_chapter();
        chapter
            .clone()
            .into_active_model()
            .insert(&db)
            .await
            .unwrap();
        let started = test_datetime("2026-08-11T08:00:00");
        let mut row = task::ActiveModel {
            id: Set("batch".into()),
            user_id: Set("history-owner".into()),
            project_id: Set(chapter.project_id.clone()),
            current_chapter_id: Set(Some(chapter.id.clone())),
            chapter_ids: Set(json!([chapter.id, "second"])),
            start_chapter_number: Set(3),
            chapter_count: Set(2),
            total_chapters: Set(2),
            completed_chapters: Set(0),
            enable_analysis: Set(true),
            failed_chapters: Set(json!([])),
            max_retries: Set(2),
            current_retry_count: Set(0),
            status: Set("cancelled".into()),
            started_at: Set(Some(started)),
            target_word_count: Set(1000),
            ..Default::default()
        }
        .insert(&db)
        .await
        .unwrap()
        .into_active_model();
        let attempt = ChapterAttempt {
            task_id: "batch",
            user_id: "history-owner",
            chapter_id: &chapter.id,
            started_at: Some(started),
            completed: 0,
            retry: 0,
            analysis: None,
        };
        let result = GeneratedChapterResult {
            chapter_id: chapter.id.clone(),
            chapter_number: 3,
            title: chapter.title.clone(),
            content: "新正文".into(),
            word_count: 18,
            chapter_status: "completed".into(),
            ..Default::default()
        };
        let save = || {
            persist_generation_attempt(
                &db,
                &chapter,
                "prompt".into(),
                result.clone(),
                None,
                None,
                GenerationAttempt::Batch(&attempt),
            )
        };
        let single = |started_at| {
            let run =
                crate::services::chapters::single_generation::runtime_state::SingleGenerationRun {
                    project_id: chapter.project_id.clone(),
                    task_id: "batch".into(),
                    user_id: "history-owner".into(),
                    chapter_id: chapter.id.clone(),
                    started_at,
                };
            let (db, chapter, result) = (&db, &chapter, result.clone());
            async move {
                persist_generation_attempt(
                    db,
                    chapter,
                    "late".into(),
                    result,
                    None,
                    None,
                    GenerationAttempt::Single(&run, None),
                )
                .await
                .unwrap_err()
            }
        };
        assert_eq!(single(started).await, "single_chapter_attempt_superseded");
        assert_eq!(save().await.unwrap_err(), STALE);
        row.status = Set("running".into());
        row.update(&db).await.unwrap();
        assert_eq!(
            single(started - chrono::Duration::seconds(1)).await,
            "single_chapter_attempt_superseded"
        );
        assert!(generation_history::Entity::find()
            .all(&db)
            .await
            .unwrap()
            .is_empty());
        let old = ChapterAttempt {
            started_at: None,
            ..attempt
        };
        assert_eq!(
            persist_generation_attempt(
                &db,
                &chapter,
                "old".into(),
                result.clone(),
                None,
                None,
                GenerationAttempt::Batch(&old)
            )
            .await
            .unwrap_err(),
            STALE
        );
        let mut owner: project::ActiveModel = project::Entity::find_by_id(&chapter.project_id)
            .one(&db)
            .await
            .unwrap()
            .unwrap()
            .into();
        owner.user_id = Set("other-owner".into());
        let mut owner: project::ActiveModel = owner.update(&db).await.unwrap().into();
        assert_eq!(save().await.unwrap_err(), CHANGED);
        assert_eq!(
            chapter::Entity::find_by_id(&chapter.id)
                .one(&db)
                .await
                .unwrap()
                .unwrap()
                .content,
            chapter.content
        );
        assert!(generation_history::Entity::find()
            .one(&db)
            .await
            .unwrap()
            .is_none());
        assert!(crate::models::batch_generation_snapshot::Entity::find()
            .one(&db)
            .await
            .unwrap()
            .is_none());
        owner.user_id = Set(attempt.user_id.into());
        owner.update(&db).await.unwrap();
        assert_eq!(load_project_current_words(&db).await, 12);
        if db.get_database_backend() == sea_orm::DatabaseBackend::Sqlite {
            db.execute_unprepared("CREATE TRIGGER reject_commit BEFORE INSERT ON batch_generation_snapshots BEGIN SELECT RAISE(ABORT,'reject_commit'); END").await.unwrap();
            assert!(save().await.unwrap_err().contains("reject_commit"));
            assert_eq!(load_project_current_words(&db).await, 12);
            assert!(generation_history::Entity::find()
                .all(&db)
                .await
                .unwrap()
                .is_empty());
            assert_eq!(
                chapter::Entity::find_by_id(&chapter.id)
                    .one(&db)
                    .await
                    .unwrap()
                    .unwrap()
                    .content,
                chapter.content
            );
            db.execute_unprepared("DROP TRIGGER reject_commit")
                .await
                .unwrap();
        }
        let (a, b) = tokio::join!(save(), save());
        assert_ne!(a.is_ok(), b.is_ok(), "{a:?} {b:?}");
        // 模拟事务提交后、分析和任务完成前退出。再次加载只能读取已提交的正文。
        let mut saved = chapter::Entity::find_by_id(&chapter.id)
            .one(&db)
            .await
            .unwrap()
            .unwrap();
        let snapshot = crate::services::chapters::generation::runtime::snapshot_persistence_owner::load_chapter_generation_snapshot(&db, "batch").await.unwrap();
        let recovered = restore(&db, attempt.task_id, snapshot.as_ref(), &saved)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(recovered.content, "新正文");
        assert_eq!(load_project_current_words(&db).await, 18);
        assert_eq!(
            generation_history::Entity::find()
                .all(&db)
                .await
                .unwrap()
                .len(),
            1
        );
        saved.content = Some("用户已编辑".into());
        assert_eq!(
            restore(&db, attempt.task_id, snapshot.as_ref(), &saved)
                .await
                .unwrap_err(),
            CHANGED
        );
        saved.content = Some(recovered.content);
        let mut corrupt: generation_history::ActiveModel = generation_history::Entity::find()
            .one(&db)
            .await
            .unwrap()
            .unwrap()
            .into();
        corrupt.generated_content = Set(Some("invalid".into()));
        corrupt.update(&db).await.unwrap();
        assert_eq!(
            restore(&db, attempt.task_id, snapshot.as_ref(), &saved)
                .await
                .unwrap_err(),
            CHANGED
        );
    }

    #[tokio::test]
    async fn should_persist_single_generation_generated_result_history_and_chapter_update() {
        let db = Database::connect("sqlite::memory:")
            .await
            .expect("in-memory sqlite");
        create_persistence_tables(&db).await;
        insert_project(&db).await;

        let chapter_model = build_chapter();
        chapter::Entity::insert(chapter_model.clone().into_active_model())
            .exec(&db)
            .await
            .expect("insert chapter");

        let result = GeneratedChapterResult {
            chapter_id: "chapter-history-1".to_string(),
            chapter_number: 3,
            title: "历史章节".to_string(),
            content: "新的章节正文".to_string(),
            word_count: 18,
            saved_word_count: 18,
            chapter_status: "completed".to_string(),
            content_applied: true,
            attempt_state: "applied".to_string(),
            quality_metrics: Some(json!({
                "quality_gate": {
                    "decision": "continue"
                }
            })),
            ..Default::default()
        };

        let persisted = persist_single_generation_generated_result(
            &db,
            &chapter_model,
            "prompt-body".to_string(),
            result,
        )
        .await
        .expect("persist generated result");

        assert_eq!(persisted.saved_word_count, 18);

        let updated_chapter = chapter::Entity::find_by_id("chapter-history-1")
            .one(&db)
            .await
            .expect("load chapter")
            .expect("chapter exists");
        assert_eq!(updated_chapter.content.as_deref(), Some("新的章节正文"));
        assert_eq!(updated_chapter.status, "completed");
        assert_eq!(load_project_current_words(&db).await, 18);

        let histories = generation_history::Entity::find()
            .all(&db)
            .await
            .expect("load histories");
        assert_eq!(histories.len(), 1);
        assert_eq!(histories[0].model.as_deref(), Some("chapter_generation_v1"));
        let history_payload: serde_json::Value = serde_json::from_str(
            histories[0]
                .generated_content
                .as_deref()
                .expect("generated content"),
        )
        .expect("parse generated history payload");
        assert_eq!(history_payload["attempt_state"], "applied");
        assert!(history_payload.get("story_packet").is_none());
        assert_eq!(
            read_generation_contract_history_summary(&history_payload)
                .expect("read legacy history summary"),
            None
        );

        let attempts = chapter_draft_attempt::Entity::find()
            .all(&db)
            .await
            .expect("load draft attempts");
        assert!(attempts.is_empty());
    }

    #[tokio::test]
    async fn should_persist_single_generation_generated_result_history_and_draft_attempt_for_retry()
    {
        let db = Database::connect("sqlite::memory:")
            .await
            .expect("in-memory sqlite");
        create_persistence_tables(&db).await;
        insert_project(&db).await;

        let chapter_model = build_chapter();
        chapter::Entity::insert(chapter_model.clone().into_active_model())
            .exec(&db)
            .await
            .expect("insert chapter");

        let result = GeneratedChapterResult {
            chapter_id: "chapter-history-1".to_string(),
            chapter_number: 3,
            title: "历史章节".to_string(),
            content: "候选正文需要继续修复".to_string(),
            word_count: 18,
            chapter_status: "draft".to_string(),
            content_applied: false,
            provisional_draft_saved: true,
            attempt_state: "retry".to_string(),
            quality_metrics: Some(json!({
                "quality_gate": {
                    "decision": "auto_repair",
                    "summary": "建议继续修复"
                }
            })),
            quality_gate_action: Some("retry".to_string()),
            quality_gate_message: Some("建议继续修复".to_string()),
            ..Default::default()
        };

        let persisted = persist_single_generation_generated_result(
            &db,
            &chapter_model,
            "prompt-body".to_string(),
            result,
        )
        .await
        .expect("persist retry result");

        assert_eq!(persisted.saved_word_count, 18);
        assert_eq!(
            persisted.candidate_draft.as_ref().expect("candidate draft")["quality_gate_action"],
            "retry"
        );

        let histories = generation_history::Entity::find()
            .all(&db)
            .await
            .expect("load histories");
        assert_eq!(histories.len(), 1);
        assert!(histories[0]
            .generated_content
            .as_deref()
            .expect("generated content")
            .contains("\"attempt_state\":\"retry\""));

        let attempts = chapter_draft_attempt::Entity::find()
            .all(&db)
            .await
            .expect("load draft attempts");
        assert_eq!(attempts.len(), 1);
        assert_eq!(attempts[0].attempt_state, "retry");
        assert_eq!(attempts[0].quality_gate_action.as_deref(), Some("retry"));
        assert_eq!(load_project_current_words(&db).await, 18);
    }

    #[tokio::test]
    async fn should_persist_generation_contract_and_execution_audit_without_sensitive_fields() {
        let db = Database::connect("sqlite::memory:")
            .await
            .expect("in-memory sqlite");
        create_persistence_tables(&db).await;
        insert_project(&db).await;

        let chapter_model = build_chapter();
        chapter::Entity::insert(chapter_model.clone().into_active_model())
            .exec(&db)
            .await
            .expect("insert chapter");

        let target = GenerationTarget::chapter("project-history-1", "chapter-history-1");
        let packet = StoryPacketV1::new("project-history-1", target.clone());
        let intent = GenerationIntentV1::new(GenerationIntentKind::ChapterReview, target.clone());
        let snapshot =
            build_generation_contract_snapshot(packet, intent).expect("build review contract");
        let expected_digest = snapshot.input_digest.clone();
        let resolved_policy = ResolvedRoleModelPolicyV1 {
            role: GenerationRole::Writer,
            policy_schema_version: ROLE_MODEL_POLICY_SCHEMA_VERSION.to_string(),
            policy_digest: "policy-digest".to_string(),
            requested_provider: Some("openai".to_string()),
            requested_model: Some("requested-model".to_string()),
            resolved_provider: "openai".to_string(),
            resolved_model: "resolved-model".to_string(),
            provider_source: ModelSelectionSource::GlobalSettings,
            model_source: ModelSelectionSource::RoleOverride,
        };
        let execution = AIExecutionTraceV1 {
            schema_version: AI_EXECUTION_TRACE_SCHEMA_VERSION.to_string(),
            requested_provider: "openai".to_string(),
            requested_model: "resolved-model".to_string(),
            actual_provider: "openai".to_string(),
            actual_model: "resolved-model".to_string(),
            outcome: AIExecutionOutcome::Succeeded,
            fallbacks: Vec::new(),
            endpoint_summary: None,
        };
        let audit = build_generation_execution_audit(&resolved_policy, &execution)
            .expect("build generation execution audit");
        let result = GeneratedChapterResult {
            chapter_id: "chapter-history-1".to_string(),
            chapter_number: 3,
            title: "历史章节".to_string(),
            content: "审校后的章节正文".to_string(),
            word_count: 20,
            saved_word_count: 20,
            chapter_status: "completed".to_string(),
            content_applied: true,
            attempt_state: "applied".to_string(),
            quality_metrics: Some(json!({
                "quality_gate": {
                    "decision": "continue"
                }
            })),
            candidate_gateway_metadata: Some(json!({
                "candidate_count": 2,
                "selected_candidate_index": 1
            })),
            ..Default::default()
        };

        persist_single_generation_generated_result_with_contract_and_audit(
            &db,
            &chapter_model,
            "review-prompt-body".to_string(),
            result,
            Some(&snapshot),
            Some(&audit),
        )
        .await
        .expect("persist generated result with contract");

        let history = generation_history::Entity::find()
            .one(&db)
            .await
            .expect("load history")
            .expect("history exists");
        let payload: serde_json::Value = serde_json::from_str(
            history
                .generated_content
                .as_deref()
                .expect("generated content"),
        )
        .expect("parse generated history payload");
        let summary = read_generation_contract_history_summary(&payload)
            .expect("read contract history summary")
            .expect("contract history summary exists");
        let persisted_audit = read_generation_execution_audit(&payload)
            .expect("read generation execution audit")
            .expect("generation execution audit exists");

        assert_eq!(summary.schema_version, GENERATION_CONTRACT_SCHEMA_VERSION);
        assert_eq!(summary.intent_kind, GenerationIntentKind::ChapterReview);
        assert_eq!(summary.target, target);
        assert_eq!(summary.input_digest, expected_digest);
        assert_eq!(
            persisted_audit.schema_version,
            GENERATION_EXECUTION_AUDIT_SCHEMA_VERSION
        );
        assert_eq!(persisted_audit.role, GenerationRole::Writer);
        assert_eq!(persisted_audit.policy_digest, "policy-digest");
        assert_eq!(persisted_audit.actual_model, "resolved-model");
        assert_eq!(
            payload["quality_metrics"]["quality_gate"]["decision"],
            "continue"
        );
        assert_eq!(payload["candidate_gateway"]["candidate_count"], 2);
        assert_eq!(payload["attempt_state"], "applied");
        assert_eq!(payload["content_applied"], true);
        assert_eq!(load_project_current_words(&db).await, 20);

        let summary_json = serde_json::to_string(
            payload
                .get("story_packet")
                .expect("story packet history summary"),
        )
        .expect("serialize story packet history summary")
        .to_ascii_lowercase();
        for sensitive_field in ["api_key", "authorization", "provider", "model", "prompt"] {
            assert!(
                !summary_json.contains(sensitive_field),
                "history summary must not contain sensitive field {sensitive_field}"
            );
        }
        let payload_json = serde_json::to_string(&payload).expect("serialize history payload");
        for secret in [
            "review-prompt-body",
            "authorization",
            "api_key",
            "https://secret.example",
        ] {
            assert!(
                !payload_json.to_ascii_lowercase().contains(secret),
                "history payload must not contain secret {secret}"
            );
        }
    }

    #[tokio::test]
    async fn should_reject_stale_candidate_commit_and_roll_back_all_generation_writes() {
        let db = Database::connect("sqlite::memory:")
            .await
            .expect("in-memory sqlite");
        create_persistence_tables(&db).await;
        insert_project(&db).await;

        let generation_start_snapshot = build_chapter();
        chapter::Entity::insert(generation_start_snapshot.clone().into_active_model())
            .exec(&db)
            .await
            .expect("insert chapter");

        let mut concurrent_edit = generation_start_snapshot.clone().into_active_model();
        concurrent_edit.content = Set(Some("生成期间人工修改的正文".to_string()));
        concurrent_edit.word_count = Set(14);
        concurrent_edit.status = Set("editing".to_string());
        concurrent_edit.updated_at = Set(Some(test_datetime("2026-08-10T08:05:00")));
        concurrent_edit
            .update(&db)
            .await
            .expect("persist concurrent chapter edit");

        let result = GeneratedChapterResult {
            chapter_id: generation_start_snapshot.id.clone(),
            chapter_number: generation_start_snapshot.chapter_number,
            title: generation_start_snapshot.title.clone(),
            content: "已过期的候选正文".to_string(),
            word_count: 18,
            chapter_status: "draft".to_string(),
            content_applied: false,
            provisional_draft_saved: true,
            attempt_state: "retry".to_string(),
            ..Default::default()
        };

        let error = persist_single_generation_generated_result(
            &db,
            &generation_start_snapshot,
            "stale-prompt".to_string(),
            result,
        )
        .await
        .expect_err("stale generation commit must fail");

        assert_eq!(error, SINGLE_GENERATION_BUSINESS_DATA_CHANGED_ERROR);
        let chapter = chapter::Entity::find_by_id(&generation_start_snapshot.id)
            .one(&db)
            .await
            .expect("load chapter")
            .expect("chapter exists");
        assert_eq!(chapter.content.as_deref(), Some("生成期间人工修改的正文"));
        assert_eq!(chapter.word_count, 14);
        assert_eq!(chapter.status, "editing");
        assert_eq!(
            generation_history::Entity::find()
                .all(&db)
                .await
                .expect("load histories")
                .len(),
            0
        );
        assert_eq!(
            chapter_draft_attempt::Entity::find()
                .all(&db)
                .await
                .expect("load draft attempts")
                .len(),
            0
        );
    }

    #[test]
    fn should_publish_chapter_generation_history_persistence_owner_contract() {
        let contract = build_chapter_generation_history_persistence_owner_contract();

        assert_eq!(
            contract["owner"],
            "chapter_generation_history_persistence_service"
        );
        assert_eq!(
            contract["behavior_contract"]["history_model"],
            "chapter_generation_v1"
        );
        assert_eq!(
            contract["behavior_contract"]["persistence_steps"][0],
            "chapter_update_when_content_applied_or_provisional_draft_saved"
        );
        assert_eq!(
            contract["active_consumers"][0],
            "chapter_generation_runtime_service"
        );
    }
}
