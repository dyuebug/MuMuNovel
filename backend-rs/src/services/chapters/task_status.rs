//! 单章和批量共用任务表。命令预检、查询和事务条件使用同一组状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ChapterTaskStatus {
    Pending,
    Running,
    Completed,
    Failed,
    Cancelled,
    Unknown,
}

impl ChapterTaskStatus {
    pub(crate) const PENDING: &'static str = "pending";
    pub(crate) const RUNNING: &'static str = "running";
    pub(crate) const COMPLETED: &'static str = "completed";
    pub(crate) const FAILED: &'static str = "failed";
    pub(crate) const CANCELLED: &'static str = "cancelled";
    pub(crate) const ACTIVE: [&'static str; 2] = [Self::PENDING, Self::RUNNING];
    pub(crate) const RESUMABLE: [&'static str; 2] = [Self::FAILED, Self::CANCELLED];

    pub(crate) fn from_status(status: &str) -> Self {
        match status {
            Self::PENDING => Self::Pending,
            Self::RUNNING => Self::Running,
            Self::COMPLETED => Self::Completed,
            Self::FAILED => Self::Failed,
            Self::CANCELLED => Self::Cancelled,
            _ => Self::Unknown,
        }
    }

    pub(crate) fn can_cancel(status: &str) -> bool {
        Self::ACTIVE.contains(&status)
    }

    pub(crate) fn can_resume(status: &str) -> bool {
        Self::RESUMABLE.contains(&status)
    }
}

#[cfg(test)]
mod tests {
    use super::ChapterTaskStatus as Status;

    #[test]
    fn commands_are_mutually_exclusive_and_unknown_states_are_read_only() {
        for (value, expected, cancel, resume) in [
            ("pending", Status::Pending, true, false),
            ("running", Status::Running, true, false),
            ("completed", Status::Completed, false, false),
            ("failed", Status::Failed, false, true),
            ("cancelled", Status::Cancelled, false, true),
            ("queued", Status::Unknown, false, false),
            ("", Status::Unknown, false, false),
        ] {
            assert_eq!(Status::from_status(value), expected);
            assert_eq!(Status::can_cancel(value), cancel);
            assert_eq!(Status::can_resume(value), resume);
        }
    }
}
