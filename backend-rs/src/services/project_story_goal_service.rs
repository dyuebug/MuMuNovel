//! 项目长期目标的纯文本投影，供大纲和章节共用，不依赖 wizard 或运行时。

fn trimmed_non_empty(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

pub(crate) fn build_project_long_term_goal(
    theme: Option<&str>,
    description: Option<&str>,
    story_creation_brief: Option<&str>,
    chapter_count: Option<usize>,
    target_word_count: Option<usize>,
) -> Option<String> {
    let mut parts = Vec::new();

    if let Some(theme) = trimmed_non_empty(theme) {
        parts.push(format!(
            "主线主题：{}，整本书需要围绕它持续升级冲突与选择。",
            theme
        ));
    }
    if let Some(description) = trimmed_non_empty(description) {
        let compact = description.chars().take(90).collect::<String>();
        parts.push(format!("项目简介：{}", compact));
    }
    if let Some(story_creation_brief) = trimmed_non_empty(story_creation_brief) {
        let compact = story_creation_brief.chars().take(90).collect::<String>();
        parts.push(format!("创作总控：{}", compact));
    }
    if let Some(chapter_count) = chapter_count.filter(|value| *value > 0) {
        parts.push(format!(
            "整体篇幅预计约 {} 章，推进时要兼顾起势、升级与回报收束。",
            chapter_count
        ));
    } else if let Some(target_word_count) = target_word_count.filter(|value| *value > 0) {
        parts.push(format!(
            "整体体量预计约 {} 字，推进时避免前松后挤。",
            target_word_count
        ));
    }

    if parts.is_empty() {
        None
    } else {
        Some(parts.join(" "))
    }
}
