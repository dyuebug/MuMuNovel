//! 三个模型客户端使用的逐行 JSON SSE 传输层，供应商字段由各客户端解释。
use crate::ai::types::AIRequestError;
use futures::{Stream, StreamExt};
use serde_json::Value;

#[derive(Debug, PartialEq)]
pub(super) enum Frame {
    Json(Value),
    Done,
}

pub(super) fn parse_line(line: &str) -> Result<Option<Frame>, String> {
    let Some(data) = line.trim().strip_prefix("data:").map(str::trim) else {
        return Ok(None);
    };
    match data {
        "" => return Ok(None),
        "[DONE]" => return Ok(Some(Frame::Done)),
        _ => {}
    }
    let event: Value =
        serde_json::from_str(data).map_err(|_| "invalid JSON in model SSE frame".to_owned())?;
    // 供应商在 HTTP 200 之后仍可能报告错误。不能把此前的部分正文当成成功响应。
    if let Some(error) = event.get("error").filter(|error| !error.is_null()) {
        let message = error
            .get("message")
            .and_then(Value::as_str)
            .or_else(|| error.as_str())
            .unwrap_or("model stream failed");
        return Err(message.to_owned());
    }
    Ok(Some(Frame::Json(event)))
}

pub(super) struct Reader<S> {
    stream: S,
    buffer: Vec<u8>,
    start: usize,
    eof: bool,
}

impl<S, B, E> Reader<S>
where
    S: Stream<Item = Result<B, E>> + Unpin,
    B: AsRef<[u8]>,
    E: std::fmt::Display,
{
    pub(super) fn new(stream: S) -> Self {
        Self {
            stream,
            buffer: Vec::new(),
            start: 0,
            eof: false,
        }
    }

    pub(super) async fn next(&mut self) -> Result<Option<Frame>, AIRequestError> {
        let mut scan = self.start;
        loop {
            // 按字节寻找换行。仅在读取下一块前移走已消费的前缀。
            let end = if let Some(n) = self.buffer[scan..].iter().position(|&b| b == b'\n') {
                scan + n + 1
            } else {
                self.buffer.drain(..self.start);
                self.start = 0;
                if self.eof {
                    return Ok(None);
                }
                match self.stream.next().await {
                    Some(Ok(chunk)) => {
                        scan = self.buffer.len();
                        self.buffer.extend_from_slice(chunk.as_ref());
                        continue;
                    }
                    Some(Err(e)) => return Err(AIRequestError::new(format!("stream error: {e}"))),
                    None => {
                        self.eof = true;
                        if self.buffer.is_empty() {
                            return Ok(None);
                        }
                        self.buffer.len()
                    }
                }
            };
            let line = std::str::from_utf8(&self.buffer[self.start..end])
                .map_err(|_| AIRequestError::new("invalid UTF-8 in model SSE frame"))?;
            self.start = end;
            scan = end;
            if let Some(frame) = parse_line(line).map_err(AIRequestError::new)? {
                return Ok(Some(frame));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn split_every_byte_across_lines_and_preserve_unicode() {
        let payload = ": keepalive\r\n\r\ndata:{\"text\":\"中文🌊\"}\r\n\ndata: {\"args\":\"北京\"}\ndata: [DONE]";
        let chunks = payload.as_bytes().chunks(1).map(Ok::<_, &str>);
        let mut reader = Reader::new(futures::stream::iter(chunks));
        for expected in [
            serde_json::json!({"text":"中文🌊"}),
            serde_json::json!({"args":"北京"}),
        ] {
            assert_eq!(reader.next().await.unwrap(), Some(Frame::Json(expected)));
        }
        assert_eq!(reader.next().await.unwrap(), Some(Frame::Done));
    }

    #[tokio::test]
    async fn one_chunk_can_contain_content_then_a_failure() {
        let data =
            "data: {\"text\":\"正文\"}\ndata: {\"error\":{\"message\":\"quota\"}}\ndata: [DONE]\n";
        let mut reader = Reader::new(futures::stream::iter([Ok::<_, &str>(data.as_bytes())]));
        assert!(matches!(reader.next().await, Ok(Some(Frame::Json(_)))));
        assert_eq!(reader.next().await.unwrap_err().message, "quota");
        assert!(parse_line("data: {").is_err());
        assert!(parse_line("data:{\"error\":\"error\"}").is_err());
    }
}
