//! 人工接管时只投影已提交的运行与步骤状态，避免把生成正文或模型响应带入任务摘要。
use super::{repository::ClaimedNovelAutopilotStep, router::AutopilotStepPlan};
use crate::models::novel_autopilot_run;
use serde_json::{json, Value};

pub(super) fn waiting_human_view(
    run: &novel_autopilot_run::Model,
    terminal: &ClaimedNovelAutopilotStep,
    step: &AutopilotStepPlan,
    reason_code: &str,
) -> Value {
    json!({
        "run_id": run.id,
        "run_status": run.status,
        "run_epoch": run.epoch,
        "run_version": run.version,
        "dispatch_status": "waiting_human",
        "reason_code": reason_code,
        "step_id": terminal.step.id,
        "step_type": step.step_type,
        "step_status": terminal.step.status,
    })
}
