use axum::response::sse::{Event, KeepAlive};
use serde::Serialize;
use serde_json::Value;
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Mutex;

use super::generation::GenerationEvent;
#[cfg(test)]
use super::generation::GenerationProgress;

pub(crate) const HEARTBEAT_COMMENT: &str = "heartbeat";

pub(crate) fn generation_sse(
    stream: impl futures::Stream<Item = GenerationEvent>,
) -> impl futures::Stream<Item = Result<Event, std::convert::Infallible>> {
    use futures::StreamExt;
    stream.map(|event| Ok(encode_generation_event(event)))
}

pub(crate) fn encode_generation_event(event: GenerationEvent) -> Event {
    match event {
        GenerationEvent::Progress {
            message,
            progress,
            status,
        } => sse_progress(&message, progress, &status),
        GenerationEvent::Content(text) => sse_chunk(&text),
        GenerationEvent::Reasoning(text) => sse_reasoning_chunk(&text),
        GenerationEvent::Result(data) => sse_result(&data),
        GenerationEvent::Payload(data) => sse_json(&data),
        GenerationEvent::Error { message, code } => sse_error(&message, code),
        GenerationEvent::Done => sse_done(),
        GenerationEvent::Heartbeat => Event::default().comment(HEARTBEAT_COMMENT),
    }
}

#[derive(Debug, Clone, Serialize)]
struct ProgressPayload<'a> {
    #[serde(rename = "type")]
    event_type: String,
    message: &'a str,
    progress: u32,
    status: &'a str,
}

#[derive(Debug, Clone, Serialize)]
struct ResultPayload<'a> {
    #[serde(rename = "type")]
    event_type: String,
    data: &'a Value,
}

#[derive(Debug, Clone, Serialize)]
struct ChunkPayload<'a> {
    #[serde(rename = "type")]
    event_type: String,
    content: &'a str,
}

#[derive(Debug, Clone, Serialize)]
struct ErrorPayload<'a> {
    #[serde(rename = "type")]
    event_type: String,
    error: &'a str,
    code: u16,
}

#[derive(Debug, Clone, Serialize)]
struct DonePayload {
    #[serde(rename = "type")]
    event_type: String,
}

/// Create a progress event (matching Python SSEResponse.send_progress)
pub fn sse_progress(message: &str, progress: u32, status: &str) -> Event {
    let payload = ProgressPayload {
        event_type: "progress".into(),
        message,
        progress: progress.clamp(0, 100),
        status,
    };
    Event::default().data(serde_json::to_string(&payload).unwrap_or_default())
}

/// Create a chunk event for streaming content (matching Python SSEResponse.send_chunk)
pub fn sse_chunk(content: &str) -> Event {
    let payload = ChunkPayload {
        event_type: "chunk".into(),
        content,
    };
    Event::default().data(serde_json::to_string(&payload).unwrap_or_default())
}

/// Create a reasoning chunk event from Provider-explicit reasoning/thinking output.
pub fn sse_reasoning_chunk(content: &str) -> Event {
    let payload = ChunkPayload {
        event_type: "reasoning_chunk".into(),
        content,
    };
    Event::default().data(serde_json::to_string(&payload).unwrap_or_default())
}

/// Create a result event (matching Python SSEResponse.send_result)
pub fn sse_result(data: &Value) -> Event {
    let payload = ResultPayload {
        event_type: "result".into(),
        data,
    };
    Event::default().data(serde_json::to_string(&payload).unwrap_or_default())
}

/// Create a custom JSON event payload for non-standard stream contracts.
pub fn sse_json(data: &Value) -> Event {
    Event::default().data(serde_json::to_string(data).unwrap_or_default())
}

/// Create an error event (matching Python SSEResponse.send_error)
pub fn sse_error(error: &str, code: u16) -> Event {
    let payload = ErrorPayload {
        event_type: "error".into(),
        error,
        code,
    };
    Event::default().data(serde_json::to_string(&payload).unwrap_or_default())
}

/// Create a done event (matching Python SSEResponse.send_done)
pub fn sse_done() -> Event {
    let payload = DonePayload {
        event_type: "done".into(),
    };
    Event::default().data(serde_json::to_string(&payload).unwrap_or_default())
}

pub fn default_sse_keep_alive() -> KeepAlive {
    KeepAlive::new().interval(Duration::from_secs(10))
}

pub fn named_sse_keep_alive(text: &'static str) -> KeepAlive {
    default_sse_keep_alive().text(text)
}

type EventSender = tokio::sync::mpsc::Sender<Result<Event, std::convert::Infallible>>;

/// HTTP 请求发送 SSE 事件，后台任务可以只采集状态。
pub struct SseChannel {
    tx: Option<EventSender>,
    result_capture: Option<Arc<Mutex<Option<Value>>>>,
    state_capture: Option<Arc<Mutex<SseTaskCapture>>>,
}

const MAX_PENDING_TASK_OUTPUT_EVENTS: usize = 256;
const MAX_PENDING_TASK_OUTPUT_BYTES: usize = 64 * 1024;
const MAX_MERGED_TASK_OUTPUT_BYTES: usize = 8 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SseTaskOutputKind {
    Content,
    Reasoning,
}

impl SseTaskOutputKind {
    pub fn event_type(self) -> &'static str {
        match self {
            Self::Content => "chunk",
            Self::Reasoning => "reasoning_chunk",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SseTaskOutputEvent {
    kind: SseTaskOutputKind,
    content: String,
}

impl SseTaskOutputEvent {
    pub fn event_type(&self) -> &'static str {
        self.kind.event_type()
    }

    pub fn content(&self) -> &str {
        &self.content
    }
}

#[derive(Debug, Clone, Default)]
pub struct SseTaskCapture {
    pub message: Option<String>,
    pub progress: Option<u32>,
    #[cfg(test)]
    pub progress_events: Vec<u32>,
    pub status: Option<String>,
    pub result: Option<Value>,
    pub error: Option<String>,
    pub done: bool,
    pending_output_events: VecDeque<SseTaskOutputEvent>,
    pending_output_bytes: usize,
}

impl SseTaskCapture {
    fn capture_output(&mut self, kind: SseTaskOutputKind, content: &str) {
        if content.is_empty() {
            return;
        }

        let content = utf8_tail(content, MAX_PENDING_TASK_OUTPUT_BYTES);
        if let Some(last) = self.pending_output_events.back_mut() {
            if last.kind == kind
                && last.content.len().saturating_add(content.len()) <= MAX_MERGED_TASK_OUTPUT_BYTES
            {
                last.content.push_str(content);
                self.pending_output_bytes = self.pending_output_bytes.saturating_add(content.len());
                return;
            }
        }

        while self.pending_output_events.len() >= MAX_PENDING_TASK_OUTPUT_EVENTS
            || self.pending_output_bytes.saturating_add(content.len())
                > MAX_PENDING_TASK_OUTPUT_BYTES
        {
            let Some(removed) = self.pending_output_events.pop_front() else {
                break;
            };
            self.pending_output_bytes = self
                .pending_output_bytes
                .saturating_sub(removed.content.len());
        }

        self.pending_output_bytes = self.pending_output_bytes.saturating_add(content.len());
        self.pending_output_events.push_back(SseTaskOutputEvent {
            kind,
            content: content.to_owned(),
        });
    }

    pub fn drain_output_events(&mut self) -> Vec<SseTaskOutputEvent> {
        self.pending_output_bytes = 0;
        self.pending_output_events.drain(..).collect()
    }
}

fn utf8_tail(content: &str, max_bytes: usize) -> &str {
    if content.len() <= max_bytes {
        return content;
    }

    let mut start = content.len().saturating_sub(max_bytes);
    while start < content.len() && !content.is_char_boundary(start) {
        start += 1;
    }
    &content[start..]
}

impl SseChannel {
    pub fn new(tx: EventSender) -> Self {
        Self {
            tx: Some(tx),
            result_capture: None,
            state_capture: None,
        }
    }

    pub fn with_result_capture(tx: EventSender, result_capture: Arc<Mutex<Option<Value>>>) -> Self {
        Self {
            tx: Some(tx),
            result_capture: Some(result_capture),
            state_capture: None,
        }
    }

    pub fn for_task(state_capture: Arc<Mutex<SseTaskCapture>>) -> Self {
        Self {
            tx: None,
            result_capture: None,
            state_capture: Some(state_capture),
        }
    }

    async fn emit(&self, build: impl FnOnce() -> Event) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(Ok(build())).await;
        }
    }

    pub async fn progress(&self, message: &str, progress: u32, status: &str) {
        if let Some(capture) = &self.state_capture {
            let mut state = capture.lock().await;
            state.message = Some(message.to_string());
            state.progress = Some(progress.clamp(0, 100));
            #[cfg(test)]
            state.progress_events.push(progress.clamp(0, 100));
            state.status = Some(status.to_string());
        }
        self.emit(|| sse_progress(message, progress, status)).await;
    }

    pub async fn chunk(&self, content: &str) {
        if let Some(capture) = &self.state_capture {
            capture
                .lock()
                .await
                .capture_output(SseTaskOutputKind::Content, content);
        }
        self.emit(|| sse_chunk(content)).await;
    }

    pub async fn reasoning_chunk(&self, content: &str) {
        if let Some(capture) = &self.state_capture {
            capture
                .lock()
                .await
                .capture_output(SseTaskOutputKind::Reasoning, content);
        }
        self.emit(|| sse_reasoning_chunk(content)).await;
    }

    pub async fn result(&self, data: &Value) {
        if let Some(capture) = &self.result_capture {
            *capture.lock().await = Some(data.clone());
        }
        if let Some(capture) = &self.state_capture {
            let mut state = capture.lock().await;
            state.result = Some(data.clone());
        }
        self.emit(|| sse_result(data)).await;
    }

    pub async fn error(&self, error: &str, code: u16) {
        if let Some(capture) = &self.state_capture {
            let mut state = capture.lock().await;
            state.error = Some(error.to_string());
            state.status = Some("error".to_string());
        }
        self.emit(|| sse_error(error, code)).await;
    }

    pub async fn done(&self) {
        if let Some(capture) = &self.state_capture {
            capture.lock().await.done = true;
        }
        self.emit(sse_done).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn capture_only_skips_wire_encoding_but_http_still_sends_events() {
        let capture = Arc::new(Mutex::new(SseTaskCapture::default()));
        let task = SseChannel::for_task(capture.clone());
        task.emit(|| panic!("background tasks must not encode HTTP events"))
            .await;
        task.result(&serde_json::json!({"saved": true})).await;
        assert_eq!(
            capture.lock().await.result,
            Some(serde_json::json!({"saved": true}))
        );

        let (tx, mut rx) = tokio::sync::mpsc::channel(4);
        let http = SseChannel::new(tx);
        http.progress("处理中", 42, "processing").await;
        http.chunk("片段").await;
        http.result(&serde_json::json!({"saved": true})).await;
        http.done().await;
        drop(http);
        for _ in 0..4 {
            assert!(rx.recv().await.unwrap().is_ok());
        }
        assert!(rx.recv().await.is_none());
    }

    #[tokio::test]
    async fn task_capture_keeps_reasoning_and_content_separate_and_ordered() {
        let state_capture = Arc::new(Mutex::new(SseTaskCapture::default()));
        let channel = SseChannel::for_task(state_capture.clone());

        channel.reasoning_chunk("先分析").await;
        channel.reasoning_chunk("再判断").await;
        channel.chunk("最终正文").await;

        let events = state_capture.lock().await.drain_output_events();
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].event_type(), "reasoning_chunk");
        assert_eq!(events[0].content(), "先分析再判断");
        assert_eq!(events[1].event_type(), "chunk");
        assert_eq!(events[1].content(), "最终正文");
    }

    #[test]
    fn task_capture_bounds_transient_output_memory_on_utf8_boundaries() {
        let mut capture = SseTaskCapture::default();
        let oversized = "思".repeat(MAX_PENDING_TASK_OUTPUT_BYTES);
        capture.capture_output(SseTaskOutputKind::Reasoning, &oversized);

        let events = capture.drain_output_events();
        assert_eq!(events.len(), 1);
        assert!(events[0].content().len() <= MAX_PENDING_TASK_OUTPUT_BYTES);
        assert!(std::str::from_utf8(events[0].content().as_bytes()).is_ok());
    }

    #[test]
    fn test_progress_tracker_state() {
        let mut tracker = GenerationProgress::new("世界观");
        let _start = tracker.start();
        assert_eq!(tracker.current_progress(), 0);

        let _preparing = tracker.preparing(None);
        assert_eq!(tracker.current_progress(), 15);

        let _generating = tracker.generating(Some("生成中"), (20, 90), 0, None);
        assert_eq!(tracker.current_progress(), 20);

        let _done = tracker.complete(None);
        assert_eq!(tracker.current_progress(), 100);
    }

    #[test]
    fn test_sse_event_functions_dont_panic() {
        let _ = sse_progress("test", 0, "processing");
        let _ = sse_chunk("hello");
        let _ = sse_reasoning_chunk("thinking");
        let _ = sse_json(&serde_json::json!({"type": "analysis_started", "task_id": "task-1"}));
        let _ = sse_result(&serde_json::json!({"key": "value"}));
        let _ = sse_error("error", 500);
        let _ = sse_done();
    }
}

#[cfg(test)]
mod generation_wire_tests {
    use super::*;
    use serde_json::json;

    #[tokio::test]
    async fn generation_events_preserve_wire_payloads_and_comments() {
        use axum::response::{IntoResponse, Sse};
        let cases = [
            (
                GenerationEvent::progress("生成", 101, "processing"),
                json!({"type":"progress","message":"生成","progress":100,"status":"processing"}),
            ),
            (
                GenerationEvent::Content("文".into()),
                json!({"type":"chunk","content":"文"}),
            ),
            (
                GenerationEvent::Reasoning("思".into()),
                json!({"type":"reasoning_chunk","content":"思"}),
            ),
            (
                GenerationEvent::Result(json!({"id":1})),
                json!({"type":"result","data":{"id":1}}),
            ),
            (
                GenerationEvent::Payload(json!({"type":"custom"})),
                json!({"type":"custom"}),
            ),
            (
                GenerationEvent::error("failed", 500),
                json!({"type":"error","error":"failed","code":500}),
            ),
            (GenerationEvent::Done, json!({"type":"done"})),
        ];
        for (event, expected) in cases {
            let response = Sse::new(generation_sse(futures::stream::iter([event]))).into_response();
            let bytes = axum::body::to_bytes(response.into_body(), 4096)
                .await
                .unwrap();
            let wire = std::str::from_utf8(&bytes)
                .unwrap()
                .trim()
                .strip_prefix("data:")
                .unwrap();
            assert_eq!(serde_json::from_str::<Value>(wire).unwrap(), expected);
        }
        let heartbeat = encode_generation_event(GenerationEvent::Heartbeat);
        assert_eq!(
            format!("{heartbeat:?}"),
            format!("{:?}", Event::default().comment("heartbeat"))
        );
    }
}
