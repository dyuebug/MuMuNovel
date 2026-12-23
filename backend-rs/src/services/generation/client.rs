//! 普通文本生成的配置与调用边界。领域层负责解释结果、决定重试和写入。
use sea_orm::DatabaseConnection;
use serde_json::Value;
use tokio_stream::{Stream, StreamExt};

use crate::ai::{service::AIService, types::AIStreamChunk};
use crate::services::{system::settings::SettingsService, wizard::setup::clean_json_response};

pub(crate) struct GenerationClient {
    service: AIService,
    pub provider: String,
    pub model: String,
}

impl GenerationClient {
    pub(crate) async fn load(
        db: &DatabaseConnection,
        user_id: &str,
        provider: Option<&str>,
        model: Option<&str>,
        temperature: Option<f64>,
    ) -> Result<Self, String> {
        let config =
            SettingsService::build_ai_config(db, user_id, provider, model, temperature).await?;
        Ok(Self {
            provider: config.provider.clone(),
            model: config.model.clone(),
            service: AIService::new(config),
        })
    }

    pub(crate) async fn generate(&self, prompt: &str) -> Result<String, String> {
        self.service
            .generate_text(prompt, None, None)
            .await
            .map(|response| response.content)
    }

    /// 保留原始文本供生成历史使用。解析错误的业务文案由调用方指定。
    pub(crate) async fn generate_json(
        &self,
        prompt: &str,
        invalid_json: &str,
    ) -> Result<(Value, String), String> {
        let raw = self.generate(prompt).await?;
        let value = parse_json(&raw, invalid_json)?;
        Ok((value, raw))
    }

    pub(crate) async fn stream_text(&self, system: &str, user: &str) -> Result<String, String> {
        let stream =
            self.service
                .generate_text_stream(user.to_owned(), Some(system.to_owned()), None);
        collect_strict(stream).await
    }
}

fn parse_json(raw: &str, invalid_json: &str) -> Result<Value, String> {
    serde_json::from_str(&clean_json_response(raw))
        .map_err(|error| format!("{invalid_json}: {error}"))
}

/// 灵感生成需要读到流结束，任何错误都使本次结果失效，包括 done 后的错误。
async fn collect_strict(
    stream: impl Stream<Item = Result<AIStreamChunk, String>>,
) -> Result<String, String> {
    tokio::pin!(stream);
    let mut text = String::new();
    while let Some(chunk) = stream.next().await {
        if let Some(content) = chunk?.content {
            text.push_str(&content);
        }
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chunk(text: &str) -> AIStreamChunk {
        AIStreamChunk {
            content: Some(text.to_owned()),
            reasoning_content: Some("推理".to_owned()),
            tool_calls: None,
            done: true,
            finish_reason: None,
        }
    }

    #[tokio::test]
    async fn strict_stream_uses_only_content_and_propagates_late_errors() {
        let text = collect_strict(tokio_stream::iter([Ok(chunk("甲")), Ok(chunk("乙"))])).await;
        assert_eq!(text, Ok("甲乙".to_owned()));
        let error = collect_strict(tokio_stream::iter([
            Ok(chunk("部分")),
            Err("失败".to_owned()),
            Ok(chunk("忽略")),
        ]))
        .await;
        assert_eq!(error, Err("失败".to_owned()));
    }

    #[test]
    fn parses_fenced_json_and_preserves_domain_error_prefix() {
        let value = parse_json("```json\n{\"name\":\"星\"}\n```", "角色").unwrap();
        assert_eq!(value["name"], "星");
        assert!(parse_json("invalid", "组织")
            .unwrap_err()
            .starts_with("组织: "));
    }
}
