use chrono::Utc;
use sea_orm::{ActiveModelTrait, ConnectionTrait, Set};
use uuid::Uuid;

use crate::models::relationship;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RelationshipSource {
    Manual,
    Ai,
}

impl RelationshipSource {
    fn as_str(self) -> &'static str {
        match self {
            Self::Manual => "manual",
            Self::Ai => "ai",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct RelationshipCreateAttributes<'a> {
    pub(crate) project_id: &'a str,
    pub(crate) character_from_id: &'a str,
    pub(crate) character_to_id: &'a str,
    pub(crate) relationship_type_id: Option<i32>,
    pub(crate) relationship_name: Option<&'a str>,
    pub(crate) intimacy_level: i32,
    pub(crate) description: Option<&'a str>,
    pub(crate) started_at: Option<&'a str>,
    pub(crate) source: RelationshipSource,
}

pub(crate) struct RelationshipPersistenceService;

impl RelationshipPersistenceService {
    pub(crate) async fn create<C>(
        db: &C,
        attributes: RelationshipCreateAttributes<'_>,
    ) -> Result<relationship::Model, String>
    where
        C: ConnectionTrait,
    {
        let now = Utc::now().naive_utc();
        relationship::ActiveModel {
            id: Set(Uuid::new_v4().to_string()),
            project_id: Set(attributes.project_id.to_string()),
            character_from_id: Set(attributes.character_from_id.to_string()),
            character_to_id: Set(attributes.character_to_id.to_string()),
            relationship_type_id: Set(attributes.relationship_type_id),
            relationship_name: Set(attributes.relationship_name.map(str::to_string)),
            intimacy_level: Set(attributes.intimacy_level),
            status: Set("active".to_string()),
            description: Set(attributes.description.map(str::to_string)),
            started_at: Set(attributes.started_at.map(str::to_string)),
            ended_at: Set(None),
            source: Set(attributes.source.as_str().to_string()),
            created_at: Set(now),
            updated_at: Set(Some(now)),
        }
        .insert(db)
        .await
        .map_err(|error| error.to_string())
    }
}

#[cfg(test)]
mod tests {
    use sea_orm::{ConnectionTrait, Database, DatabaseBackend, Schema};

    use super::{RelationshipCreateAttributes, RelationshipPersistenceService, RelationshipSource};
    use crate::models::relationship;

    async fn setup_db() -> sea_orm::DatabaseConnection {
        let db = Database::connect("sqlite::memory:")
            .await
            .expect("connect relationship persistence test database");
        let schema = Schema::new(DatabaseBackend::Sqlite);
        db.execute(
            db.get_database_backend()
                .build(&schema.create_table_from_entity(relationship::Entity)),
        )
        .await
        .expect("create relationship persistence test table");
        db
    }

    #[tokio::test]
    async fn create_preserves_manual_and_ai_relationship_semantics() {
        let db = setup_db().await;
        let manual = RelationshipPersistenceService::create(
            &db,
            RelationshipCreateAttributes {
                project_id: "project-1",
                character_from_id: "character-1",
                character_to_id: "character-2",
                relationship_type_id: Some(3),
                relationship_name: Some("盟友"),
                intimacy_level: 50,
                description: Some("普通页面创建"),
                started_at: None,
                source: RelationshipSource::Manual,
            },
        )
        .await
        .expect("create manual relationship");
        assert_eq!(manual.relationship_type_id, Some(3));
        assert_eq!(manual.intimacy_level, 50);
        assert_eq!(manual.started_at, None);
        assert_eq!(manual.source, "manual");
        assert_eq!(manual.status, "active");

        let ai = RelationshipPersistenceService::create(
            &db,
            RelationshipCreateAttributes {
                project_id: "project-1",
                character_from_id: "character-2",
                character_to_id: "character-1",
                relationship_type_id: None,
                relationship_name: Some("竞争者"),
                intimacy_level: 72,
                description: Some("向导创建"),
                started_at: Some("第一章"),
                source: RelationshipSource::Ai,
            },
        )
        .await
        .expect("create ai relationship");
        assert_eq!(ai.relationship_name.as_deref(), Some("竞争者"));
        assert_eq!(ai.intimacy_level, 72);
        assert_eq!(ai.description.as_deref(), Some("向导创建"));
        assert_eq!(ai.started_at.as_deref(), Some("第一章"));
        assert_eq!(ai.source, "ai");
        assert!(ai.ended_at.is_none());
    }
}
