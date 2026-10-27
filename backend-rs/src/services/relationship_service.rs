use chrono::Utc;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, EntityTrait, QueryFilter, QueryOrder, Set,
};
use serde::Serialize;

use crate::models::{
    character, organization, organization_member, project, relationship, relationship_type,
};
use crate::services::relationship_persistence_service::{
    RelationshipCreateAttributes, RelationshipPersistenceService,
};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct RelationshipUpdateAttributes<'a> {
    pub(crate) relationship_name: Option<&'a str>,
    pub(crate) intimacy_level: Option<i32>,
    pub(crate) status: Option<&'a str>,
    pub(crate) description: Option<&'a str>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct RelationshipGraphPayload {
    pub(crate) nodes: Vec<RelationshipGraphNode>,
    pub(crate) links: Vec<RelationshipGraphLink>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct RelationshipGraphNode {
    pub(crate) id: String,
    pub(crate) name: String,
    #[serde(rename = "type")]
    pub(crate) node_type: String,
    pub(crate) role_type: Option<String>,
    pub(crate) avatar: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct RelationshipGraphLink {
    pub(crate) source: String,
    pub(crate) target: String,
    pub(crate) relationship: String,
    pub(crate) intimacy: i32,
    pub(crate) status: String,
}

pub(crate) struct RelationshipService;

impl RelationshipService {
    pub(crate) async fn verify_project_access<C>(
        db: &C,
        project_id: &str,
        user_id: &str,
    ) -> Result<bool, String>
    where
        C: ConnectionTrait,
    {
        project::Entity::find()
            .filter(project::Column::Id.eq(project_id))
            .filter(project::Column::UserId.eq(user_id))
            .one(db)
            .await
            .map(|project| project.is_some())
            .map_err(|error| error.to_string())
    }

    pub(crate) async fn list_types<C>(db: &C) -> Result<Vec<relationship_type::Model>, String>
    where
        C: ConnectionTrait,
    {
        relationship_type::Entity::find()
            .order_by_asc(relationship_type::Column::Category)
            .order_by_asc(relationship_type::Column::Id)
            .all(db)
            .await
            .map_err(|error| error.to_string())
    }

    pub(crate) async fn list_project_models<C>(
        db: &C,
        project_id: &str,
        character_id: Option<&str>,
    ) -> Result<Vec<relationship::Model>, String>
    where
        C: ConnectionTrait,
    {
        let mut selector = relationship::Entity::find()
            .filter(relationship::Column::ProjectId.eq(project_id))
            .order_by_desc(relationship::Column::CreatedAt);

        if let Some(character_id) = character_id {
            selector = selector.filter(
                relationship::Column::CharacterFromId
                    .eq(character_id.to_string())
                    .or(relationship::Column::CharacterToId.eq(character_id.to_string())),
            );
        }

        selector.all(db).await.map_err(|error| error.to_string())
    }

    pub(crate) async fn build_graph_payload<C>(
        db: &C,
        project_id: &str,
    ) -> Result<RelationshipGraphPayload, String>
    where
        C: ConnectionTrait,
    {
        let characters = character::Entity::find()
            .filter(character::Column::ProjectId.eq(project_id))
            .all(db)
            .await
            .map_err(|error| error.to_string())?;
        let nodes = characters
            .into_iter()
            .map(|item| RelationshipGraphNode {
                id: item.id,
                name: item.name,
                node_type: if item.is_organization {
                    "organization".to_string()
                } else {
                    "character".to_string()
                },
                role_type: item.role_type,
                avatar: item.avatar_url,
            })
            .collect();

        let relationships = relationship::Entity::find()
            .filter(relationship::Column::ProjectId.eq(project_id))
            .all(db)
            .await
            .map_err(|error| error.to_string())?;
        let mut links: Vec<RelationshipGraphLink> = relationships
            .into_iter()
            .map(|item| RelationshipGraphLink {
                source: item.character_from_id,
                target: item.character_to_id,
                relationship: item
                    .relationship_name
                    .unwrap_or_else(|| "未知关系".to_string()),
                intimacy: item.intimacy_level,
                status: item.status,
            })
            .collect();

        let organizations = organization::Entity::find()
            .filter(organization::Column::ProjectId.eq(project_id))
            .all(db)
            .await
            .map_err(|error| error.to_string())?;
        for organization in organizations {
            let members = organization_member::Entity::find()
                .filter(organization_member::Column::OrganizationId.eq(&organization.id))
                .all(db)
                .await
                .map_err(|error| error.to_string())?;

            links.extend(members.into_iter().map(|member| RelationshipGraphLink {
                source: organization.character_id.clone(),
                target: member.character_id,
                relationship: format!("组织成员·{}", member.position),
                intimacy: member.loyalty,
                status: member.status,
            }));
        }

        Ok(RelationshipGraphPayload { nodes, links })
    }

    pub(crate) async fn create<C>(
        db: &C,
        user_id: &str,
        attributes: RelationshipCreateAttributes<'_>,
    ) -> Result<Option<relationship::Model>, String>
    where
        C: ConnectionTrait,
    {
        if !Self::verify_project_access(db, attributes.project_id, user_id).await? {
            return Ok(None);
        }
        RelationshipPersistenceService::create(db, attributes)
            .await
            .map(Some)
    }

    pub(crate) async fn list<C>(
        db: &C,
        project_id: &str,
        user_id: &str,
    ) -> Result<Option<Vec<relationship::Model>>, String>
    where
        C: ConnectionTrait,
    {
        if !Self::verify_project_access(db, project_id, user_id).await? {
            return Ok(None);
        }
        relationship::Entity::find()
            .filter(relationship::Column::ProjectId.eq(project_id))
            .order_by_asc(relationship::Column::CharacterFromId)
            .all(db)
            .await
            .map_err(|error| error.to_string())
            .map(Some)
    }

    pub(crate) async fn get<C>(
        db: &C,
        relationship_id: &str,
        user_id: &str,
    ) -> Result<Option<relationship::Model>, String>
    where
        C: ConnectionTrait,
    {
        let relationship = relationship::Entity::find_by_id(relationship_id)
            .one(db)
            .await
            .map_err(|error| error.to_string())?;
        match relationship {
            Some(ref relationship) => {
                if !Self::verify_project_access(db, &relationship.project_id, user_id).await? {
                    return Ok(None);
                }
                Ok(Some(relationship.clone()))
            }
            None => Ok(None),
        }
    }

    pub(crate) async fn update<C>(
        db: &C,
        relationship_id: &str,
        user_id: &str,
        attributes: RelationshipUpdateAttributes<'_>,
    ) -> Result<Option<relationship::Model>, String>
    where
        C: ConnectionTrait,
    {
        let existing = Self::get(db, relationship_id, user_id).await?;
        let Some(model) = existing else {
            return Ok(None);
        };
        let mut active: relationship::ActiveModel = model.into();
        if let Some(value) = attributes.relationship_name {
            active.relationship_name = Set(Some(value.to_string()));
        }
        if let Some(value) = attributes.intimacy_level {
            active.intimacy_level = Set(value);
        }
        if let Some(value) = attributes.status {
            active.status = Set(value.to_string());
        }
        if let Some(value) = attributes.description {
            active.description = Set(Some(value.to_string()));
        }
        active.updated_at = Set(Some(Utc::now().naive_utc()));
        active
            .update(db)
            .await
            .map_err(|error| error.to_string())
            .map(Some)
    }

    pub(crate) async fn delete<C>(
        db: &C,
        relationship_id: &str,
        user_id: &str,
    ) -> Result<Option<()>, String>
    where
        C: ConnectionTrait,
    {
        let existing = Self::get(db, relationship_id, user_id).await?;
        if existing.is_none() {
            return Ok(None);
        }
        relationship::Entity::delete_by_id(relationship_id)
            .exec(db)
            .await
            .map_err(|error| error.to_string())?;
        Ok(Some(()))
    }
}

#[cfg(test)]
mod tests {
    use sea_orm::{
        ActiveModelTrait, ConnectionTrait, Database, DatabaseBackend, EntityTrait, Schema, Set,
    };

    use super::{RelationshipService, RelationshipUpdateAttributes};
    use crate::models::{
        character, organization, organization_member, project, relationship, relationship_type,
    };
    use crate::services::relationship_persistence_service::{
        RelationshipCreateAttributes, RelationshipSource,
    };

    const PROJECT_ID: &str = "relationship-service-project";
    const USER_ID: &str = "relationship-service-owner";

    async fn setup_db() -> sea_orm::DatabaseConnection {
        let db = Database::connect("sqlite::memory:")
            .await
            .expect("connect relationship service test database");
        let schema = Schema::new(DatabaseBackend::Sqlite);
        let builder = db.get_database_backend();
        for statement in [
            builder.build(&schema.create_table_from_entity(project::Entity)),
            builder.build(&schema.create_table_from_entity(character::Entity)),
            builder.build(&schema.create_table_from_entity(relationship::Entity)),
            builder.build(&schema.create_table_from_entity(relationship_type::Entity)),
            builder.build(&schema.create_table_from_entity(organization::Entity)),
            builder.build(&schema.create_table_from_entity(organization_member::Entity)),
        ] {
            db.execute(statement)
                .await
                .expect("create relationship service test table");
        }

        let now = chrono::Utc::now().naive_utc();
        project::ActiveModel {
            id: Set(PROJECT_ID.to_string()),
            user_id: Set(USER_ID.to_string()),
            title: Set("Relationship service project".to_string()),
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
        .expect("insert relationship service test project");

        for (id, name, category) in [(2, "盟友", "friend"), (1, "宿敌", "enemy")] {
            relationship_type::ActiveModel {
                id: Set(id),
                name: Set(name.to_string()),
                category: Set(category.to_string()),
                created_at: Set(now),
                ..Default::default()
            }
            .insert(&db)
            .await
            .expect("insert relationship service test type");
        }
        for (id, name, role_type) in [
            ("character-1", "林舟", Some("supporting")),
            ("character-2", "沈砚", None),
        ] {
            character::ActiveModel {
                id: Set(id.to_string()),
                project_id: Set(PROJECT_ID.to_string()),
                name: Set(name.to_string()),
                is_organization: Set(false),
                role_type: Set(role_type.map(str::to_string)),
                status: Set("active".to_string()),
                created_at: Set(now),
                updated_at: Set(Some(now)),
                ..Default::default()
            }
            .insert(&db)
            .await
            .expect("insert relationship service test character");
        }
        db
    }

    fn create_attributes() -> RelationshipCreateAttributes<'static> {
        RelationshipCreateAttributes {
            project_id: PROJECT_ID,
            character_from_id: "character-1",
            character_to_id: "character-2",
            relationship_type_id: None,
            relationship_name: Some("盟友"),
            intimacy_level: 50,
            description: Some("共同目标"),
            started_at: None,
            source: RelationshipSource::Manual,
        }
    }

    #[tokio::test]
    async fn create_update_and_delete_preserve_project_access_control() {
        let db = setup_db().await;
        let denied = RelationshipService::create(&db, "another-user", create_attributes())
            .await
            .expect("check denied relationship create");
        assert!(denied.is_none());
        assert!(relationship::Entity::find()
            .all(&db)
            .await
            .expect("load relationships after denied create")
            .is_empty());

        let created = RelationshipService::create(&db, USER_ID, create_attributes())
            .await
            .expect("create owned relationship")
            .expect("owned project accepts relationship create");
        assert_eq!(created.source, "manual");

        assert!(RelationshipService::list(&db, PROJECT_ID, "another-user")
            .await
            .expect("check denied relationship list")
            .is_none());
        let listed = RelationshipService::list(&db, PROJECT_ID, USER_ID)
            .await
            .expect("list owned relationships")
            .expect("owned project relationship list exists");
        assert_eq!(listed.len(), 1);
        assert_eq!(
            RelationshipService::list_project_models(&db, PROJECT_ID, Some("character-1"))
                .await
                .expect("filter relationships by source character")
                .len(),
            1
        );
        assert!(RelationshipService::list_project_models(
            &db,
            PROJECT_ID,
            Some("missing-character")
        )
        .await
        .expect("filter relationships by missing character")
        .is_empty());

        let types = RelationshipService::list_types(&db)
            .await
            .expect("list relationship types");
        assert_eq!(
            types
                .iter()
                .map(|relationship_type| relationship_type.category.as_str())
                .collect::<Vec<_>>(),
            vec!["enemy", "friend"]
        );
        let graph = RelationshipService::build_graph_payload(&db, PROJECT_ID)
            .await
            .expect("build relationship graph");
        assert_eq!(graph.nodes.len(), 2);
        assert_eq!(graph.links.len(), 1);
        assert_eq!(graph.links[0].relationship, "盟友");
        assert_eq!(
            graph
                .nodes
                .iter()
                .find(|node| node.id == "character-2")
                .expect("roleless graph node")
                .role_type,
            None
        );

        let serialized = serde_json::to_value(&graph).expect("serialize relationship graph");
        let serialized_nodes = serialized["nodes"]
            .as_array()
            .expect("serialized graph nodes");
        let serialized_character = serialized_nodes
            .iter()
            .find(|node| node["id"] == "character-1")
            .expect("serialized character node");
        let serialized_roleless_character = serialized_nodes
            .iter()
            .find(|node| node["id"] == "character-2")
            .expect("serialized roleless character node");
        assert_eq!(serialized_character["type"], "character");
        assert_eq!(serialized_character["role_type"], "supporting");
        assert_eq!(serialized_character["avatar"], serde_json::Value::Null);
        assert_eq!(
            serialized_roleless_character["role_type"],
            serde_json::Value::Null
        );
        assert_eq!(serialized["links"][0]["relationship"], "盟友");
        assert_eq!(serialized["links"][0]["intimacy"], 50);
        assert_eq!(serialized["links"][0]["status"], "active");

        let denied_update = RelationshipService::update(
            &db,
            &created.id,
            "another-user",
            RelationshipUpdateAttributes {
                relationship_name: Some("越权修改"),
                ..Default::default()
            },
        )
        .await
        .expect("check denied relationship update");
        assert!(denied_update.is_none());

        let updated = RelationshipService::update(
            &db,
            &created.id,
            USER_ID,
            RelationshipUpdateAttributes {
                relationship_name: Some("战友"),
                intimacy_level: Some(75),
                status: Some("inactive"),
                description: Some("共同经历战斗"),
            },
        )
        .await
        .expect("update owned relationship")
        .expect("owned relationship remains visible");
        assert_eq!(updated.relationship_name.as_deref(), Some("战友"));
        assert_eq!(updated.intimacy_level, 75);
        assert_eq!(updated.status, "inactive");
        assert_eq!(updated.description.as_deref(), Some("共同经历战斗"));

        assert!(
            RelationshipService::delete(&db, &created.id, "another-user")
                .await
                .expect("check denied relationship delete")
                .is_none()
        );
        assert_eq!(
            RelationshipService::delete(&db, &created.id, USER_ID)
                .await
                .expect("delete owned relationship"),
            Some(())
        );
        assert!(relationship::Entity::find_by_id(&created.id)
            .one(&db)
            .await
            .expect("reload deleted relationship")
            .is_none());
    }
}
