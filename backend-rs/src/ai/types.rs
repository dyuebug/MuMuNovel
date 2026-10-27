use chrono::{DateTime, Utc};
use reqwest::header::{HeaderMap, RETRY_AFTER};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fmt;

pub(crate) const AI_REQUEST_RETRY_AFTER_MAX_SECONDS: u64 = 15 * 60;

pub(crate) fn retry_after_seconds_from_headers(
    headers: &HeaderMap,
    now: DateTime<Utc>,
) -> Option<u64> {
    let value = headers.get(RETRY_AFTER)?.to_str().ok()?.trim();
    if !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit()) {
        let seconds = value.bytes().fold(0_u64, |seconds, byte| {
            seconds
                .saturating_mul(10)
                .saturating_add(u64::from(byte - b'0'))
                .min(AI_REQUEST_RETRY_AFTER_MAX_SECONDS)
        });
        return Some(seconds);
    }

    let not_before = DateTime::parse_from_rfc2822(value)
        .ok()?
        .with_timezone(&Utc);
    let seconds = not_before.signed_duration_since(now).num_seconds();
    (seconds > 0).then(|| (seconds as u64).min(AI_REQUEST_RETRY_AFTER_MAX_SECONDS))
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ChatMessage {
    pub role: String,
    pub content: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ToolDef {
    #[serde(rename = "type")]
    pub tool_type: String,
    pub function: ToolFunction,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ToolFunction {
    pub name: String,
    pub description: String,
    pub parameters: serde_json::Value,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ToolChoiceFunction {
    pub name: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum ToolChoice {
    Auto,
    None,
    Required,
    Function(ToolChoiceFunction),
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct CompletionRequestRef<'a> {
    pub(crate) messages: &'a [ChatMessage],
    pub(crate) model: &'a str,
    pub(crate) temperature: f64,
    pub(crate) max_tokens: u32,
    pub(crate) system_prompt: Option<&'a str>,
    pub(crate) tools: Option<&'a [ToolDef]>,
    pub(crate) tool_choice: Option<&'a ToolChoice>,
}

impl<'a> CompletionRequestRef<'a> {
    pub(crate) fn with_model<'b>(self, model: &'b str) -> CompletionRequestRef<'b>
    where
        'a: 'b,
    {
        CompletionRequestRef {
            messages: self.messages,
            model,
            temperature: self.temperature,
            max_tokens: self.max_tokens,
            system_prompt: self.system_prompt,
            tools: self.tools,
            tool_choice: self.tool_choice,
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct OwnedCompletionRequest {
    pub(crate) messages: Vec<ChatMessage>,
    pub(crate) model: String,
    pub(crate) temperature: f64,
    pub(crate) max_tokens: u32,
    pub(crate) system_prompt: Option<String>,
    pub(crate) tools: Option<Vec<ToolDef>>,
    pub(crate) tool_choice: Option<ToolChoice>,
}

impl OwnedCompletionRequest {
    pub(crate) fn as_ref(&self) -> CompletionRequestRef<'_> {
        CompletionRequestRef {
            messages: &self.messages,
            model: &self.model,
            temperature: self.temperature,
            max_tokens: self.max_tokens,
            system_prompt: self.system_prompt.as_deref(),
            tools: self.tools.as_deref(),
            tool_choice: self.tool_choice.as_ref(),
        }
    }

    pub(crate) fn with_model(&self, model: impl Into<String>) -> Self {
        let mut request = self.clone();
        request.model = model.into();
        request
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ToolCall {
    pub id: String,
    #[serde(rename = "type")]
    pub call_type: String,
    pub function: ToolCallFunction,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ToolCallFunction {
    pub name: String,
    pub arguments: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AIResponse {
    pub content: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning_content: Option<String>,
    pub tool_calls: Option<Vec<ToolCall>>,
    pub finish_reason: Option<String>,
    pub transport_diagnostics: Option<Value>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AIStreamChunk {
    pub content: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning_content: Option<String>,
    pub tool_calls: Option<Vec<ToolCall>>,
    pub done: bool,
    pub finish_reason: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AIRequestError {
    pub message: String,
    pub transport_diagnostics: Option<Value>,
    pub status_code: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_after_seconds: Option<u64>,
}

impl AIRequestError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            transport_diagnostics: None,
            status_code: None,
            retry_after_seconds: None,
        }
    }

    pub fn with_transport_status_and_retry_after(
        message: impl Into<String>,
        transport_diagnostics: Value,
        status_code: Option<u16>,
        retry_after_seconds: Option<u64>,
    ) -> Self {
        Self {
            message: message.into(),
            transport_diagnostics: Some(transport_diagnostics),
            status_code,
            retry_after_seconds,
        }
    }
}

impl fmt::Display for AIRequestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for AIRequestError {}

#[cfg(test)]
mod tests {
    use chrono::{TimeZone, Utc};
    use reqwest::header::{HeaderMap, HeaderValue, RETRY_AFTER};

    use super::{
        retry_after_seconds_from_headers, ChatMessage, OwnedCompletionRequest, ToolChoice,
        ToolChoiceFunction, ToolDef, ToolFunction, AI_REQUEST_RETRY_AFTER_MAX_SECONDS,
    };

    fn retry_after(value: &str) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(
            RETRY_AFTER,
            HeaderValue::from_str(value).expect("valid test header"),
        );
        headers
    }

    #[test]
    fn retry_after_parses_delta_seconds_and_caps_large_values() {
        let now = Utc.with_ymd_and_hms(2026, 8, 7, 12, 0, 0).unwrap();

        assert_eq!(
            retry_after_seconds_from_headers(&retry_after("120"), now),
            Some(120)
        );
        assert_eq!(
            retry_after_seconds_from_headers(&retry_after("0"), now),
            Some(0)
        );
        assert_eq!(
            retry_after_seconds_from_headers(&retry_after("999999999999999999999999"), now),
            Some(AI_REQUEST_RETRY_AFTER_MAX_SECONDS)
        );
    }

    #[test]
    fn retry_after_parses_http_date_relative_to_fixed_now() {
        let now = Utc.with_ymd_and_hms(2026, 8, 7, 12, 0, 0).unwrap();

        assert_eq!(
            retry_after_seconds_from_headers(&retry_after("Fri, 07 Aug 2026 12:02:00 GMT"), now,),
            Some(120)
        );
    }

    #[test]
    fn retry_after_rejects_invalid_or_elapsed_http_dates() {
        let now = Utc.with_ymd_and_hms(2026, 8, 7, 12, 0, 0).unwrap();

        assert_eq!(
            retry_after_seconds_from_headers(&retry_after("invalid"), now),
            None
        );
        assert_eq!(
            retry_after_seconds_from_headers(&retry_after("Fri, 07 Aug 2026 11:59:59 GMT"), now,),
            None
        );
        assert_eq!(
            retry_after_seconds_from_headers(&HeaderMap::new(), now),
            None
        );
    }

    #[test]
    fn owned_completion_request_as_ref_preserves_all_fields() {
        let request = OwnedCompletionRequest {
            messages: vec![ChatMessage {
                role: "user".to_string(),
                content: "Write the next scene".to_string(),
            }],
            model: "test-model".to_string(),
            temperature: 0.65,
            max_tokens: 2048,
            system_prompt: Some("You are a novelist".to_string()),
            tools: Some(vec![ToolDef {
                tool_type: "function".to_string(),
                function: ToolFunction {
                    name: "lookup_memory".to_string(),
                    description: "Lookup story memory".to_string(),
                    parameters: serde_json::json!({"type": "object"}),
                },
            }]),
            tool_choice: Some(ToolChoice::Function(ToolChoiceFunction {
                name: "lookup_memory".to_string(),
            })),
        };

        let borrowed = request.as_ref();

        assert_eq!(borrowed.messages.len(), 1);
        assert_eq!(borrowed.messages[0].role, "user");
        assert_eq!(borrowed.messages[0].content, "Write the next scene");
        assert_eq!(borrowed.model, "test-model");
        assert_eq!(borrowed.temperature, 0.65);
        assert_eq!(borrowed.max_tokens, 2048);
        assert_eq!(borrowed.system_prompt, Some("You are a novelist"));
        let tools = borrowed.tools.expect("borrowed tools");
        assert_eq!(tools.len(), 1);
        assert_eq!(tools[0].tool_type, "function");
        assert_eq!(tools[0].function.name, "lookup_memory");
        assert!(matches!(
            borrowed.tool_choice,
            Some(ToolChoice::Function(function)) if function.name == "lookup_memory"
        ));
    }

    #[test]
    fn owned_completion_request_as_ref_preserves_optional_none_values() {
        let request = OwnedCompletionRequest {
            messages: Vec::new(),
            model: "minimal-model".to_string(),
            temperature: 0.0,
            max_tokens: 1,
            system_prompt: None,
            tools: None,
            tool_choice: None,
        };

        let borrowed = request.as_ref();

        assert!(borrowed.messages.is_empty());
        assert_eq!(borrowed.model, "minimal-model");
        assert_eq!(borrowed.temperature, 0.0);
        assert_eq!(borrowed.max_tokens, 1);
        assert_eq!(borrowed.system_prompt, None);
        assert!(borrowed.tools.is_none());
        assert_eq!(borrowed.tool_choice, None);
    }

    #[test]
    fn completion_request_model_derivation_preserves_every_other_field() {
        let request = OwnedCompletionRequest {
            messages: vec![ChatMessage {
                role: "user".to_string(),
                content: "Keep all request fields".to_string(),
            }],
            model: "primary-model".to_string(),
            temperature: 0.35,
            max_tokens: 4096,
            system_prompt: Some("System contract".to_string()),
            tools: Some(vec![ToolDef {
                tool_type: "function".to_string(),
                function: ToolFunction {
                    name: "lookup".to_string(),
                    description: "Lookup context".to_string(),
                    parameters: serde_json::json!({"type": "object"}),
                },
            }]),
            tool_choice: Some(ToolChoice::Required),
        };

        let owned_fallback = request.with_model("fallback-model");
        let borrowed_primary = request.as_ref();
        let borrowed_fallback = borrowed_primary.with_model("fallback-model");

        assert_eq!(owned_fallback.model, "fallback-model");
        assert_eq!(owned_fallback.messages.len(), request.messages.len());
        assert_eq!(owned_fallback.messages[0].role, request.messages[0].role);
        assert_eq!(
            owned_fallback.messages[0].content,
            request.messages[0].content
        );
        assert_eq!(owned_fallback.temperature, request.temperature);
        assert_eq!(owned_fallback.max_tokens, request.max_tokens);
        assert_eq!(owned_fallback.system_prompt, request.system_prompt);
        let fallback_tools = owned_fallback.tools.as_ref().expect("fallback tools");
        let primary_tools = request.tools.as_ref().expect("primary tools");
        assert_eq!(fallback_tools.len(), primary_tools.len());
        assert_eq!(
            fallback_tools[0].function.name,
            primary_tools[0].function.name
        );
        assert_eq!(owned_fallback.tool_choice, request.tool_choice);

        assert_eq!(borrowed_fallback.model, "fallback-model");
        assert!(std::ptr::eq(
            borrowed_fallback.messages,
            borrowed_primary.messages
        ));
        assert_eq!(borrowed_fallback.temperature, borrowed_primary.temperature);
        assert_eq!(borrowed_fallback.max_tokens, borrowed_primary.max_tokens);
        assert_eq!(
            borrowed_fallback.system_prompt,
            borrowed_primary.system_prompt
        );
        assert!(std::ptr::eq(
            borrowed_fallback.tools.expect("fallback tools"),
            borrowed_primary.tools.expect("primary tools")
        ));
        assert_eq!(borrowed_fallback.tool_choice, borrowed_primary.tool_choice);
    }
}
