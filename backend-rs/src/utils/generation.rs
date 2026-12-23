use serde_json::Value;

/// 业务事件与连接、编码和 HTTP 状态码映射分开。Payload 保留各用例的扩展数据。
#[derive(Debug, PartialEq)]
pub enum GenerationEvent {
    Progress {
        message: String,
        progress: u32,
        status: String,
    },
    Content(String),
    Reasoning(String),
    Result(Value),
    Payload(Value),
    Error {
        message: String,
        code: u16,
    },
    Done,
    Heartbeat,
}

impl GenerationEvent {
    pub fn progress(message: &str, progress: u32, status: &str) -> Self {
        Self::Progress {
            message: message.into(),
            progress: progress.min(100),
            status: status.into(),
        }
    }

    pub fn error(message: &str, code: u16) -> Self {
        Self::Error {
            message: message.into(),
            code,
        }
    }
}

pub struct GenerationProgress {
    current_progress: u32,
    task_name: String,
}

impl GenerationProgress {
    pub fn new(task_name: &str) -> Self {
        Self {
            current_progress: 0,
            task_name: task_name.to_string(),
        }
    }

    pub fn start(&mut self) -> GenerationEvent {
        self.current_progress = 0;
        GenerationEvent::progress(&format!("开始生成{}...", self.task_name), 0, "processing")
    }

    pub fn preparing(&mut self, message: Option<&str>) -> GenerationEvent {
        let progress = self.current_progress.clamp(15, 20);
        self.current_progress = progress;
        let msg = message.unwrap_or("准备中...");
        GenerationEvent::progress(msg, progress, "processing")
    }

    pub fn generating(
        &mut self,
        message: Option<&str>,
        progress_range: (u32, u32),
        char_count: usize,
        retry_count: Option<u32>,
    ) -> GenerationEvent {
        let base = progress_range.0;
        let range = progress_range.1.saturating_sub(base);
        let char_bonus = (char_count as f64 / 2000.0 * range as f64) as u32;
        let progress = (base + char_bonus).clamp(base, progress_range.1);
        self.current_progress = progress;

        let mut msg = message
            .unwrap_or(&format!("生成{}中...", self.task_name))
            .to_string();
        if char_count > 0 {
            msg = format!("生成{}中... ({}字符)", self.task_name, char_count);
        }
        if let Some(n) = retry_count {
            msg.push_str(&format!(" (重试 {}/{})", n, 3));
        }

        GenerationEvent::progress(&msg, progress, "processing")
    }

    pub fn complete(&mut self, message: Option<&str>) -> GenerationEvent {
        self.current_progress = 100;
        GenerationEvent::progress(
            message.unwrap_or(&format!("{}生成完成!", self.task_name)),
            100,
            "success",
        )
    }

    #[cfg(test)]
    pub fn current_progress(&self) -> u32 {
        self.current_progress
    }
}
