//! 只负责读取一次生成流。重试、审计、解析和写入由调用用例决定。
use crate::ai::types::AIStreamChunk;
use crate::services::workflows::cooperative_cancellation::CooperativeCancellationToken;
use std::future::Future;
use tokio_stream::{Stream, StreamExt};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ProgressUpdate {
    pub message: String,
    pub progress: u32,
    pub status: &'static str,
}

impl ProgressUpdate {
    pub(crate) fn writing(
        label: &str,
        chars: usize,
        estimate: usize,
        start: u32,
        span: u32,
    ) -> Self {
        let bonus = (chars as f64 / estimate.max(1) as f64 * span as f64) as u32;
        Self {
            message: format!("{label} ({}字符)", chars),
            progress: start + bonus.min(span),
            status: "processing",
        }
    }
}

#[derive(Debug, PartialEq)]
pub(crate) enum StreamError {
    Cancelled,
    Observer,
}

#[derive(Debug, Default, PartialEq)]
pub(crate) struct CollectedText {
    pub text: String,
    pub provider_failed: bool,
}

/// 保留已有的部分输出策略。只计正文字符，不把推理片段拼进正文。
pub(crate) async fn collect_text<C, R, P, ProviderError, ObserverError>(
    mut stream: impl Stream<Item = Result<AIStreamChunk, ProviderError>> + Unpin,
    cancellation: Option<&CooperativeCancellationToken>,
    mut content: impl FnMut(String) -> C,
    mut reasoning: impl FnMut(String) -> R,
    mut progress: impl FnMut(usize) -> P,
) -> Result<CollectedText, StreamError>
where
    C: Future<Output = Result<(), ObserverError>>,
    R: Future<Output = Result<(), ObserverError>>,
    P: Future<Output = Result<(), ObserverError>>,
{
    let mut output = CollectedText::default();
    let mut chunks = 0usize;
    let mut chars = 0usize;
    loop {
        let next = if let Some(token) = cancellation {
            tokio::select! {
                _ = token.cancelled() => return Err(StreamError::Cancelled),
                next = stream.next() => next,
            }
        } else {
            stream.next().await
        };
        if cancellation.is_some_and(CooperativeCancellationToken::is_cancelled) {
            return Err(StreamError::Cancelled);
        }
        let Some(item) = next else { break };
        let Ok(chunk) = item else {
            output.provider_failed = true;
            continue;
        };
        if let Some(value) = chunk.reasoning_content.filter(|text| !text.is_empty()) {
            reasoning(value).await.map_err(|_| StreamError::Observer)?;
        }
        if let Some(value) = chunk.content.filter(|text| !text.is_empty()) {
            chars += value.chars().count();
            output.text.push_str(&value);
            content(value).await.map_err(|_| StreamError::Observer)?;
            chunks += 1;
            if chunks.is_multiple_of(10) {
                progress(chars).await.map_err(|_| StreamError::Observer)?;
            }
        }
        if chunk.done {
            break;
        }
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::workflows::cooperative_cancellation::{
        CooperativeCancellationRegistry, CooperativeCancellationScope,
    };
    use std::cell::RefCell;
    use std::future::ready;

    fn chunk(content: &str, done: bool) -> AIStreamChunk {
        AIStreamChunk {
            content: Some(content.to_owned()),
            reasoning_content: None,
            tool_calls: None,
            done,
            finish_reason: None,
        }
    }

    #[tokio::test]
    async fn collects_until_done_and_keeps_reasoning_and_progress_in_order() {
        let events = RefCell::new(Vec::new());
        let mut first = chunk("", false);
        first.reasoning_content = Some("思".to_owned());
        let mut input = vec![Ok(first), Err("provider".to_owned())];
        input.extend((0..10).map(|i| Ok(chunk("星🌟", i == 9))));
        input.push(Ok(chunk("late", false)));
        let output = collect_text(
            tokio_stream::iter(input),
            None,
            |s| {
                events.borrow_mut().push(s);
                ready(Ok::<(), String>(()))
            },
            |s| {
                events.borrow_mut().push(s);
                ready(Ok::<(), String>(()))
            },
            |n| {
                events.borrow_mut().push(n.to_string());
                ready(Ok::<(), String>(()))
            },
        )
        .await
        .unwrap();
        assert_eq!(output.text, "星🌟".repeat(10));
        assert!(output.provider_failed);
        let events = events.into_inner();
        assert_eq!(events.len(), 12);
        assert_eq!(events[0], "思");
        assert_eq!(events[11], "20");
        assert_eq!(ProgressUpdate::writing("生成", 20, 10, 15, 55).progress, 70);
    }

    #[tokio::test]
    async fn observer_failure_stops_delivery() {
        let result = collect_text(
            tokio_stream::iter([Ok::<_, String>(chunk("x", false))]),
            None,
            |_| ready(Err("closed".into())),
            |_| ready(Ok::<(), String>(())),
            |_| ready(Ok::<(), String>(())),
        )
        .await;
        assert_eq!(result, Err(StreamError::Observer));
    }

    #[tokio::test]
    async fn cancellation_interrupts_a_silent_provider() {
        let registry = CooperativeCancellationRegistry::default();
        let registration = registry.register(CooperativeCancellationScope::BackgroundTask, "test");
        let token = registration.token();
        let read = collect_text(
            futures::stream::pending::<Result<AIStreamChunk, String>>(),
            Some(&token),
            |_| ready(Ok::<(), String>(())),
            |_| ready(Ok::<(), String>(())),
            |_| ready(Ok::<(), String>(())),
        );
        let cancel = async {
            tokio::task::yield_now().await;
            token.cancel();
        };
        let result = tokio::time::timeout(std::time::Duration::from_secs(2), async {
            tokio::join!(read, cancel)
        })
        .await
        .unwrap();
        assert_eq!(result.0, Err(StreamError::Cancelled));
    }
}
