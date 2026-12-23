//! 两种修复共用草稿边界和字段规范化。是否重试、保留哪个候选仍由各流程决定。
use serde_json::{Map, Value};

pub(super) fn build_repair_prompt(
    base_prompt: &str,
    repair_suffix: &str,
    current_content: Option<&str>,
) -> String {
    [
        base_prompt,
        repair_suffix,
        "Previous draft to rewrite:\n<<<CHAPTER_DRAFT",
        current_content.unwrap_or_default(),
        "CHAPTER_DRAFT>>>",
    ]
    .into_iter()
    .map(str::trim)
    .filter(|section| !section.is_empty())
    .collect::<Vec<_>>()
    .join("\n\n")
}

pub(super) fn trimmed_string_field(value: &Value, key: &str) -> Option<String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(ToString::to_string)
}

pub(super) fn insert_f64(map: &mut Map<String, Value>, key: &str, value: f64) {
    if let Some(number) = serde_json::Number::from_f64(value) {
        map.insert(key.to_string(), Value::Number(number));
    }
}

pub(super) fn value_to_i64(value: &Value) -> Option<i64> {
    value
        .as_i64()
        .or_else(|| value.as_u64().and_then(|number| i64::try_from(number).ok()))
        .or_else(|| value.as_f64().map(|number| number as i64))
        .or_else(|| value.as_str()?.trim().parse::<i64>().ok())
}
