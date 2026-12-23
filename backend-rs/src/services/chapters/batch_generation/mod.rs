//! 批量任务的读取、写入、恢复和状态投影。恢复前需校验上一次提交凭据。

pub(crate) mod read_context;
pub(crate) mod resume_task_command;
pub(crate) mod runtime_state;
pub(crate) mod task_payload_base;
pub(crate) mod write_workflow;
