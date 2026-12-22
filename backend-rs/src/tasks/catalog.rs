//! 后台任务的外部名称、调度入口、恢复策略和项目约束。
//! 新增任务时在此登记，新增执行器还需在 execute_task 中实现对应分支。

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskRecoveryPolicy {
    Restartable,
    CheckpointResumable,
    ManualConfirmation,
    NonResumable,
}

impl TaskRecoveryPolicy {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Restartable => "restartable",
            Self::CheckpointResumable => "checkpoint_resumable",
            Self::ManualConfirmation => "manual_confirmation",
            Self::NonResumable => "non_resumable",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskExecutor {
    /// 由章节服务独立调度，通用执行器不能接管。
    Independent,
    NovelAutopilot,
    NovelBookAutopilot,
    WizardWorldBuilding,
    WizardCareerSystem,
    WizardCharacters,
    WizardOutline,
    WorldRegenerate,
    OutlineExpand,
    OutlineBatchExpand,
    CharacterGenerate,
    OrganizationGenerate,
    InspirationGenerateOptions,
    InspirationRefineOptions,
    InspirationQuickGenerate,
    ChapterPartialRegenerate,
    ChapterRegenerate,
    BookImportApply,
    BookImportRetryFailedSteps,
    PolishText,
    PolishBatch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProjectRequirement {
    Required,
    Optional,
}

#[derive(Debug, Clone, Copy)]
pub struct TaskDefinition {
    pub task_type: &'static str,
    pub executor: TaskExecutor,
    pub policy: TaskRecoveryPolicy,
    pub project: ProjectRequirement,
}

const fn task(
    task_type: &'static str,
    executor: TaskExecutor,
    policy: TaskRecoveryPolicy,
    project: ProjectRequirement,
) -> TaskDefinition {
    TaskDefinition {
        task_type,
        executor,
        policy,
        project,
    }
}

use ProjectRequirement::{Optional, Required};
use TaskExecutor::*;
use TaskRecoveryPolicy::{CheckpointResumable, ManualConfirmation, NonResumable, Restartable};

pub const TASK_DEFINITIONS: &[TaskDefinition] = &[
    task("novel_autopilot", NovelAutopilot, NonResumable, Required),
    task(
        "novel_book_autopilot",
        NovelBookAutopilot,
        CheckpointResumable,
        Required,
    ),
    task("chapter_analysis", Independent, Restartable, Required),
    task(
        "inspiration_generate_options",
        InspirationGenerateOptions,
        Restartable,
        Optional,
    ),
    task(
        "inspiration_refine_options",
        InspirationRefineOptions,
        Restartable,
        Optional,
    ),
    task(
        "inspiration_quick_generate",
        InspirationQuickGenerate,
        Restartable,
        Optional,
    ),
    task("polish_text", PolishText, Restartable, Optional),
    task(
        "chapters_batch_generate",
        Independent,
        CheckpointResumable,
        Required,
    ),
    task(
        "chapter_single_generate",
        Independent,
        CheckpointResumable,
        Required,
    ),
    task(
        "chapter_regenerate",
        ChapterRegenerate,
        ManualConfirmation,
        Required,
    ),
    task(
        "chapter_partial_regenerate",
        ChapterPartialRegenerate,
        ManualConfirmation,
        Required,
    ),
    task(
        "book_import_apply",
        BookImportApply,
        ManualConfirmation,
        Optional,
    ),
    task(
        "book_import_retry_failed_steps",
        BookImportRetryFailedSteps,
        ManualConfirmation,
        Optional,
    ),
    task("polish_batch", PolishBatch, ManualConfirmation, Optional),
    task(
        "careers_generate_system",
        WizardCareerSystem,
        ManualConfirmation,
        Required,
    ),
    task(
        "character_generate",
        CharacterGenerate,
        ManualConfirmation,
        Required,
    ),
    task(
        "organization_generate",
        OrganizationGenerate,
        ManualConfirmation,
        Required,
    ),
    task(
        "world_regenerate",
        WorldRegenerate,
        ManualConfirmation,
        Required,
    ),
    task(
        "outline_generate",
        WizardOutline,
        ManualConfirmation,
        Required,
    ),
    task(
        "outline_expand",
        OutlineExpand,
        ManualConfirmation,
        Required,
    ),
    task(
        "outline_batch_expand",
        OutlineBatchExpand,
        ManualConfirmation,
        Required,
    ),
    task(
        "wizard_world_building",
        WizardWorldBuilding,
        ManualConfirmation,
        Optional,
    ),
    task(
        "wizard_career_system",
        WizardCareerSystem,
        ManualConfirmation,
        Required,
    ),
    task(
        "wizard_characters",
        WizardCharacters,
        ManualConfirmation,
        Required,
    ),
    task(
        "wizard_outline",
        WizardOutline,
        ManualConfirmation,
        Required,
    ),
];

pub fn definition_for(task_type: &str) -> Option<&'static TaskDefinition> {
    TASK_DEFINITIONS
        .iter()
        .find(|entry| entry.task_type == task_type)
}
