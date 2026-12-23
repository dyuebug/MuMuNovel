//! 后台任务仅采集流式状态。执行、轮询和最终同步由同一个 future 持有。

use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use chrono::Utc;
use serde_json::Value;
use tokio::sync::Mutex;

use crate::services::workflows::cooperative_cancellation::CooperativeCancellationToken;
use crate::tasks::registry::TaskRegistry;
use crate::tasks::stream::TaskStreamHub;
use crate::tasks::types::TaskEvent;
use crate::utils::sse::{SseChannel, SseTaskCapture, SseTaskOutputEvent};

const PROGRESS_INTERVAL: Duration = Duration::from_millis(250);

#[derive(Default, PartialEq)]
struct Progress {
    message: Option<String>,
    percent: Option<u32>,
    status: Option<String>,
}

impl Progress {
    fn from_capture(state: &SseTaskCapture) -> Self {
        Self {
            message: state.message.clone(),
            percent: state.progress,
            status: state.status.clone(),
        }
    }

    async fn publish(
        &self,
        registry: &TaskRegistry,
        stream_hub: &TaskStreamHub,
        task_id: &str,
    ) -> bool {
        let updated = registry
            .update_if(
                task_id,
                |record| record.status.is_active(),
                |record| {
                    if let Some(message) = &self.message {
                        record.message.clone_from(message);
                    }
                    if let Some(percent) = self.percent {
                        record.progress = record.progress.max(percent.min(100) as i32);
                    }
                    record.updated_at = Utc::now();
                },
            )
            .await;
        let Some(record) = updated else {
            return false;
        };
        stream_hub
            .fanout(
                task_id,
                &TaskEvent {
                    event_type: "progress".into(),
                    task_id: Some(task_id.to_string()),
                    message: Some(record.message),
                    progress: Some(record.progress),
                    status: Some(record.status.to_string()),
                    content: None,
                    data: None,
                    error: None,
                },
            )
            .await;
        true
    }
}

async fn fanout_channel_output_events_if_active(
    registry: &TaskRegistry,
    stream_hub: &TaskStreamHub,
    task_id: &str,
    output_events: Vec<SseTaskOutputEvent>,
) -> bool {
    if !registry.is_active(task_id).await {
        return false;
    }

    for output_event in output_events {
        stream_hub
            .fanout(
                task_id,
                &TaskEvent {
                    event_type: output_event.event_type().to_string(),
                    task_id: Some(task_id.to_string()),
                    message: None,
                    progress: None,
                    status: None,
                    content: Some(output_event.content().to_string()),
                    data: None,
                    error: None,
                },
            )
            .await;
    }

    true
}

pub(super) async fn sync_channel_state_to_task(
    registry: &TaskRegistry,
    stream_hub: &TaskStreamHub,
    task_id: &str,
    state_capture: Arc<Mutex<SseTaskCapture>>,
) -> Result<Value, String> {
    let mut state = std::mem::take(&mut *state_capture.lock().await);
    let events = state.drain_output_events();
    let active =
        fanout_channel_output_events_if_active(registry, stream_hub, task_id, events).await;
    if let Some(error) = state.error {
        return Err(error);
    }
    if active {
        Progress::from_capture(&state)
            .publish(registry, stream_hub, task_id)
            .await;
    }
    state.result.ok_or_else(|| "后台任务未返回结果".to_string())
}

pub(super) async fn run_channel_task<F: Future<Output = ()>>(
    registry: &TaskRegistry,
    stream_hub: &TaskStreamHub,
    task_id: &str,
    cancellation_token: CooperativeCancellationToken,
    execute: impl FnOnce(SseChannel) -> F,
) -> Result<Value, String> {
    let capture = Arc::new(Mutex::new(SseTaskCapture::default()));
    let work = execute(SseChannel::for_task(capture.clone()));
    tokio::pin!(work);
    let mut previous = Progress::default();

    loop {
        tokio::select! {
            biased;
            _ = cancellation_token.cancelled() => return Err("后台任务已取消".into()),
            _ = &mut work => break,
            _ = tokio::time::sleep(PROGRESS_INTERVAL) => {}
        }
        let (progress, events) = {
            let mut state = capture.lock().await;
            (Progress::from_capture(&state), state.drain_output_events())
        };
        if !fanout_channel_output_events_if_active(registry, stream_hub, task_id, events).await {
            return Err("后台任务已结束".into());
        }
        if progress != previous {
            if !progress.publish(registry, stream_hub, task_id).await {
                return Err("后台任务已结束".into());
            }
            previous = progress;
        }
    }
    sync_channel_state_to_task(registry, stream_hub, task_id, capture).await
}
