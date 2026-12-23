use std::collections::{HashMap, HashSet};

use chrono::Utc;
use sea_orm::{
    sea_query::Expr, ColumnTrait, DatabaseConnection, DatabaseTransaction, DbErr, EntityTrait,
    PaginatorTrait, QueryFilter, QueryOrder, QuerySelect, Set, TransactionTrait,
};
use uuid::Uuid;

use super::ProjectService;
use crate::models::{character, organization, organization_member, project};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ConsistencyAction {
    Inspect,
    RepairOrganizations,
    RepairMemberCounts,
    RepairAll,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct RepairCounts {
    pub checked: u64,
    pub fixed: u64,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct ConsistencyReport {
    pub organization_records: RepairCounts,
    pub member_counts: RepairCounts,
}

impl ProjectService {
    pub(crate) async fn check_consistency(
        db: &DatabaseConnection,
        project_id: &str,
        user_id: &str,
        action: ConsistencyAction,
    ) -> Result<Option<ConsistencyReport>, DbErr> {
        let txn = db.begin().await?;
        let mut owner = project::Entity::find_by_id(project_id)
            .filter(project::Column::UserId.eq(user_id))
            .select_only()
            .column(project::Column::Id);
        if action != ConsistencyAction::Inspect {
            // 同一项目的修复按顺序执行，避免并发补录同一组织。
            owner = owner.lock_exclusive();
        }
        if owner.into_tuple::<String>().one(&txn).await?.is_none() {
            txn.rollback().await?;
            return Ok(None);
        }

        let mut report = ConsistencyReport::default();
        if action == ConsistencyAction::Inspect {
            report.organization_records.checked =
                organization_characters(project_id).count(&txn).await?;
            report.member_counts.checked = project_organizations(project_id).count(&txn).await?;
        } else {
            if action != ConsistencyAction::RepairMemberCounts {
                report.organization_records = repair_organizations(&txn, project_id).await?;
            }
            if action != ConsistencyAction::RepairOrganizations {
                report.member_counts = repair_member_counts(&txn, project_id).await?;
            }
        }
        txn.commit().await?;
        Ok(Some(report))
    }
}

fn organization_characters(project_id: &str) -> sea_orm::Select<character::Entity> {
    character::Entity::find()
        .filter(character::Column::ProjectId.eq(project_id))
        .filter(character::Column::IsOrganization.eq(true))
}

fn project_organizations(project_id: &str) -> sea_orm::Select<organization::Entity> {
    organization::Entity::find().filter(organization::Column::ProjectId.eq(project_id))
}

async fn repair_organizations(
    txn: &DatabaseTransaction,
    project_id: &str,
) -> Result<RepairCounts, DbErr> {
    let characters = organization_characters(project_id)
        .select_only()
        .column(character::Column::Id)
        .order_by_asc(character::Column::Id)
        .lock_exclusive()
        .into_tuple::<String>()
        .all(txn)
        .await?;
    let existing: HashSet<_> = project_organizations(project_id)
        .select_only()
        .column(organization::Column::CharacterId)
        .into_tuple::<String>()
        .all(txn)
        .await?
        .into_iter()
        .collect();
    let mut counts = RepairCounts {
        checked: characters.len() as u64,
        fixed: 0,
    };
    for character_id in characters.into_iter().filter(|id| !existing.contains(id)) {
        let now = Utc::now().naive_utc();
        let inserted = organization::Entity::insert(organization::ActiveModel {
            id: Set(Uuid::new_v4().to_string()),
            character_id: Set(character_id),
            project_id: Set(project_id.to_string()),
            parent_org_id: Set(None),
            level: Set(1),
            power_level: Set(50),
            member_count: Set(0),
            location: Set(None),
            motto: Set(None),
            color: Set(None),
            created_at: Set(now),
            updated_at: Set(Some(now)),
        })
        .exec_without_returning(txn)
        .await?;
        if inserted != 1 {
            return Err(DbErr::RecordNotInserted);
        }
        counts.fixed += 1;
    }
    Ok(counts)
}

async fn repair_member_counts(
    txn: &DatabaseTransaction,
    project_id: &str,
) -> Result<RepairCounts, DbErr> {
    let organizations = project_organizations(project_id)
        .select_only()
        .column(organization::Column::Id)
        .column(organization::Column::MemberCount)
        .order_by_asc(organization::Column::Id)
        .lock_exclusive()
        // 初始 PostgreSQL 表允许 member_count 为 NULL，旧数据也要能被修复。
        .into_tuple::<(String, Option<i32>)>()
        .all(txn)
        .await?;
    let mut counts = RepairCounts {
        checked: organizations.len() as u64,
        fixed: 0,
    };
    // 分批限制 IN 参数数量，按组织聚合，避免每个组织单独查询。
    for batch in organizations.chunks(500) {
        let actual: HashMap<_, _> = organization_member::Entity::find()
            .select_only()
            .column(organization_member::Column::OrganizationId)
            .column_as(organization_member::Column::Id.count(), "active_count")
            .filter(
                organization_member::Column::OrganizationId
                    .is_in(batch.iter().map(|(id, _)| id.as_str())),
            )
            .filter(organization_member::Column::Status.eq("active"))
            .group_by(organization_member::Column::OrganizationId)
            .into_tuple::<(String, i64)>()
            .all(txn)
            .await?
            .into_iter()
            .collect();
        for (id, previous) in batch {
            let active = i32::try_from(actual.get(id).copied().unwrap_or(0))
                .map_err(|_| DbErr::Custom("Member count exceeds supported range".into()))?;
            if Some(active) == *previous {
                continue;
            }
            let unchanged = match previous {
                Some(value) => organization::Column::MemberCount.eq(*value),
                None => organization::Column::MemberCount.is_null(),
            };
            let updated = organization::Entity::update_many()
                .col_expr(organization::Column::MemberCount, Expr::value(active))
                .col_expr(
                    organization::Column::UpdatedAt,
                    Expr::value(Utc::now().naive_utc()),
                )
                .filter(organization::Column::Id.eq(id.as_str()))
                .filter(organization::Column::ProjectId.eq(project_id))
                .filter(unchanged)
                .exec(txn)
                .await?;
            if updated.rows_affected != 1 {
                return Err(DbErr::RecordNotUpdated);
            }
            counts.fixed += 1;
        }
    }
    Ok(counts)
}
