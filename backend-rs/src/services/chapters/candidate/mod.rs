pub(crate) mod executor;
pub(crate) mod executor_default_dependency;
pub(crate) mod executor_production_adapter;
pub(crate) mod finalize;
pub(crate) mod generation;
pub(crate) mod output;
pub(crate) mod record;
mod repair;
pub(crate) mod rerank;
pub(crate) mod route_gateway;
pub(crate) mod runtime_state;
pub(crate) mod targeted_final_repair;
pub(crate) mod word_budget_repair;

use serde_json::{Map, Value};

// 只复制结构化质量门信息，缺失时不覆盖已有诊断。
fn copy_quality_gate_into_metrics(
    quality_gate_plan: &Map<String, Value>,
    quality_metrics: &mut Map<String, Value>,
) {
    if let Some(quality_gate) = quality_gate_plan
        .get("quality_gate")
        .and_then(Value::as_object)
    {
        quality_metrics.insert(
            "quality_gate".to_string(),
            Value::Object(quality_gate.clone()),
        );
    }
}
