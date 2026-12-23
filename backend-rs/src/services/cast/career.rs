use chrono::Utc;
use sea_orm::{
    ActiveModelTrait, ActiveValue::Set, ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter,
    QueryOrder,
};
use uuid::Uuid;

use crate::models::{career, project};

pub struct CareerService;

#[derive(Clone, Copy)]
pub struct CreateCareerInput<'a> {
    pub project_id: &'a str,
    pub name: &'a str,
    pub career_type: &'a str,
    pub description: Option<&'a str>,
    pub category: Option<&'a str>,
    pub stages: &'a str,
    pub max_stage: i32,
    pub requirements: Option<&'a str>,
    pub special_abilities: Option<&'a str>,
    pub worldview_rules: Option<&'a str>,
    pub attribute_bonuses: Option<&'a str>,
}

#[derive(Clone, Copy, Default)]
pub struct UpdateCareerInput<'a> {
    pub name: Option<&'a str>,
    pub description: Option<&'a str>,
    pub stages: Option<&'a str>,
    pub max_stage: Option<i32>,
    pub category: Option<&'a str>,
    pub requirements: Option<&'a str>,
    pub special_abilities: Option<&'a str>,
    pub worldview_rules: Option<&'a str>,
    pub attribute_bonuses: Option<&'a str>,
}

impl CareerService {
    async fn verify_project_access(
        db: &DatabaseConnection,
        project_id: &str,
        user_id: &str,
    ) -> Result<bool, String> {
        let exists = project::Entity::find()
            .filter(project::Column::Id.eq(project_id))
            .filter(project::Column::UserId.eq(user_id))
            .one(db)
            .await
            .map_err(|e| format!("{}", e))?;
        Ok(exists.is_some())
    }

    pub async fn create(
        db: &DatabaseConnection,
        user_id: &str,
        input: CreateCareerInput<'_>,
    ) -> Result<Option<career::Model>, String> {
        if !Self::verify_project_access(db, input.project_id, user_id).await? {
            return Ok(None);
        }
        let manual_input = CreateCareerInput {
            requirements: None,
            special_abilities: None,
            worldview_rules: None,
            attribute_bonuses: None,
            ..input
        };
        Self::insert(db, manual_input, "manual").await.map(Some)
    }

    /// Create a career with full fields — used by wizard generator
    pub async fn create_full(
        db: &DatabaseConnection,
        input: CreateCareerInput<'_>,
    ) -> Result<career::Model, String> {
        Self::insert(db, input, "ai").await
    }

    async fn insert(
        db: &DatabaseConnection,
        input: CreateCareerInput<'_>,
        source: &str,
    ) -> Result<career::Model, String> {
        let now = Utc::now().naive_utc();
        let model = career::ActiveModel {
            id: Set(Uuid::new_v4().to_string()),
            project_id: Set(input.project_id.to_string()),
            name: Set(input.name.to_string()),
            career_type: Set(input.career_type.to_string()),
            description: Set(input.description.map(str::to_string)),
            category: Set(input.category.map(str::to_string)),
            stages: Set(input.stages.to_string()),
            max_stage: Set(input.max_stage),
            requirements: Set(input.requirements.map(str::to_string)),
            special_abilities: Set(input.special_abilities.map(str::to_string)),
            worldview_rules: Set(input.worldview_rules.map(str::to_string)),
            attribute_bonuses: Set(input.attribute_bonuses.map(str::to_string)),
            source: Set(source.to_string()),
            created_at: Set(now),
            updated_at: Set(Some(now)),
        };
        model.insert(db).await.map_err(|e| format!("{}", e))
    }

    pub async fn create_full_for_user(
        db: &DatabaseConnection,
        user_id: &str,
        input: CreateCareerInput<'_>,
    ) -> Result<Option<career::Model>, String> {
        if !Self::verify_project_access(db, input.project_id, user_id).await? {
            return Ok(None);
        }
        Self::create_full(db, input).await.map(Some)
    }

    pub async fn list(
        db: &DatabaseConnection,
        project_id: &str,
        user_id: &str,
    ) -> Result<Option<Vec<career::Model>>, String> {
        if !Self::verify_project_access(db, project_id, user_id).await? {
            return Ok(None);
        }
        career::Entity::find()
            .filter(career::Column::ProjectId.eq(project_id))
            .order_by_asc(career::Column::Name)
            .all(db)
            .await
            .map_err(|e| format!("{}", e))
            .map(Some)
    }

    pub async fn get(
        db: &DatabaseConnection,
        career_id: &str,
        user_id: &str,
    ) -> Result<Option<career::Model>, String> {
        let c = career::Entity::find_by_id(career_id)
            .one(db)
            .await
            .map_err(|e| format!("{}", e))?;
        match c {
            Some(ref career) => {
                if !Self::verify_project_access(db, &career.project_id, user_id).await? {
                    return Ok(None);
                }
                Ok(Some(career.clone()))
            }
            None => Ok(None),
        }
    }

    pub async fn update_full_for_user(
        db: &DatabaseConnection,
        career_id: &str,
        user_id: &str,
        input: UpdateCareerInput<'_>,
    ) -> Result<Option<career::Model>, String> {
        let existing = Self::get(db, career_id, user_id).await?;
        let Some(model) = existing else {
            return Ok(None);
        };
        let mut active: career::ActiveModel = model.into();
        if let Some(v) = input.name {
            active.name = Set(v.to_string());
        }
        if let Some(v) = input.description {
            active.description = Set(Some(v.to_string()));
        }
        if let Some(v) = input.stages {
            active.stages = Set(v.to_string());
        }
        if let Some(v) = input.max_stage {
            active.max_stage = Set(v);
        }
        if let Some(v) = input.category {
            active.category = Set(Some(v.to_string()));
        }
        if let Some(v) = input.requirements {
            active.requirements = Set(Some(v.to_string()));
        }
        if let Some(v) = input.special_abilities {
            active.special_abilities = Set(Some(v.to_string()));
        }
        if let Some(v) = input.worldview_rules {
            active.worldview_rules = Set(Some(v.to_string()));
        }
        if let Some(v) = input.attribute_bonuses {
            active.attribute_bonuses = Set(Some(v.to_string()));
        }
        active.updated_at = Set(Some(Utc::now().naive_utc()));
        active
            .update(db)
            .await
            .map_err(|e| format!("{}", e))
            .map(Some)
    }

    pub async fn delete(
        db: &DatabaseConnection,
        career_id: &str,
        user_id: &str,
    ) -> Result<Option<()>, String> {
        let existing = Self::get(db, career_id, user_id).await?;
        if existing.is_none() {
            return Ok(None);
        }
        career::Entity::delete_by_id(career_id)
            .exec(db)
            .await
            .map_err(|e| format!("{}", e))?;
        Ok(Some(()))
    }
}

#[cfg(test)]
mod tests {
    use sea_orm::{
        ActiveModelTrait, ConnectionTrait, Database, DatabaseBackend, EntityTrait, Schema, Set,
    };

    use super::{CareerService, CreateCareerInput, UpdateCareerInput};
    use crate::models::{career, project};

    async fn setup_db() -> sea_orm::DatabaseConnection {
        let db = Database::connect("sqlite::memory:")
            .await
            .expect("connect career service test database");
        let schema = Schema::new(DatabaseBackend::Sqlite);
        let builder = db.get_database_backend();
        for statement in [
            builder.build(&schema.create_table_from_entity(project::Entity)),
            builder.build(&schema.create_table_from_entity(career::Entity)),
        ] {
            db.execute(statement)
                .await
                .expect("create career service test table");
        }

        let now = chrono::Utc::now().naive_utc();
        project::ActiveModel {
            id: Set("project-career-service".to_string()),
            user_id: Set("career-owner".to_string()),
            title: Set("Career service project".to_string()),
            target_words: Set(100_000),
            current_words: Set(0),
            status: Set("writing".to_string()),
            wizard_status: Set("completed".to_string()),
            wizard_step: Set(4),
            outline_mode: Set("one-to-one".to_string()),
            character_count: Set(0),
            created_at: Set(now),
            updated_at: Set(Some(now)),
            ..Default::default()
        }
        .insert(&db)
        .await
        .expect("insert career service test project");
        db
    }

    fn create_input<'a>(name: &'a str) -> CreateCareerInput<'a> {
        CreateCareerInput {
            project_id: "project-career-service",
            name,
            career_type: "main",
            description: Some("职业描述"),
            category: Some("战斗系"),
            stages: r#"[{"level":1,"name":"初阶"}]"#,
            max_stage: 9,
            requirements: Some("完成试炼"),
            special_abilities: Some("感知强化"),
            worldview_rules: Some("能力需要代价"),
            attribute_bonuses: Some(r#"{"strength":2}"#),
        }
    }

    #[tokio::test]
    async fn create_paths_preserve_sources_fields_and_project_access() {
        let db = setup_db().await;

        let denied = CareerService::create(&db, "another-user", create_input("无权限职业"))
            .await
            .expect("check denied manual career create");
        assert!(denied.is_none());

        let manual = CareerService::create(&db, "career-owner", create_input("手工职业"))
            .await
            .expect("create manual career")
            .expect("owned project accepts manual career");
        assert_eq!(manual.source, "manual");
        assert_eq!(manual.max_stage, 9);
        assert!(manual.requirements.is_none());
        assert!(manual.special_abilities.is_none());
        assert!(manual.worldview_rules.is_none());
        assert!(manual.attribute_bonuses.is_none());

        let generated = CareerService::create_full(&db, create_input("生成职业"))
            .await
            .expect("create generated career");
        assert_eq!(generated.source, "ai");
        assert_eq!(generated.special_abilities.as_deref(), Some("感知强化"));
        assert_eq!(
            generated.attribute_bonuses.as_deref(),
            Some(r#"{"strength":2}"#)
        );

        let count = career::Entity::find()
            .all(&db)
            .await
            .expect("list persisted careers")
            .len();
        assert_eq!(count, 2);
    }

    #[tokio::test]
    async fn update_only_changes_supplied_fields_and_preserves_access_control() {
        let db = setup_db().await;
        let career = CareerService::create_full(&db, create_input("待更新职业"))
            .await
            .expect("create career to update");

        let updated = CareerService::update_full_for_user(
            &db,
            &career.id,
            "career-owner",
            UpdateCareerInput {
                name: Some("更新后职业"),
                description: Some("更新后描述"),
                max_stage: Some(12),
                ..Default::default()
            },
        )
        .await
        .expect("update owned career")
        .expect("owned career remains visible");
        assert_eq!(updated.name, "更新后职业");
        assert_eq!(updated.description.as_deref(), Some("更新后描述"));
        assert_eq!(updated.max_stage, 12);
        assert_eq!(updated.category.as_deref(), Some("战斗系"));
        assert_eq!(updated.requirements.as_deref(), Some("完成试炼"));

        let denied = CareerService::update_full_for_user(
            &db,
            &career.id,
            "another-user",
            UpdateCareerInput {
                name: Some("越权修改"),
                ..Default::default()
            },
        )
        .await
        .expect("check denied career update");
        assert!(denied.is_none());

        let persisted = career::Entity::find_by_id(&career.id)
            .one(&db)
            .await
            .expect("reload updated career")
            .expect("updated career exists");
        assert_eq!(persisted.name, "更新后职业");
    }
}
