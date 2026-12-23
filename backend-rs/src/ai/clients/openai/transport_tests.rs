//! 真实客户端对本机 HTTP peer 的回归，不依赖外部 Provider 或真实凭据。

use std::{convert::Infallible, sync::Arc, time::Duration};

use axum::{
    body::Body,
    extract::{OriginalUri, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::post,
    Json, Router,
};
use futures::StreamExt;
use serde_json::{json, Value};
use tokio::sync::Mutex;

use super::OpenAIClient;
use crate::ai::types::{ChatMessage, OwnedCompletionRequest};

type CapturedRequests = Arc<Mutex<Vec<(HeaderMap, Value)>>>;

#[derive(Clone, Copy)]
enum FixtureMode {
    Json,
    FragmentedSse,
    Anthropic,
    Gemini,
    LateError,
    RateLimit,
}

struct Fixture {
    base_url: String,
    requests: CapturedRequests,
    server: tokio::task::JoinHandle<()>,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.server.abort();
    }
}

fn completion_payload() -> Value {
    json!({"choices": [{"message": {
        "role": "assistant", "content": "同步中文正文", "reasoning_content": "简短思考",
    }, "finish_reason": "stop"}]})
}

fn sse_payload() -> String {
    let mut text = ": local keepalive\r\n\r\n".to_owned();
    for event in [
        json!({"choices": [{"delta": {"reasoning_content": "中文思考"}}]}),
        json!({"choices": [{"delta": {"content": "中文正文"}}]}),
        json!({"choices": [{"delta": {"tool_calls": [{"index": 0, "id": "call-fixture", "function": {
            "name": "lookup", "arguments": "{\"city\":\"",
        }}]}}]}),
        json!({"choices": [{"delta": {"tool_calls": [{"index": 0, "function": {
            "arguments": "北京\"}",
        }}]}}]}),
    ] {
        text.push_str(&format!("data: {event}\r\n\r\n"));
    }
    text.push_str("data: [DONE]\r\n\r\n");
    text.push_str("data: {\"choices\":[{\"delta\":{\"content\":\"不应出现\"}}]}\r\n\r\n");
    text
}

async fn fixture(mode: FixtureMode) -> Fixture {
    async fn handle(
        State((mode, requests)): State<(FixtureMode, CapturedRequests)>,
        headers: HeaderMap,
        Json(body): Json<Value>,
    ) -> Response {
        requests.lock().await.push((headers, body));
        match mode {
            FixtureMode::Json => Json(completion_payload()).into_response(),
            FixtureMode::RateLimit => (
                StatusCode::TOO_MANY_REQUESTS,
                [("retry-after", "7")],
                Json(json!({"error": {"message": "local rate limit"}})),
            )
                .into_response(),
            FixtureMode::LateError => (
                [("content-type","text/event-stream")],
                "data: {\"choices\":[{\"delta\":{\"content\":\"部分正文\"}}]}\n\ndata: {\"error\":{\"message\":\"quota exhausted\"}}\n\ndata: [DONE]\n\n"
            ).into_response(),
            FixtureMode::FragmentedSse | FixtureMode::Anthropic | FixtureMode::Gemini => {
                let payload = match mode {
                    FixtureMode::Anthropic => format!("data: {}\n\ndata: {}\n\n",
                        json!({"type":"content_block_delta","delta":{"type":"text_delta","text":"中文🌊"}}),
                        json!({"type":"message_delta","delta":{"stop_reason":"end_turn"}})),
                    FixtureMode::Gemini => format!("data: {}\n\n",
                        json!({"candidates":[{"content":{"parts":[{"text":"中文🌊"}]}}]})),
                    _ => sse_payload(),
                }.into_bytes();
                // 在一个中文字的第一个、第二个字节处断开，同时切开 data 前缀和结束行。
                let split = payload
                    .windows("中".len())
                    .position(|b| b == "中".as_bytes())
                    .unwrap();
                let cuts = [0, 3, split + 1, split + 2, payload.len() - 5, payload.len()];
                let pieces = cuts
                    .windows(2)
                    .map(|range| payload[range[0]..range[1]].to_vec())
                    .collect::<Vec<_>>();
                let stream = futures::stream::iter(pieces).then(|piece| async move {
                    // 分开发送，避免 mock 把跨字节边界偶然合并成一个网络 chunk。
                    tokio::time::sleep(Duration::from_millis(5)).await;
                    Ok::<_, Infallible>(piece)
                });
                (
                    [("content-type", "text/event-stream; charset=utf-8")],
                    Body::from_stream(stream),
                )
                    .into_response()
            }
        }
    }

    let requests: CapturedRequests = Arc::new(Mutex::new(Vec::new()));
    let endpoint = match mode {
        FixtureMode::Anthropic => "/v1/messages",
        FixtureMode::Gemini => "/v1/models/fixture-model:streamGenerateContent",
        _ => "/v1/chat/completions",
    };
    let app = Router::new()
        .route(endpoint, post(handle))
        .with_state((mode, requests.clone()));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("fixture listener");
    let address = listener.local_addr().expect("fixture address");
    let server =
        tokio::spawn(async move { axum::serve(listener, app).await.expect("fixture server") });
    Fixture {
        base_url: format!("http://{address}/v1"),
        requests,
        server,
    }
}

fn request() -> OwnedCompletionRequest {
    OwnedCompletionRequest {
        messages: vec![ChatMessage {
            role: "user".into(),
            content: "中文输入".into(),
        }],
        model: "fixture-model".into(),
        temperature: 0.25,
        max_tokens: 128,
        system_prompt: None,
        tools: None,
        tool_choice: None,
    }
}

fn client(base_url: &str) -> OpenAIClient {
    OpenAIClient::new("fixture-only-key", base_url, Vec::new(), Some(5.0), None)
}

#[tokio::test]
async fn provider_transport_sync_preserves_json_auth_and_response_channels() {
    let fixture = fixture(FixtureMode::Json).await;
    let request = request();
    let response = client(&fixture.base_url)
        .chat_completion_request_detailed(request.as_ref(), false, Some(0))
        .await
        .expect("sync response");
    assert_eq!(response.content, "同步中文正文");
    assert_eq!(response.reasoning_content.as_deref(), Some("简短思考"));
    assert_eq!(response.finish_reason.as_deref(), Some("stop"));
    let requests = fixture.requests.lock().await;
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].0["authorization"], "Bearer fixture-only-key");
    assert_eq!(requests[0].0["content-type"], "application/json");
    assert_eq!(requests[0].1["messages"][0]["content"], "中文输入");
    assert_eq!(requests[0].1["model"], "fixture-model");
    assert_eq!(requests[0].1["max_tokens"], 128);
    assert!(requests[0].1.get("stream").is_none());
}

#[tokio::test]
async fn provider_transport_sse_preserves_split_utf8_tool_fragments_and_done() {
    let fixture = fixture(FixtureMode::FragmentedSse).await;
    let client = client(&fixture.base_url);
    let chunks = tokio::time::timeout(
        Duration::from_secs(10),
        client
            .chat_completion_stream_request(request())
            .collect::<Vec<_>>(),
    )
    .await
    .expect("stream must finish promptly")
    .into_iter()
    .collect::<Result<Vec<_>, _>>()
    .expect("stream chunks");
    assert_eq!(
        chunks
            .iter()
            .filter_map(|chunk| chunk.content.as_deref())
            .collect::<String>(),
        "中文正文"
    );
    assert_eq!(
        chunks
            .iter()
            .filter_map(|chunk| chunk.reasoning_content.as_deref())
            .collect::<String>(),
        "中文思考"
    );
    assert_eq!(chunks.iter().filter(|chunk| chunk.done).count(), 1);
    let done = chunks.last().expect("terminal chunk");
    assert!(done.done);
    assert_eq!(done.finish_reason.as_deref(), Some("stop"));
    let calls = done.tool_calls.as_ref().expect("assembled tools");
    assert_eq!(calls.len(), 1);
    let buffered = OpenAIClient::parse_stream_text(&sse_payload()).unwrap();
    assert_eq!(
        serde_json::to_value(buffered.tool_calls.unwrap()).unwrap(),
        json!(calls)
    );
    assert_eq!(buffered.content, "中文正文");
    assert_eq!(calls[0].id, "call-fixture");
    assert_eq!(calls[0].function.name, "lookup");
    assert_eq!(
        serde_json::from_str::<Value>(&calls[0].function.arguments).unwrap(),
        json!({"city": "北京"})
    );
    let requests = fixture.requests.lock().await;
    assert_eq!(requests[0].0["authorization"], "Bearer fixture-only-key");
    assert_eq!(requests[0].1["stream"], true);
}

#[tokio::test]
async fn provider_transport_stream_accepts_json_fallback_and_reports_done() {
    let fixture = fixture(FixtureMode::Json).await;
    let chunks = client(&fixture.base_url)
        .chat_completion_stream_request(request())
        .collect::<Vec<_>>()
        .await
        .into_iter()
        .collect::<Result<Vec<_>, _>>()
        .expect("JSON stream fallback");
    assert_eq!(
        chunks
            .iter()
            .filter_map(|chunk| chunk.content.as_deref())
            .collect::<String>(),
        "同步中文正文"
    );
    assert_eq!(
        chunks
            .iter()
            .filter_map(|chunk| chunk.reasoning_content.as_deref())
            .collect::<String>(),
        "简短思考"
    );
    assert_eq!(chunks.iter().filter(|chunk| chunk.done).count(), 1);
}

#[tokio::test]
async fn provider_transport_stream_keeps_http_status_and_retry_after() {
    let fixture = fixture(FixtureMode::RateLimit).await;
    let chunks = client(&fixture.base_url)
        .chat_completion_stream_request(request())
        .collect::<Vec<_>>()
        .await;
    assert_eq!(chunks.len(), 1);
    let error = chunks.into_iter().next().unwrap().expect_err("rate limit");
    assert_eq!(error.status_code, Some(429));
    assert_eq!(error.retry_after_seconds, Some(7));
    assert!(error.message.contains("local rate limit"));
}

#[tokio::test]
async fn reqwest_transport_explicit_proxy_routes_without_external_dns() {
    // 只验证 reqwest builder 层的代理能力；不修改进程级代理环境变量。
    let captured = Arc::new(Mutex::new(None));
    async fn proxy(
        State(captured): State<Arc<Mutex<Option<String>>>>,
        OriginalUri(uri): OriginalUri,
    ) -> Json<Value> {
        *captured.lock().await = Some(uri.to_string());
        Json(json!({"proxied": true}))
    }
    let app = Router::new().fallback(proxy).with_state(captured.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let client = reqwest::Client::builder()
        .proxy(reqwest::Proxy::all(format!("http://{address}")).unwrap())
        .timeout(Duration::from_secs(5))
        .build()
        .unwrap();
    let result = client
        .get("http://provider.invalid/v1/models")
        .send()
        .await
        .expect("proxy response")
        .json::<Value>()
        .await;
    server.abort();
    assert_eq!(result.unwrap(), json!({"proxied": true}));
    assert_eq!(
        captured.lock().await.as_deref(),
        Some("http://provider.invalid/v1/models")
    );
}

#[tokio::test]
async fn reqwest_transport_custom_ca_trusts_only_explicit_fixture_root() {
    use std::{
        io::BufRead,
        process::{Child, Command, Stdio},
    };

    struct ChildGuard(Child);
    impl Drop for ChildGuard {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    // 验证 native TLS builder 的自定义 CA 能力，不声称 Provider 已有 CA 配置入口。
    let python = std::env::var("MUMU_TEST_PYTHON")
        .unwrap_or_else(|_| if cfg!(windows) { "python" } else { "python3" }.to_owned());
    let script =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/provider_tls_fixture.py");
    let mut child = ChildGuard(
        Command::new(python)
            .args(["-X", "utf8"])
            .arg(script)
            .stdout(Stdio::piped())
            .spawn()
            .expect("start local TLS fixture"),
    );
    let stdout = child.0.stdout.take().expect("fixture stdout");
    let port = tokio::time::timeout(
        Duration::from_secs(5),
        tokio::task::spawn_blocking(move || {
            let mut line = String::new();
            std::io::BufReader::new(stdout)
                .read_line(&mut line)
                .expect("fixture startup line");
            line.trim().parse::<u16>().expect("fixture bound port")
        }),
    )
    .await
    .expect("TLS fixture startup timeout")
    .expect("startup reader");
    let url = format!("https://127.0.0.1:{port}/");
    let untrusted = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(5))
        .build()
        .unwrap()
        .get(&url)
        .send()
        .await;
    assert!(
        untrusted.is_err(),
        "untrusted local CA must not be accepted implicitly"
    );

    let certificate = reqwest::Certificate::from_pem(include_bytes!(
        "../../../../tools/fixtures/provider-tls/ca.pem"
    ))
    .expect("test root certificate");
    let response = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(5))
        .add_root_certificate(certificate)
        .build()
        .unwrap()
        .get(&url)
        .send()
        .await
        .expect("explicit fixture CA")
        .json::<Value>()
        .await
        .expect("TLS payload");
    assert_eq!(response, json!({"tls": true}));
}

#[tokio::test]
async fn provider_transport_unicode_survives_other_provider_boundaries() {
    use crate::ai::clients::{anthropic::AnthropicClient, gemini::GeminiClient};
    for mode in [FixtureMode::Anthropic, FixtureMode::Gemini] {
        let fixture = fixture(mode).await;
        let mut stream = match mode {
            FixtureMode::Anthropic => AnthropicClient::new("fixture", &fixture.base_url)
                .chat_completion_stream_request(request()),
            _ => GeminiClient::new("fixture", &fixture.base_url)
                .chat_completion_stream_request(request()),
        };
        let text = stream.next().await.unwrap().unwrap();
        assert_eq!(text.content.as_deref(), Some("中文🌊"));
        assert!(stream.next().await.unwrap().unwrap().done);
        assert!(stream.next().await.is_none());
    }
}

#[tokio::test]
async fn provider_transport_late_error_fails_stream_and_audit() {
    use crate::ai::{config::AIConfig, execution_trace::AIExecutionOutcome, service::AIService};
    let fixture = fixture(FixtureMode::LateError).await;
    let service = AIService::new(AIConfig {
        provider: "openai".into(),
        api_key: "fixture".into(),
        base_url: fixture.base_url.clone(),
        model: "fixture-model".into(),
        ..Default::default()
    });
    let mut tracked = service.generate_text_stream_tracked("test".into(), None, None, true);
    assert_eq!(
        tracked
            .stream
            .next()
            .await
            .unwrap()
            .unwrap()
            .content
            .as_deref(),
        Some("部分正文")
    );
    assert_eq!(
        tracked.stream.next().await.unwrap().unwrap_err().message,
        "quota exhausted"
    );
    assert!(tracked.stream.next().await.is_none());
    assert_eq!(
        tracked.completion.await.unwrap().outcome,
        AIExecutionOutcome::Failed
    );
    assert_eq!(fixture.requests.lock().await.len(), 1);
    let text = "data: {\"choices\":[{\"delta\":{\"content\":\"片段\"}}]}\ndata:{\"error\":\"late\"}\ndata: [DONE]\n";
    assert_eq!(OpenAIClient::parse_stream_text(text).unwrap_err(), "late");
}
