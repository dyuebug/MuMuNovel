use super::batch_generation::runtime_state::chapter_commit::{self, ChapterAttempt};
use super::single_generation::runtime_state::SingleGenerationRun;
use crate::models::{batch_generation_task, project};
use sea_orm::{
    ColumnTrait, ConnectionTrait, DatabaseConnection, EntityTrait, QueryFilter, QuerySelect,
};
use std::future::Future;
use tokio::time::{sleep, Duration};

pub(crate) mod contract_prepare;
pub(crate) mod execution_contract;
pub(crate) mod generate;
pub(crate) mod history_payload;
pub(crate) mod history_persistence;
pub(crate) mod prompt;
pub(crate) mod runtime;

const OWNERSHIP_POLL_INTERVAL: Duration = Duration::from_secs(2);

/// 先锁章节再复核项目归属，保持锁序与正文写入、项目字数更新一致。
pub(crate) async fn lock_owned_project(
    txn: &impl ConnectionTrait,
    project_id: &str,
    user_id: &str,
) -> Result<bool, String> {
    project::Entity::find_by_id(project_id)
        .select_only()
        .column(project::Column::Id)
        .filter(project::Column::UserId.eq(user_id))
        .lock_shared()
        .into_tuple::<String>()
        .one(txn)
        .await
        .map(|project| project.is_some())
        .map_err(|error| error.to_string())
}

/// 同一份执行凭据用于模型等待、重试退避和写入事务。直接生成没有后台任务。
#[derive(Clone, Copy)]
pub(crate) enum GenerationAttempt<'a> {
    Direct,
    // 生成阶段和仅候选分析没有正文凭据，已落库正文的分析必须携带原凭据。
    Single(&'a SingleGenerationRun, Option<&'a serde_json::Value>),
    Batch(&'a ChapterAttempt<'a>),
}

impl GenerationAttempt<'_> {
    pub(crate) async fn wait_for_model<T>(
        self,
        db: &DatabaseConnection,
        model: impl Future<Output = Result<T, String>>,
    ) -> Result<T, String> {
        self.wait_while_current(db, model, true).await
    }

    /// 退避刚提交过检查点，短等待直接交给下一步的事务复核。
    pub(crate) async fn wait_for_backoff(
        self,
        db: &DatabaseConnection,
        seconds: u64,
    ) -> Result<(), String> {
        let duration = Duration::from_secs(seconds);
        let delay = sleep(duration);
        if duration <= OWNERSHIP_POLL_INTERVAL {
            delay.await;
            return Ok(());
        }
        self.wait_while_current(
            db,
            async {
                delay.await;
                Ok(())
            },
            false,
        )
        .await
    }

    /// 等待期间的无锁读取不能代替提交时的事务校验。
    async fn wait_while_current<T>(
        self,
        db: &DatabaseConnection,
        operation: impl Future<Output = Result<T, String>>,
        check_before_start: bool,
    ) -> Result<T, String> {
        let (query, started_at, stale) = match self {
            Self::Direct => return operation.await,
            Self::Single(run, _) => (
                run.current_task_query(),
                Some(run.started_at),
                SingleGenerationRun::STALE,
            ),
            Self::Batch(attempt) => (
                attempt.current_task_query(),
                attempt.started_at,
                chapter_commit::STALE,
            ),
        };
        let query = query
            .select_only()
            .column(batch_generation_task::Column::StartedAt);
        let read_start = || {
            query
                .clone()
                .into_tuple::<Option<chrono::NaiveDateTime>>()
                .one(db)
        };
        // 启动前先确认归属，尤其是经历准备、退避和恢复后的请求。
        if check_before_start
            && read_start().await.map_err(|error| error.to_string())? != Some(started_at)
        {
            return Err(stale.into());
        }
        let superseded = async {
            loop {
                sleep(OWNERSHIP_POLL_INTERVAL).await;
                match read_start().await {
                    Ok(current) if current != Some(started_at) => return Err(stale.into()),
                    Ok(_) => {}
                    // 瞬时读失败不能证明已取消，继续等待并在下一轮复查。
                    Err(_) => tracing::warn!("生成任务执行权复查失败，将稍后重试"),
                }
            }
        };
        tokio::select! {
            biased;
            result = superseded => result,
            result = operation => result,
        }
    }
}
