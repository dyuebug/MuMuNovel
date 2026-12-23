//! 单章生成按执行轮次隔离。断线时重新订阅已有任务，避免重复生成。

pub(crate) mod background_launch;
pub(crate) mod existing_background_task;
pub(crate) mod prepare;
pub(crate) mod result_lifecycle;
pub(crate) mod runtime_restore_workflow;
pub(crate) mod runtime_seed;
pub(crate) mod runtime_state;
pub(crate) mod stream_workflow;
