//! 角色与组织共用项目资料。交互生成允许同步模板，自动创作的只读规划不触发同步。
use crate::models::{character, project};
use crate::services::prompts::prompt_template::PromptTemplateService;
use sea_orm::{ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter, QueryOrder, QuerySelect};
use std::collections::HashMap;

pub(crate) async fn load_interactive_template(
    db: &DatabaseConnection,
    user_id: &str,
    key: &str,
    missing: &str,
) -> Result<String, String> {
    let _ = PromptTemplateService::sync_managed_templates_for_user(db, user_id).await;

    if let Some(template) = PromptTemplateService::find_user_template(db, user_id, key).await? {
        if template.is_active {
            let content = template.template_content.trim();
            if !content.is_empty() {
                return Ok(content.to_string());
            }
        }
    }

    PromptTemplateService::system_template_info(key)
        .map(|template| template.content.clone())
        .ok_or_else(|| missing.to_string())
}

pub(crate) fn render_prompt(
    template: &str,
    context: String,
    user_input: String,
) -> Result<String, String> {
    let params = HashMap::from([
        ("project_context".to_owned(), context),
        ("user_input".to_owned(), user_input),
    ]);
    PromptTemplateService::format_prompt(template, &params)
}

pub(crate) struct CastContext {
    world: String,
    existing_info: String,
}

impl CastContext {
    pub(crate) async fn load(
        db: &DatabaseConnection,
        project: &project::Model,
    ) -> Result<Self, String> {
        let existing_characters = character::Entity::find()
            .filter(character::Column::ProjectId.eq(&project.id))
            .order_by_desc(character::Column::CreatedAt)
            .limit(10)
            .all(db)
            .await
            .map_err(|error| error.to_string())?;

        let mut character_list = Vec::new();
        let mut organization_list = Vec::new();
        for item in &existing_characters {
            if item.is_organization {
                organization_list.push(format!(
                    "- {} [{}]",
                    item.name,
                    item.organization_type.as_deref().unwrap_or("组织")
                ));
            } else {
                character_list.push(format!(
                    "- {}（{}）",
                    item.name,
                    item.role_type.as_deref().unwrap_or("未知")
                ));
            }
        }

        let mut existing_info = String::new();
        if !character_list.is_empty() {
            existing_info.push_str("\n已有角色：\n");
            existing_info.push_str(&character_list.join("\n"));
        }
        if !organization_list.is_empty() {
            existing_info.push_str("\n\n已有组织：\n");
            existing_info.push_str(&organization_list.join("\n"));
        }

        let world = format!(
        "项目信息：\n- 书名：{}\n- 主题：{}\n- 类型：{}\n- 时间背景：{}\n- 地理位置：{}\n- 氛围基调：{}\n- 世界规则：{}",
        project.title,
        project.theme.as_deref().unwrap_or("未设定"),
        project.genre.as_deref().unwrap_or("未设定"),
        project.world_time_period.as_deref().unwrap_or("未设定"),
        project.world_location.as_deref().unwrap_or("未设定"),
        project.world_atmosphere.as_deref().unwrap_or("未设定"),
        project.world_rules.as_deref().unwrap_or("未设定"),
    );
        Ok(Self {
            world,
            existing_info,
        })
    }

    pub(crate) fn organization(self) -> String {
        format!("{}\n{}", self.world, self.existing_info)
    }

    pub(crate) fn character(self, careers: &str) -> String {
        format!("{}{}{}\n", self.world, self.existing_info, careers)
    }
}

#[cfg(test)]
mod tests {
    use super::CastContext;
    fn context() -> CastContext {
        CastContext {
            world: "世界".to_owned(),
            existing_info: "\n已有角色".to_owned(),
        }
    }

    #[test]
    fn preserves_role_specific_spacing_and_career_section() {
        assert_eq!(context().character("\n职业"), "世界\n已有角色\n职业\n");
        assert_eq!(context().organization(), "世界\n\n已有角色");
    }
}
