use super::*;

#[cfg(feature = "mcp")]
async fn assert_session_contract(manager: &McpClientManager) {
    assert!(manager.is_registered("user", "fixture").await);
    let tools = manager
        .list_tools("user", "fixture")
        .await
        .expect("list tools");
    assert_eq!(tools[0]["name"], "echo");
    assert_eq!(tools[0]["description"], "Local deterministic echo");
    assert_eq!(tools[0]["inputSchema"]["type"], "object");
    assert_eq!(
        manager
            .list_tools("user", "fixture")
            .await
            .expect("cached tools"),
        tools
    );
    assert_eq!(manager.cache_stats_snapshot().await["total_hits"], 1);
    assert_eq!(
        manager.session_stats_snapshot().await[0]["request_count"],
        1
    );

    // 读缓存不得掩盖用户隔离；另一个用户没有已注册会话。
    assert!(manager.list_tools("other-user", "fixture").await.is_err());
    let result = manager
        .call_tool(
            "user",
            "fixture",
            "echo",
            Some(&json!({"text": "中文 echo"})),
        )
        .await
        .expect("tool result");
    assert_eq!(result["isError"], false);
    assert_eq!(
        result["content"][0],
        json!({"type": "text", "text": "中文 echo"})
    );
    assert_eq!(
        result["content"][1],
        json!({"type": "text", "text": "env-forwarded"})
    );
    assert_eq!(
        result["content"][2],
        json!({"type": "image", "data": "AA==", "mimeType": "image/png"})
    );
    assert_eq!(result["content"][3]["type"], "resource");
    assert_eq!(result["content"][3]["resource"]["uri"], "fixture://note");

    let error = manager
        .call_tool("user", "fixture", "fail", Some(&json!({})))
        .await
        .expect_err("peer error must propagate");
    assert!(error.contains("fixture tool failure"));
    let metrics = manager.metrics_snapshot(None).await;
    assert_eq!(metrics["fixture.echo"]["success_calls"], 1);
    assert_eq!(metrics["fixture.fail"]["failed_calls"], 1);
    manager
        .disconnect("user", "fixture")
        .await
        .expect("disconnect");
    assert!(!manager.is_registered("user", "fixture").await);
    assert_eq!(manager.cache_stats_snapshot().await["total_entries"], 0);
    assert!(manager
        .call_tool("user", "fixture", "echo", None)
        .await
        .is_err());
}

#[cfg(feature = "mcp-stdio")]
#[tokio::test]
async fn feature_stdio_preserves_handshake_tools_results_cache_and_disconnect() {
    let manager = McpClientManager::new();
    let python = std::env::var("MUMU_TEST_PYTHON")
        .unwrap_or_else(|_| if cfg!(windows) { "python" } else { "python3" }.to_owned());
    let fixture =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/mcp_stdio_fixture.py");
    tokio::time::timeout(std::time::Duration::from_secs(15), async {
        manager
            .connect_stdio(
                "user",
                "fixture",
                &python,
                &[
                    "-X".to_owned(),
                    "utf8".to_owned(),
                    fixture.to_string_lossy().into_owned(),
                ],
                Some(&json!({"MUMU_MCP_FIXTURE_MARKER": "env-forwarded"})),
            )
            .await
            .expect("stdio initialize");
        assert_session_contract(&manager).await;
    })
    .await
    .expect("stdio fixture must finish promptly");
}

#[cfg(feature = "mcp-http")]
#[tokio::test]
async fn feature_http_preserves_handshake_tools_results_cache_and_disconnect() {
    use axum::{
        extract::State,
        http::{HeaderMap, StatusCode},
        response::{IntoResponse, Response},
        routing::post,
        Json, Router,
    };

    type Calls = Arc<Mutex<Vec<(String, HeaderMap)>>>;
    async fn handle(
        State(calls): State<Calls>,
        headers: HeaderMap,
        Json(request): Json<Value>,
    ) -> Response {
        let method = request["method"].as_str().expect("RPC method");
        calls.lock().await.push((method.to_owned(), headers));
        if request.get("id").is_none() {
            return StatusCode::ACCEPTED.into_response();
        }
        let result = match method {
            "initialize" => json!({
                "protocolVersion": request["params"]["protocolVersion"],
                "capabilities": {"tools": {}},
                "serverInfo": {"name": "local-fixture", "version": "1"},
            }),
            "tools/list" => json!({"tools": [{
                "name": "echo", "description": "Local deterministic echo",
                "inputSchema": {"type": "object", "properties": {"text": {"type": "string"}}},
            }]}),
            "tools/call" if request["params"]["name"] == "fail" => {
                return Json(json!({"jsonrpc": "2.0", "id": request["id"], "error": {
                    "code": -32601, "message": "fixture tool failure",
                }}))
                .into_response();
            }
            "tools/call" => json!({"content": [
                {"type": "text", "text": request["params"]["arguments"]["text"]},
                {"type": "text", "text": "env-forwarded"},
                {"type": "image", "data": "AA==", "mimeType": "image/png"},
                {"type": "resource", "resource": {"uri": "fixture://note", "mimeType": "text/plain", "text": "fixture note"}},
            ], "isError": false}),
            _ => panic!("unexpected fixture RPC: {method}"),
        };
        let mut response =
            Json(json!({"jsonrpc": "2.0", "id": request["id"], "result": result})).into_response();
        response
            .headers_mut()
            .insert("mcp-session-id", "fixture-session".parse().unwrap());
        response
    }
    async fn delete_session(State(calls): State<Calls>, headers: HeaderMap) -> StatusCode {
        calls.lock().await.push(("DELETE".to_owned(), headers));
        StatusCode::OK
    }
    let calls: Calls = Arc::new(Mutex::new(Vec::new()));
    let app = Router::new()
        .route(
            "/mcp",
            post(handle)
                .get(|| async { StatusCode::METHOD_NOT_ALLOWED })
                .delete(delete_session),
        )
        .with_state(calls.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("local listener");
    let address = listener.local_addr().expect("local address");
    let server =
        tokio::spawn(async move { axum::serve(listener, app).await.expect("serve fixture") });
    let manager = McpClientManager::new();
    let outcome = tokio::time::timeout(std::time::Duration::from_secs(15), async {
        manager
            .connect_sse("user", "fixture", &format!("http://{address}/mcp"))
            .await
            .expect("HTTP initialize");
        assert_session_contract(&manager).await;
    })
    .await;
    server.abort();
    outcome.expect("HTTP fixture must finish promptly");
    let calls = calls.lock().await;
    assert_eq!(
        calls
            .iter()
            .filter(|(method, _)| method == "tools/list")
            .count(),
        1
    );
    assert!(calls.iter().any(|(method, _)| method == "initialize"));
    assert!(calls
        .iter()
        .any(|(method, _)| method == "notifications/initialized"));
    assert!(calls.iter().any(|(method, _)| method == "DELETE"));
    for (method, headers) in calls.iter().filter(|(method, _)| method != "initialize") {
        assert_eq!(
            headers.get("mcp-session-id").unwrap(),
            "fixture-session",
            "{method}"
        );
        assert!(headers.contains_key("mcp-protocol-version"), "{method}");
    }
}

#[cfg(not(feature = "mcp-http"))]
#[tokio::test]
async fn feature_disabled_http_is_explicit_and_does_not_register() {
    let manager = McpClientManager::new();
    let error = manager
        .connect_sse("user", "fixture", "http://127.0.0.1:1/mcp")
        .await
        .expect_err("HTTP transport excluded");
    assert!(error.contains("mcp-http"));
    assert!(!manager.is_registered("user", "fixture").await);
}

#[cfg(not(feature = "mcp-stdio"))]
#[tokio::test]
async fn feature_disabled_stdio_is_explicit_and_does_not_spawn_or_register() {
    let manager = McpClientManager::new();
    let error = manager
        .connect_stdio("user", "fixture", "must-not-exist", &[], None)
        .await
        .expect_err("stdio transport excluded");
    assert!(error.contains("mcp-stdio"));
    assert!(!manager.is_registered("user", "fixture").await);
}

#[cfg(not(feature = "mcp"))]
#[tokio::test]
async fn feature_disabled_mcp_rejects_tool_operations_explicitly() {
    let manager = McpClientManager::new();
    assert!(manager
        .list_tools("user", "fixture")
        .await
        .unwrap_err()
        .contains("未启用 MCP"));
    assert!(manager
        .call_tool("user", "fixture", "echo", None)
        .await
        .unwrap_err()
        .contains("未启用 MCP"));
    assert!(manager.session_stats_snapshot().await.is_empty());
}
