use chrono::Utc;
use sea_orm::{
    ActiveModelTrait, ActiveValue::Set, ColumnTrait, ConnectionTrait, DatabaseConnection,
    EntityTrait, QueryFilter, QueryOrder,
};
use uuid::Uuid;

use crate::models::{character, organization, project};

pub struct CharacterService;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CharacterCreateAttributes<'a> {
    pub(crate) name: &'a str,
    pub(crate) is_organization: bool,
    pub(crate) role_type: Option<&'a str>,
    pub(crate) personality: Option<&'a str>,
    pub(crate) background: Option<&'a str>,
    pub(crate) appearance: Option<&'a str>,
    pub(crate) age: Option<&'a str>,
    pub(crate) gender: Option<&'a str>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CharacterFullCreateAttributes<'a> {
    pub(crate) core: CharacterCreateAttributes<'a>,
    pub(crate) traits: Option<&'a str>,
    pub(crate) organization_type: Option<&'a str>,
    pub(crate) organization_purpose: Option<&'a str>,
    pub(crate) relationships: Option<&'a str>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct CharacterUpdateAttributes<'a> {
    pub(crate) name: Option<&'a str>,
    pub(crate) role_type: Option<&'a str>,
    pub(crate) personality: Option<&'a str>,
    pub(crate) background: Option<&'a str>,
    pub(crate) appearance: Option<&'a str>,
    pub(crate) age: Option<&'a str>,
    pub(crate) gender: Option<&'a str>,
    pub(crate) status: Option<&'a str>,
    pub(crate) is_organization: Option<bool>,
}

impl CharacterService {
    async fn verify_project_access<C>(
        db: &C,
        project_id: &str,
        user_id: &str,
    ) -> Result<bool, String>
    where
        C: ConnectionTrait,
    {
        let exists = project::Entity::find()
            .filter(project::Column::Id.eq(project_id))
            .filter(project::Column::UserId.eq(user_id))
            .one(db)
            .await
            .map_err(|e| format!("{}", e))?;
        Ok(exists.is_some())
    }

    pub async fn create<C>(
        db: &C,
        project_id: &str,
        user_id: &str,
        attributes: CharacterCreateAttributes<'_>,
    ) -> Result<Option<character::Model>, String>
    where
        C: ConnectionTrait,
    {
        if !Self::verify_project_access(db, project_id, user_id).await? {
            return Ok(None);
        }

        Self::insert_character(
            db,
            project_id,
            CharacterFullCreateAttributes {
                core: attributes,
                traits: None,
                organization_type: None,
                organization_purpose: None,
                relationships: None,
            },
        )
        .await
        .map(Some)
    }

    async fn insert_character<C>(
        db: &C,
        project_id: &str,
        attributes: CharacterFullCreateAttributes<'_>,
    ) -> Result<character::Model, String>
    where
        C: ConnectionTrait,
    {
        let CharacterFullCreateAttributes {
            core:
                CharacterCreateAttributes {
                    name,
                    is_organization,
                    role_type,
                    personality,
                    background,
                    appearance,
                    age,
                    gender,
                },
            traits,
            organization_type,
            organization_purpose,
            relationships,
        } = attributes;
        let now = Utc::now().naive_utc();
        let model = character::ActiveModel {
            id: Set(Uuid::new_v4().to_string()),
            project_id: Set(project_id.to_string()),
            name: Set(name.to_string()),
            is_organization: Set(is_organization),
            role_type: Set(role_type.map(|s| s.to_string())),
            personality: Set(personality.map(|s| s.to_string())),
            background: Set(background.map(|s| s.to_string())),
            appearance: Set(appearance.map(|s| s.to_string())),
            age: Set(age.map(|s| s.to_string())),
            gender: Set(gender.map(|s| s.to_string())),
            relationships: Set(relationships.map(str::to_string)),
            organization_type: Set(organization_type.map(str::to_string)),
            organization_purpose: Set(organization_purpose.map(str::to_string)),
            organization_members: Set(None),
            status: Set("active".to_string()),
            status_changed_chapter: Set(None),
            current_state: Set(None),
            state_updated_chapter: Set(None),
            main_career_id: Set(None),
            main_career_stage: Set(None),
            sub_careers: Set(None),
            avatar_url: Set(None),
            traits: Set(traits.map(str::to_string)),
            created_at: Set(now),
            updated_at: Set(Some(now)),
        };
        model.insert(db).await.map_err(|e| format!("{}", e))
    }

    pub async fn list(
        db: &DatabaseConnection,
        project_id: &str,
        user_id: &str,
    ) -> Result<Option<Vec<character::Model>>, String> {
        if !Self::verify_project_access(db, project_id, user_id).await? {
            return Ok(None);
        }
        character::Entity::find()
            .filter(character::Column::ProjectId.eq(project_id))
            .order_by_asc(character::Column::Name)
            .all(db)
            .await
            .map_err(|e| format!("{}", e))
            .map(Some)
    }

    pub async fn get<C>(
        db: &C,
        character_id: &str,
        user_id: &str,
    ) -> Result<Option<character::Model>, String>
    where
        C: ConnectionTrait,
    {
        let c = character::Entity::find_by_id(character_id)
            .one(db)
            .await
            .map_err(|e| format!("{}", e))?;
        match c {
            Some(ref ch) => {
                if !Self::verify_project_access(db, &ch.project_id, user_id).await? {
                    return Ok(None);
                }
                Ok(Some(ch.clone()))
            }
            None => Ok(None),
        }
    }

    pub async fn update<C>(
        db: &C,
        character_id: &str,
        user_id: &str,
        attributes: CharacterUpdateAttributes<'_>,
    ) -> Result<Option<character::Model>, String>
    where
        C: ConnectionTrait,
    {
        let existing = Self::get(db, character_id, user_id).await?;
        let Some(model) = existing else {
            return Ok(None);
        };

        let CharacterUpdateAttributes {
            name,
            role_type,
            personality,
            background,
            appearance,
            age,
            gender,
            status,
            is_organization,
        } = attributes;
        let mut active: character::ActiveModel = model.into();
        if let Some(v) = name {
            active.name = Set(v.to_string());
        }
        if let Some(v) = role_type {
            active.role_type = Set(Some(v.to_string()));
        }
        if let Some(v) = personality {
            active.personality = Set(Some(v.to_string()));
        }
        if let Some(v) = background {
            active.background = Set(Some(v.to_string()));
        }
        if let Some(v) = appearance {
            active.appearance = Set(Some(v.to_string()));
        }
        if let Some(v) = age {
            active.age = Set(Some(v.to_string()));
        }
        if let Some(v) = gender {
            active.gender = Set(Some(v.to_string()));
        }
        if let Some(v) = status {
            active.status = Set(v.to_string());
        }
        if let Some(v) = is_organization {
            active.is_organization = Set(v);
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
        character_id: &str,
        user_id: &str,
    ) -> Result<Option<()>, String> {
        let existing = Self::get(db, character_id, user_id).await?;
        if existing.is_none() {
            return Ok(None);
        }
        character::Entity::delete_by_id(character_id)
            .exec(db)
            .await
            .map_err(|e| format!("{}", e))?;
        Ok(Some(()))
    }

    /// Create a character with full wizard fields
    pub async fn create_full<C>(
        db: &C,
        project_id: &str,
        attributes: CharacterFullCreateAttributes<'_>,
    ) -> Result<character::Model, String>
    where
        C: ConnectionTrait,
    {
        Self::insert_character(db, project_id, attributes).await
    }

    /// Update character's career assignment (embedded fields)
    pub async fn assign_career(
        db: &DatabaseConnection,
        character_id: &str,
        main_career_id: Option<&str>,
        main_stage: Option<i32>,
        sub_careers_json: Option<&str>,
    ) -> Result<(), String> {
        let model = character::Entity::find_by_id(character_id)
            .one(db)
            .await
            .map_err(|e| format!("{}", e))?
            .ok_or("角色不存在")?;
        let mut active: character::ActiveModel = model.into();
        active.main_career_id = Set(main_career_id.map(|s| s.to_string()));
        active.main_career_stage = Set(main_stage);
        active.sub_careers = Set(sub_careers_json.map(|s| s.to_string()));
        active.updated_at = Set(Some(Utc::now().naive_utc()));
        active.update(db).await.map_err(|e| format!("{}", e))?;
        Ok(())
    }

    /// Create an organization record linked to a character
    pub async fn create_organization(
        db: &DatabaseConnection,
        character_id: &str,
        project_id: &str,
        power_level: i32,
        location: Option<&str>,
        motto: Option<&str>,
        color: Option<&str>,
    ) -> Result<organization::Model, String> {
        let now = Utc::now().naive_utc();
        let model = organization::ActiveModel {
            id: Set(Uuid::new_v4().to_string()),
            character_id: Set(character_id.to_string()),
            project_id: Set(project_id.to_string()),
            parent_org_id: Set(None),
            level: Set(0),
            power_level: Set(power_level),
            member_count: Set(0),
            location: Set(location.map(|s| s.to_string())),
            motto: Set(motto.map(|s| s.to_string())),
            color: Set(color.map(|s| s.to_string())),
            created_at: Set(now),
            updated_at: Set(Some(now)),
        };
        model.insert(db).await.map_err(|e| format!("{}", e))
    }
}

#[cfg(test)]
mod tests {
    use sea_orm::{
        ActiveModelTrait, ConnectionTrait, Database, DatabaseBackend, EntityTrait, Schema, Set,
    };

    use super::{
        CharacterCreateAttributes, CharacterFullCreateAttributes, CharacterService,
        CharacterUpdateAttributes,
    };
    use crate::models::{character, project};

    const PROJECT_ID: &str = "character-service-project";
    const USER_ID: &str = "character-service-owner";

    async fn setup_db() -> sea_orm::DatabaseConnection {
        let db = Database::connect("sqlite::memory:")
            .await
            .expect("connect character service test database");
        let schema = Schema::new(DatabaseBackend::Sqlite);
        let builder = db.get_database_backend();
        for statement in [
            builder.build(&schema.create_table_from_entity(project::Entity)),
            builder.build(&schema.create_table_from_entity(character::Entity)),
        ] {
            db.execute(statement)
                .await
                .expect("create character service test table");
        }

        let now = chrono::Utc::now().naive_utc();
        project::ActiveModel {
            id: Set(PROJECT_ID.to_string()),
            user_id: Set(USER_ID.to_string()),
            title: Set("Character service project".to_string()),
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
        .expect("insert character service test project");
        db
    }

    fn create_attributes<'a>(name: &'a str) -> CharacterCreateAttributes<'a> {
        CharacterCreateAttributes {
            name,
            is_organization: true,
            role_type: Some("supporting"),
            personality: Some("沉稳"),
            background: Some("来自边境"),
            appearance: Some("银发"),
            age: Some("28"),
            gender: Some("女"),
        }
    }

    #[tokio::test]
    async fn create_maps_named_attributes_and_preserves_access_control() {
        let db = setup_db().await;

        let denied = CharacterService::create(
            &db,
            PROJECT_ID,
            "another-user",
            create_attributes("越权角色"),
        )
        .await
        .expect("check denied character create");
        assert!(denied.is_none());

        let created =
            CharacterService::create(&db, PROJECT_ID, USER_ID, create_attributes("边境向导"))
                .await
                .expect("create character")
                .expect("owned project accepts character create");
        assert_eq!(created.name, "边境向导");
        assert!(created.is_organization);
        assert_eq!(created.role_type.as_deref(), Some("supporting"));
        assert_eq!(created.personality.as_deref(), Some("沉稳"));
        assert_eq!(created.background.as_deref(), Some("来自边境"));
        assert_eq!(created.appearance.as_deref(), Some("银发"));
        assert_eq!(created.age.as_deref(), Some("28"));
        assert_eq!(created.gender.as_deref(), Some("女"));
        assert_eq!(created.status, "active");
        assert!(created.relationships.is_none());
        assert!(created.main_career_id.is_none());
    }

    #[tokio::test]
    async fn full_character_creation_maps_named_attributes() {
        let db = setup_db().await;
        let source = CharacterService::create_full(
            &db,
            PROJECT_ID,
            CharacterFullCreateAttributes {
                core: create_attributes("边境商会"),
                traits: Some("谨慎,守序"),
                organization_type: Some("商会"),
                organization_purpose: Some("维持北境商路"),
                relationships: Some("林舟(盟友): 共同守卫商路"),
            },
        )
        .await
        .expect("create full character");
        assert_eq!(source.traits.as_deref(), Some("谨慎,守序"));
        assert_eq!(source.organization_type.as_deref(), Some("商会"));
        assert_eq!(source.organization_purpose.as_deref(), Some("维持北境商路"));
        assert_eq!(
            source.relationships.as_deref(),
            Some("林舟(盟友): 共同守卫商路")
        );
    }

    #[tokio::test]
    async fn update_only_changes_supplied_attributes_and_preserves_access_control() {
        let db = setup_db().await;
        let created =
            CharacterService::create(&db, PROJECT_ID, USER_ID, create_attributes("更新前角色"))
                .await
                .expect("create character to update")
                .expect("owned project accepts character create");

        let updated = CharacterService::update(
            &db,
            &created.id,
            USER_ID,
            CharacterUpdateAttributes {
                name: Some("更新后角色"),
                status: Some("inactive"),
                ..Default::default()
            },
        )
        .await
        .expect("update character")
        .expect("owned character remains visible");
        assert_eq!(updated.name, "更新后角色");
        assert_eq!(updated.status, "inactive");
        assert!(updated.is_organization);
        assert_eq!(updated.role_type.as_deref(), Some("supporting"));
        assert_eq!(updated.personality.as_deref(), Some("沉稳"));
        assert_eq!(updated.background.as_deref(), Some("来自边境"));
        assert_eq!(updated.appearance.as_deref(), Some("银发"));
        assert_eq!(updated.age.as_deref(), Some("28"));
        assert_eq!(updated.gender.as_deref(), Some("女"));

        let denied = CharacterService::update(
            &db,
            &created.id,
            "another-user",
            CharacterUpdateAttributes {
                name: Some("越权修改"),
                ..Default::default()
            },
        )
        .await
        .expect("check denied character update");
        assert!(denied.is_none());

        let persisted = character::Entity::find_by_id(&created.id)
            .one(&db)
            .await
            .expect("reload updated character")
            .expect("updated character exists");
        assert_eq!(persisted.name, "更新后角色");
    }
}
