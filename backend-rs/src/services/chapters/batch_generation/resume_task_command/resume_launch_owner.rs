use sea_orm::{DatabaseConnection, EntityTrait};
use serde_json::{json, Value};

use crate::models::{batch_generation_snapshot, chapter};
use crate::services::chapters::access::{
    load_accessible_chapters_for_generation, LoadAccessibleChapterForGenerationError,
};
use crate::services::chapters::batch_generation::runtime_state::{
    dispatch_batch_generation_runtime, prepare_batch_generation_resume_restored_runtime_state,
    BatchGenerationExecutionInput, BatchGenerationPersistedRuntimeContext,
    BatchGenerationResumeResetPersistencePlan, PreparedBatchGenerationResumeRuntimeLaunch,
    PreparedSingleChapterResumeRuntimeLaunch, QueuedGeneration,
    RestoredResumeRuntimeStateProjection, ResumeBatchGenerationCommandState,
    ResumeExecutionSelection,
};
use crate::services::chapters::candidate::route_gateway::ChapterCandidateRouteGatewayConfig;
use crate::services::chapters::generation::execution_contract::normalize_chapter_generation_target_word_count;
use crate::services::chapters::single_generation::prepare::{
    check_chapter_generation_prerequisites, load_single_chapter_generation_target,
    PrepareSingleChapterGenerationRequestError, SingleChapterGenerationTarget,
};
use crate::services::chapters::single_generation::runtime_state::{
    chapter_commit as single_commit, SingleGenerationRuntimeLaunchInput,
    SingleGenerationRuntimeLifecyclePlan,
};
use crate::services::workflows::business_checkpoint::{
    validate_business_checkpoint_idempotency_key, BusinessCheckpointOutputReferenceV1,
    BusinessCheckpointRead,
};

use super::ResumeBatchGenerationDomainError;

#[derive(Debug, Clone)]
pub(crate) struct BatchGenerationResumeLaunchPersistencePlan {
    dispatch_plan: ResumeExecutionDispatchPlan,
    reset_persistence_plan: BatchGenerationResumeResetPersistencePlan,
    response_payload: Value,
    single_generation_gateway_config: ChapterCandidateRouteGatewayConfig,
}

pub(crate) fn build_batch_generation_resume_launch_owner_contract() -> Value {
    json!({
        "owner": "chapter_batch_generation_resume_task_command_service::resume_launch_owner",
        "scope": "resume_execution_eligibility_validated_dispatch_plan_reset_persistence_and_response_projection",
        "python_source_map": [],
        "rust_owner_map": [
            "backend-rs/src/services/chapters/batch_generation/resume_task_command.rs",
            "backend-rs/src/services/chapters/batch_generation/resume_task_command/resume_launch_owner.rs",
            "backend-rs/src/services/chapters/batch_generation/runtime_state.rs",
            "backend-rs/src/services/chapters/single_generation/runtime_state.rs",
            "backend-rs/src/api/chapters/batch_generation.rs",
            "backend-rs/src/api/system/health.rs"
        ],
        "behavior_contract": {
            "resume_launch_entrypoints": [
                "BatchGenerationResumeLaunchPersistencePlan::new",
                "BatchGenerationResumeLaunchPersistencePlan::prepare",
                "BatchGenerationResumeLaunchPersistencePlan::prepare_from_validated_execution",
                "BatchGenerationResumeLaunchPersistencePlan::persist_and_dispatch"
            ],
            "execution_selection_entrypoints": [
                "ResumeExecutionEligibilityPlan::from_command_state",
                "ResumeExecutionEligibilityPlan::validate_access_and_prerequisites",
                "ValidatedResumeExecutionPlan::from_command_state",
                "ResumeExecutionDispatchPlan::from_validated_execution",
                "ResumeExecutionDispatchPlan::dispatch"
            ],
            "runtime_restore_entrypoints": [
                "prepare_batch_generation_resume_restored_runtime_state",
                "prepare_batch_generation_resume",
                "prepare_owned_batch_generation_resume",
                "resume_owned_batch_generation_task_command"
            ],
            "response_projection_entrypoints": [
                "BatchGenerationResumeResetPersistencePlan::into_resume_response_payload"
            ],
            "dispatch_contract": {
                "single_dispatch_owner": "SingleGenerationRuntimeLifecyclePlan::from_runtime_launch_with_gateway_config",
                "batch_dispatch_owner": "dispatch_batch_generation_runtime",
                "reset_first_contract": "reset persistence must commit before launch dispatch",
                "gateway_contract": "single-generation gateway config is preserved across both single and batch resume dispatch paths"
            },
            "domain_error_surface": [
                "InvalidStatus",
                "NoResumableChaptersFound",
                "NoChaptersLeftToResume",
                "SingleChapterUnavailable",
                "ChaptersUnavailable",
                "PrerequisitesBlocked",
                "UnsupportedBusinessCheckpoint",
                "InvalidBusinessCheckpoint",
                "BusinessCheckpointInputDigestMismatch",
                "BusinessCheckpointOutputMissing",
                "BusinessCheckpointOutputEmpty",
                "BusinessCheckpointOutputOutOfScope",
                "Internal"
            ]
        },
        "active_consumers": [
            "chapter_batch_generation_resume_task_command_service",
            "chapter_batch_generation::resume_batch_generation",
            "chapter_batch_generation_runtime_state_service",
            "chapter_single_generation_runtime_state_service",
            "chapter-batch-generation-active-gateway-smoke-rust"
        ],
        "validation_boundary": [
            "cargo test chapter_batch_generation_resume_task_command_service",
            "cargo test api::system::health",
            "cargo check"
        ],
        "rollback_boundary": {
            "runtime_knob": "python_candidate_executor_fallback",
            "source_map_policy": "batch_generation_resume_launch_owner_is_rust_only_and_surviving_resume_dispatch_response_surfaces_are_tracked_by_external_runtime_contracts",
            "runtime_state_keys": [
                "batch_request_runtime_state",
                "active_story_repair_payload",
                "quality_metrics_history",
                "quality_metrics_summary",
                "latest_quality_metrics",
                "quality_history_context",
                "resumed_from_batch_id",
                "candidate_gateway"
            ],
            "delete_or_freeze_requires": "same_round_rollback_policy_and_active_resume_route_smoke"
        }
    })
}

pub(super) fn map_single_chapter_resume_validation_error(
    error: PrepareSingleChapterGenerationRequestError,
) -> ResumeBatchGenerationDomainError {
    match error {
        PrepareSingleChapterGenerationRequestError::Chapter(
            LoadAccessibleChapterForGenerationError::ChapterNotFound,
        ) => ResumeBatchGenerationDomainError::SingleChapterUnavailable(
            "Chapter not found".to_string(),
        ),
        PrepareSingleChapterGenerationRequestError::Chapter(
            LoadAccessibleChapterForGenerationError::ChapterNotFoundOrAccessDenied,
        ) => ResumeBatchGenerationDomainError::SingleChapterUnavailable(
            "Chapter not found or access denied".to_string(),
        ),
        PrepareSingleChapterGenerationRequestError::Chapter(
            LoadAccessibleChapterForGenerationError::Internal(detail),
        )
        | PrepareSingleChapterGenerationRequestError::Config(detail)
        | PrepareSingleChapterGenerationRequestError::Internal(detail) => {
            ResumeBatchGenerationDomainError::Internal(detail)
        }
        PrepareSingleChapterGenerationRequestError::PrerequisitesBlocked(detail) => {
            ResumeBatchGenerationDomainError::PrerequisitesBlocked(detail)
        }
        // 此阶段只做请求校验，容量由恢复事务检查并单独映射为 429。
        _ => ResumeBatchGenerationDomainError::Internal(
            "Unexpected single chapter resume validation request error".to_string(),
        ),
    }
}

pub(super) fn map_prepare_resume_runtime_state_error(
    error: crate::services::chapters::batch_generation::runtime_state::PrepareBatchGenerationResumeRuntimeStateError,
) -> ResumeBatchGenerationDomainError {
    match error {
        crate::services::chapters::batch_generation::runtime_state::PrepareBatchGenerationResumeRuntimeStateError::InvalidStatus => {
            ResumeBatchGenerationDomainError::InvalidStatus
        }
    }
}

// 分析前中断时复用已写入正文。完成后中断则从下一章继续，避免沿用上次的相对进度。
pub(super) fn committed_resume_ids(
    state: &ResumeBatchGenerationCommandState,
    runtime: Option<&Value>,
) -> Result<Option<Vec<String>>, ResumeBatchGenerationDomainError> {
    use crate::services::chapters::batch_generation::runtime_state::chapter_commit::{
        KEY, LAST_COMPLETED,
    };
    use ResumeBatchGenerationDomainError::{
        BusinessCheckpointOutputOutOfScope, InvalidBusinessCheckpoint,
    };
    let Some(runtime) = runtime else {
        return Ok(None);
    };
    let pending = runtime.get(KEY).filter(|v| !v.is_null());
    let last = runtime.get(LAST_COMPLETED).filter(|v| !v.is_null());
    if pending.is_none() && last.is_none() {
        return Ok(None);
    }
    // 批次进度和单章正文凭据不能同时决定恢复位置。
    if single_commit::from_runtime(runtime).is_some() {
        return Err(InvalidBusinessCheckpoint);
    }
    let ids = state.parsed_chapter_ids();
    let position = |id: &Value| {
        let id = id.as_str().ok_or(InvalidBusinessCheckpoint)?;
        ids.iter()
            .position(|item| item == id)
            .ok_or(BusinessCheckpointOutputOutOfScope)
    };
    let next = last.map(position).transpose()?.map(|pos| pos + 1);
    let start = if let Some(commit) = pending {
        let pos = position(&commit["chapter_id"])?;
        if next.is_some_and(|expected| expected != pos) {
            return Err(InvalidBusinessCheckpoint);
        }
        pos
    } else {
        next.ok_or(InvalidBusinessCheckpoint)?
    };
    let remaining = ids[start..].to_vec();
    if remaining.is_empty() {
        return Err(ResumeBatchGenerationDomainError::NoResumableChaptersFound);
    }
    Ok(Some(remaining))
}

async fn validate_batch_generation_business_checkpoint_for_resume(
    db: &DatabaseConnection,
    command_state: &ResumeBatchGenerationCommandState,
    snapshot: Option<&batch_generation_snapshot::Model>,
) -> Result<(), ResumeBatchGenerationDomainError> {
    use crate::services::chapters::batch_generation::runtime_state::chapter_commit;
    if let Some(commit) = snapshot.and_then(single_commit::pending) {
        use ResumeBatchGenerationDomainError::InvalidBusinessCheckpoint;
        let Ok(ResumeExecutionSelection::SingleChapter { chapter_id }) =
            command_state.resolve_execution_selection()
        else {
            return Err(InvalidBusinessCheckpoint);
        };
        if command_state.parsed_chapter_ids() != [chapter_id.as_str()] {
            return Err(InvalidBusinessCheckpoint);
        }
        single_commit::restore(
            db,
            &command_state.batch_id,
            &command_state.project_id,
            &chapter_id,
            commit,
        )
        .await
        .map_err(|_| {
            ResumeBatchGenerationDomainError::Internal(
                "Failed to validate single chapter commit".into(),
            )
        })?
        .ok_or(InvalidBusinessCheckpoint)?;
    }
    if let Some(commit) = chapter_commit::pending_commit(snapshot) {
        let id = commit["chapter_id"]
            .as_str()
            .ok_or(ResumeBatchGenerationDomainError::InvalidBusinessCheckpoint)?;
        if !command_state
            .parsed_chapter_ids()
            .iter()
            .any(|item| item == id)
        {
            return Err(ResumeBatchGenerationDomainError::BusinessCheckpointOutputOutOfScope);
        }
        let chapter = chapter::Entity::find_by_id(id)
            .one(db)
            .await
            .map_err(|_| {
                ResumeBatchGenerationDomainError::Internal(
                    "Failed to validate committed chapter".into(),
                )
            })?
            .ok_or(ResumeBatchGenerationDomainError::BusinessCheckpointOutputMissing)?;
        if chapter.project_id != command_state.project_id {
            return Err(ResumeBatchGenerationDomainError::BusinessCheckpointOutputOutOfScope);
        }
        chapter_commit::verified_history(db, &command_state.batch_id, &chapter, commit)
            .await
            .map_err(|error| {
                if error == chapter_commit::CHANGED {
                    ResumeBatchGenerationDomainError::PrerequisitesBlocked(
                        "Committed chapter changed or checkpoint is invalid".into(),
                    )
                } else {
                    ResumeBatchGenerationDomainError::Internal(
                        "Failed to validate committed chapter history".into(),
                    )
                }
            })?;
        if let Some(link) = commit.get("analysis") {
            // 损坏的关联不能先重置失败任务，再让执行器等到超时。旧凭据没有该字段。
            use ResumeBatchGenerationDomainError::InvalidBusinessCheckpoint;
            if link["project_id"] != chapter.project_id {
                return Err(InvalidBusinessCheckpoint);
            }
            let row = chapter_commit::load_linked_analysis(db, commit)
                .await
                .map_err(|_| {
                    ResumeBatchGenerationDomainError::Internal(
                        "Failed to validate committed analysis".into(),
                    )
                })?
                .ok_or(InvalidBusinessCheckpoint)?;
            chapter_commit::verify_analysis(commit, &row).ok_or(InvalidBusinessCheckpoint)?;
        }
    }
    let persisted_runtime_context =
        BatchGenerationPersistedRuntimeContext::from_snapshot(snapshot.cloned());
    let checkpoint = match persisted_runtime_context.business_checkpoint_read() {
        BusinessCheckpointRead::Missing => return Ok(()),
        BusinessCheckpointRead::UnsupportedSchema { .. } => {
            return Err(ResumeBatchGenerationDomainError::UnsupportedBusinessCheckpoint);
        }
        BusinessCheckpointRead::Invalid => {
            return Err(ResumeBatchGenerationDomainError::InvalidBusinessCheckpoint);
        }
        BusinessCheckpointRead::Valid(checkpoint) => checkpoint,
    };

    let Some(generation_contract_snapshot) =
        persisted_runtime_context.generation_contract_snapshot()
    else {
        return Err(ResumeBatchGenerationDomainError::BusinessCheckpointInputDigestMismatch);
    };
    if checkpoint.input_digest != generation_contract_snapshot.input_digest {
        return Err(ResumeBatchGenerationDomainError::BusinessCheckpointInputDigestMismatch);
    }
    validate_business_checkpoint_idempotency_key(&command_state.batch_id, checkpoint)
        .map_err(|_| ResumeBatchGenerationDomainError::InvalidBusinessCheckpoint)?;

    let chapter_id = match &checkpoint.output_reference {
        BusinessCheckpointOutputReferenceV1::Chapter { id } => id,
    };
    if !command_state
        .parsed_chapter_ids()
        .iter()
        .any(|task_chapter_id| task_chapter_id == chapter_id)
    {
        return Err(ResumeBatchGenerationDomainError::BusinessCheckpointOutputOutOfScope);
    }

    let checkpoint_chapter = chapter::Entity::find_by_id(chapter_id)
        .one(db)
        .await
        .map_err(|_| {
            ResumeBatchGenerationDomainError::Internal(
                "Failed to validate business checkpoint output".to_string(),
            )
        })?
        .ok_or(ResumeBatchGenerationDomainError::BusinessCheckpointOutputMissing)?;
    if checkpoint_chapter.project_id != command_state.project_id {
        return Err(ResumeBatchGenerationDomainError::BusinessCheckpointOutputOutOfScope);
    }
    if checkpoint_chapter
        .content
        .as_deref()
        .unwrap_or("")
        .trim()
        .is_empty()
    {
        return Err(ResumeBatchGenerationDomainError::BusinessCheckpointOutputEmpty);
    }

    Ok(())
}

impl BatchGenerationResumeLaunchPersistencePlan {
    pub(crate) fn new(
        command_state: ResumeBatchGenerationCommandState,
        dispatch_plan: ResumeExecutionDispatchPlan,
        reset_persistence_plan: BatchGenerationResumeResetPersistencePlan,
        single_generation_gateway_config: ChapterCandidateRouteGatewayConfig,
    ) -> Self {
        let response_payload = reset_persistence_plan.resume_response_payload(&command_state);

        Self {
            dispatch_plan,
            reset_persistence_plan,
            response_payload,
            single_generation_gateway_config,
        }
    }

    pub(crate) async fn prepare_from_validated_execution(
        db: &DatabaseConnection,
        command_state: ResumeBatchGenerationCommandState,
        execution_plan: ValidatedResumeExecutionPlan,
        restored_runtime_state: RestoredResumeRuntimeStateProjection,
        existing_workflow_runtime_state: Option<Value>,
        user_id: &str,
        single_generation_gateway_config: ChapterCandidateRouteGatewayConfig,
    ) -> Result<Self, String> {
        let single_commit = existing_workflow_runtime_state
            .as_ref()
            .and_then(single_commit::from_runtime);
        let (dispatch_plan, runtime_state_seed) =
            ResumeExecutionDispatchPlan::from_validated_execution(
                db,
                user_id,
                execution_plan,
                restored_runtime_state,
                single_commit,
                normalize_chapter_generation_target_word_count(Some(
                    command_state.target_word_count,
                )),
                single_generation_gateway_config.clone(),
            )
            .await?;
        let reset_persistence_plan =
            BatchGenerationResumeResetPersistencePlan::from_resume_task_with_existing_runtime_state(
                &command_state,
                runtime_state_seed,
                existing_workflow_runtime_state,
            );

        Ok(Self::new(
            command_state,
            dispatch_plan,
            reset_persistence_plan,
            single_generation_gateway_config,
        ))
    }

    pub(crate) async fn prepare(
        db: &DatabaseConnection,
        command_state: ResumeBatchGenerationCommandState,
        user_id: &str,
        snapshot: Option<&batch_generation_snapshot::Model>,
        single_generation_gateway_config: ChapterCandidateRouteGatewayConfig,
    ) -> Result<Self, ResumeBatchGenerationDomainError> {
        let (restored_runtime_state, existing_workflow_runtime_state) =
            prepare_batch_generation_resume_restored_runtime_state(&command_state, snapshot)
                .map_err(map_prepare_resume_runtime_state_error)?;
        validate_batch_generation_business_checkpoint_for_resume(db, &command_state, snapshot)
            .await?;
        let execution = if let Some(ids) =
            committed_resume_ids(&command_state, existing_workflow_runtime_state.as_ref())?
        {
            ResumeExecutionEligibilityPlan::Batch { chapter_ids: ids }
                .validate_access_and_prerequisites(db, user_id)
                .await?
        } else {
            ValidatedResumeExecutionPlan::from_command_state(db, user_id, &command_state).await?
        };

        Self::prepare_from_validated_execution(
            db,
            command_state,
            execution,
            restored_runtime_state,
            existing_workflow_runtime_state,
            user_id,
            single_generation_gateway_config,
        )
        .await
        .map_err(ResumeBatchGenerationDomainError::Internal)
    }

    #[cfg(test)]
    pub(crate) fn dispatch_plan(&self) -> &ResumeExecutionDispatchPlan {
        &self.dispatch_plan
    }

    #[cfg(test)]
    pub(crate) fn response_payload(&self) -> Value {
        self.response_payload.clone()
    }

    #[cfg(test)]
    pub(crate) fn single_generation_gateway_config(&self) -> &ChapterCandidateRouteGatewayConfig {
        &self.single_generation_gateway_config
    }

    #[cfg(test)]
    pub(crate) fn from_contract_for_test(
        command_state: ResumeBatchGenerationCommandState,
        dispatch_plan: ResumeExecutionDispatchPlan,
        reset_persistence_plan: BatchGenerationResumeResetPersistencePlan,
        single_generation_gateway_config: ChapterCandidateRouteGatewayConfig,
    ) -> Self {
        Self::new(
            command_state,
            dispatch_plan,
            reset_persistence_plan,
            single_generation_gateway_config,
        )
    }

    #[cfg(test)]
    pub(crate) fn reset_persistence_plan(&self) -> &BatchGenerationResumeResetPersistencePlan {
        &self.reset_persistence_plan
    }

    pub(crate) async fn persist_and_dispatch(
        self,
        db: &DatabaseConnection,
    ) -> Result<Value, crate::tasks::batch_capacity::AdmissionError> {
        let queued = self.reset_persistence_plan.persist(db).await?;
        self.dispatch_plan
            .dispatch(db.clone(), queued, self.single_generation_gateway_config);
        Ok(self.response_payload)
    }
}

#[derive(Debug, Clone)]
pub(crate) enum ResumeExecutionDispatchPlan {
    CommittedSingle {
        chapter_id: String,
        user_id: String,
        enable_analysis: bool,
        expected_commit: Value,
    },
    SingleChapter {
        runtime_input: Box<SingleGenerationRuntimeLaunchInput>,
    },
    Batch {
        runtime_input: Box<BatchGenerationExecutionInput>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum ResumeExecutionEligibilityPlan {
    SingleChapter { chapter_id: String },
    Batch { chapter_ids: Vec<String> },
}

#[derive(Debug, Clone)]
pub(crate) enum ValidatedResumeExecutionPlan {
    SingleChapter {
        validated_single_chapter_target: SingleChapterGenerationTarget,
    },
    Batch {
        chapter_ids: Vec<String>,
    },
}

impl ResumeExecutionEligibilityPlan {
    pub(crate) fn from_command_state(
        command_state: &ResumeBatchGenerationCommandState,
    ) -> Result<Self, ResumeBatchGenerationDomainError> {
        let execution_selection = command_state
            .resolve_execution_selection()
            .map_err(ResumeBatchGenerationDomainError::from_execution_selection_error)?;

        Self::from_execution_selection(execution_selection)
    }

    pub(crate) fn from_execution_selection(
        execution_selection: ResumeExecutionSelection,
    ) -> Result<Self, ResumeBatchGenerationDomainError> {
        match execution_selection {
            ResumeExecutionSelection::SingleChapter { chapter_id } => {
                Ok(Self::SingleChapter { chapter_id })
            }
            ResumeExecutionSelection::Batch { chapter_ids } => {
                if chapter_ids.is_empty() {
                    return Err(ResumeBatchGenerationDomainError::NoResumableChaptersFound);
                }
                Ok(Self::Batch { chapter_ids })
            }
        }
    }

    async fn validate_access_and_prerequisites(
        self,
        db: &DatabaseConnection,
        user_id: &str,
    ) -> Result<ValidatedResumeExecutionPlan, ResumeBatchGenerationDomainError> {
        match self {
            Self::SingleChapter { chapter_id } => {
                let validated_single_chapter_target =
                    load_single_chapter_generation_target(db, &chapter_id, user_id)
                        .await
                        .map_err(map_single_chapter_resume_validation_error)?;

                Ok(ValidatedResumeExecutionPlan::SingleChapter {
                    validated_single_chapter_target,
                })
            }
            Self::Batch { chapter_ids } => {
                let remaining_chapters =
                    load_accessible_chapters_for_generation(db, &chapter_ids, user_id)
                        .await
                        .map_err(|error| {
                            match error {
                    LoadAccessibleChapterForGenerationError::ChapterNotFound
                    | LoadAccessibleChapterForGenerationError::ChapterNotFoundOrAccessDenied => {
                        ResumeBatchGenerationDomainError::ChaptersUnavailable
                    }
                    LoadAccessibleChapterForGenerationError::Internal(detail) => {
                        ResumeBatchGenerationDomainError::Internal(detail)
                    }
                }
                        })?;
                if let Some(first_chapter) = remaining_chapters.first() {
                    let prerequisite = check_chapter_generation_prerequisites(db, first_chapter)
                        .await
                        .map_err(ResumeBatchGenerationDomainError::Internal)?;
                    if !prerequisite.can_generate {
                        return Err(ResumeBatchGenerationDomainError::PrerequisitesBlocked(
                            prerequisite.error_message,
                        ));
                    }
                }

                Ok(ValidatedResumeExecutionPlan::Batch { chapter_ids })
            }
        }
    }
}

impl ValidatedResumeExecutionPlan {
    pub(crate) async fn from_command_state(
        db: &DatabaseConnection,
        user_id: &str,
        command_state: &ResumeBatchGenerationCommandState,
    ) -> Result<Self, ResumeBatchGenerationDomainError> {
        ResumeExecutionEligibilityPlan::from_command_state(command_state)?
            .validate_access_and_prerequisites(db, user_id)
            .await
    }
}

impl ResumeExecutionDispatchPlan {
    pub(crate) async fn from_validated_execution(
        db: &DatabaseConnection,
        user_id: &str,
        execution_plan: ValidatedResumeExecutionPlan,
        restored_runtime_state: RestoredResumeRuntimeStateProjection,
        single_commit: Option<&Value>,
        target_word_count: i32,
        single_generation_gateway_config: ChapterCandidateRouteGatewayConfig,
    ) -> Result<(Self, Option<Value>), String> {
        match execution_plan {
            ValidatedResumeExecutionPlan::SingleChapter {
                validated_single_chapter_target,
            } => {
                // 已提交正文不再准备生成模型和调研。领取后仍须复核同一份凭据。
                if let Some(commit) = single_commit {
                    return Ok((
                        Self::CommittedSingle {
                            chapter_id: validated_single_chapter_target.chapter_id,
                            user_id: user_id.to_owned(),
                            enable_analysis: restored_runtime_state
                                .request_runtime_state
                                .compat_options
                                .enable_analysis(),
                            expected_commit: commit.clone(),
                        },
                        restored_runtime_state.runtime_state_seed,
                    ));
                }
                let PreparedSingleChapterResumeRuntimeLaunch {
                    runtime_input,
                    runtime_state_seed,
                } = restored_runtime_state
                    .prepare_single_chapter_runtime_launch(
                        db,
                        user_id,
                        &validated_single_chapter_target,
                        target_word_count,
                    )
                    .await?;

                Ok((
                    Self::SingleChapter {
                        runtime_input: Box::new(runtime_input),
                    },
                    runtime_state_seed,
                ))
            }
            ValidatedResumeExecutionPlan::Batch { chapter_ids } => {
                if single_commit.is_some() {
                    return Err(single_commit::CHANGED.to_owned());
                }
                let PreparedBatchGenerationResumeRuntimeLaunch {
                    runtime_input,
                    runtime_state_seed,
                } = restored_runtime_state
                    .prepare_batch_runtime_launch(
                        db,
                        user_id,
                        chapter_ids,
                        target_word_count,
                        single_generation_gateway_config,
                    )
                    .await?;

                Ok((
                    Self::Batch {
                        runtime_input: Box::new(runtime_input),
                    },
                    runtime_state_seed,
                ))
            }
        }
    }

    pub(crate) fn dispatch(
        self,
        db: DatabaseConnection,
        queued: QueuedGeneration,
        single_generation_gateway_config: ChapterCandidateRouteGatewayConfig,
    ) {
        match self {
            ResumeExecutionDispatchPlan::SingleChapter { runtime_input } => {
                SingleGenerationRuntimeLifecyclePlan::from_runtime_launch_with_gateway_config(
                    queued,
                    *runtime_input,
                    single_generation_gateway_config,
                )
                .spawn(db)
            }
            ResumeExecutionDispatchPlan::CommittedSingle {
                chapter_id,
                user_id,
                enable_analysis,
                expected_commit,
            } => {
                tokio::spawn(async move {
                    if SingleGenerationRuntimeLifecyclePlan::resume_committed(
                        &db,
                        &queued,
                        &chapter_id,
                        &user_id,
                        enable_analysis,
                        &expected_commit,
                    )
                    .await
                    .is_err()
                    {
                        tracing::warn!("单章生成恢复已停止，任务状态已变化或保存失败");
                    }
                });
            }
            ResumeExecutionDispatchPlan::Batch { mut runtime_input } => {
                runtime_input.candidate_gateway_config = single_generation_gateway_config;
                dispatch_batch_generation_runtime(db, queued, *runtime_input);
            }
        }
    }
}
