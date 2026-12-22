use sea_orm::{ConnectionTrait, Database, DbErr, PaginatorTrait, Schema};

use super::tests::create_project_with_status;
use super::*;

async fn setup(url: &str) -> (DatabaseConnection, String) {
    let db = Database::connect(url).await.unwrap();
    let backend = db.get_database_backend();
    let schema = Schema::new(backend);
    for table in [
        schema.create_table_from_entity(project::Entity),
        schema.create_table_from_entity(character::Entity),
        schema.create_table_from_entity(organization::Entity),
        schema.create_table_from_entity(organization_member::Entity),
    ] {
        db.execute(backend.build(&table)).await.unwrap();
    }
    let project = create_project_with_status(&db, "writing").await;
    let other = create_project_with_status(&db, "writing").await;
    let now = Utc::now().naive_utc();
    for (id, project_id, is_organization) in [
        ("missing", &project.id, true),
        ("existing", &project.id, true),
        ("member", &project.id, false),
        ("past-member", &project.id, false),
        ("other", &other.id, true),
    ] {
        character::ActiveModel {
            id: Set(id.into()),
            project_id: Set(project_id.clone()),
            name: Set(id.into()),
            is_organization: Set(is_organization),
            status: Set("active".into()),
            created_at: Set(now),
            ..Default::default()
        }
        .insert(&db)
        .await
        .unwrap();
    }
    for (id, project_id) in [("existing", &project.id), ("other", &other.id)] {
        organization::ActiveModel {
            id: Set(id.into()),
            character_id: Set(id.into()),
            project_id: Set(project_id.clone()),
            level: Set(1),
            power_level: Set(50),
            member_count: Set(99),
            created_at: Set(now),
            ..Default::default()
        }
        .insert(&db)
        .await
        .unwrap();
    }
    for (id, status) in [("member", "active"), ("past-member", "left")] {
        organization_member::ActiveModel {
            id: Set(id.into()),
            organization_id: Set("existing".into()),
            character_id: Set(id.into()),
            position: Set("member".into()),
            status: Set(status.into()),
            rank: Set(1),
            loyalty: Set(0),
            contribution: Set(0),
            source: Set("manual".into()),
            created_at: Set(now),
            ..Default::default()
        }
        .insert(&db)
        .await
        .unwrap();
    }
    (db, project.id)
}

async fn assert_state(db: &DatabaseConnection, expected_total: u64, expected_members: i32) {
    assert_eq!(
        organization::Entity::find().count(db).await.unwrap(),
        expected_total
    );
    for (id, expected) in [("existing", expected_members), ("other", 99)] {
        let row = organization::Entity::find_by_id(id)
            .one(db)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(row.member_count, expected);
    }
}

#[tokio::test]
async fn consistency_checks_enforce_ownership_and_limit_each_repair_scope() {
    use ConsistencyAction::*;
    let (db, project) = setup("sqlite::memory:").await;
    for action in [Inspect, RepairOrganizations, RepairMemberCounts, RepairAll] {
        let denied = ProjectService::check_consistency(&db, &project, "stranger", action)
            .await
            .unwrap();
        assert_eq!(denied, None);
    }
    let run = |action| ProjectService::check_consistency(&db, &project, "owner", action);
    let inspected = run(Inspect).await.unwrap().unwrap();
    assert_eq!(
        inspected.organization_records,
        RepairCounts {
            checked: 2,
            fixed: 0
        }
    );
    assert_eq!(
        inspected.member_counts,
        RepairCounts {
            checked: 1,
            fixed: 0
        }
    );
    assert_state(&db, 2, 99).await;

    let organizations = run(RepairOrganizations).await.unwrap().unwrap();
    assert_eq!(
        organizations.organization_records,
        RepairCounts {
            checked: 2,
            fixed: 1
        }
    );
    assert_state(&db, 3, 99).await;

    let members = run(RepairMemberCounts).await.unwrap().unwrap();
    assert_eq!(
        members.member_counts,
        RepairCounts {
            checked: 2,
            fixed: 1
        }
    );
    assert_state(&db, 3, 1).await;
}

#[tokio::test]
async fn zero_row_member_update_rolls_back_organization_insert_and_retry_is_idempotent() {
    let (db, project) = setup("sqlite::memory:").await;
    db.execute_unprepared(
        "CREATE TRIGGER ignore_count BEFORE UPDATE ON organizations
         BEGIN SELECT RAISE(IGNORE); END;",
    )
    .await
    .unwrap();
    let run =
        || ProjectService::check_consistency(&db, &project, "owner", ConsistencyAction::RepairAll);
    assert!(matches!(run().await, Err(DbErr::RecordNotUpdated)));
    assert_state(&db, 2, 99).await;

    db.execute_unprepared("DROP TRIGGER ignore_count")
        .await
        .unwrap();
    let repaired = run().await.unwrap().unwrap();
    assert_eq!(
        repaired.organization_records,
        RepairCounts {
            checked: 2,
            fixed: 1
        }
    );
    assert_eq!(
        repaired.member_counts,
        RepairCounts {
            checked: 2,
            fixed: 1
        }
    );
    let repeated = run().await.unwrap().unwrap();
    assert_eq!(repeated.organization_records.fixed, 0);
    assert_eq!(repeated.member_counts.fixed, 0);
    assert_state(&db, 3, 1).await;
}

#[tokio::test]
async fn ignored_organization_insert_never_reports_success_or_updates_counts() {
    let (db, project) = setup("sqlite::memory:").await;
    db.execute_unprepared(
        "CREATE TRIGGER ignore_insert BEFORE INSERT ON organizations
         BEGIN SELECT RAISE(IGNORE); END;",
    )
    .await
    .unwrap();
    let result =
        ProjectService::check_consistency(&db, &project, "owner", ConsistencyAction::RepairAll)
            .await;
    assert!(matches!(result, Err(DbErr::RecordNotInserted)));
    assert_state(&db, 2, 99).await;
}

#[tokio::test]
#[ignore = "requires MUMU_R3_POSTGRES_URL for a fresh isolated PostgreSQL database"]
async fn postgres_concurrent_consistency_repairs_apply_each_fix_once() {
    let url = std::env::var("MUMU_R3_POSTGRES_URL").expect("isolated PostgreSQL test database");
    let (db, project) = setup(&url).await;
    // 在本测试刚创建的空库中模拟初始 SQL 的可空列。
    db.execute_unprepared("ALTER TABLE organizations ALTER COLUMN member_count DROP NOT NULL")
        .await
        .unwrap();
    db.execute_unprepared("UPDATE organizations SET member_count = NULL WHERE id = 'existing'")
        .await
        .unwrap();
    let run =
        || ProjectService::check_consistency(&db, &project, "owner", ConsistencyAction::RepairAll);
    let (first, second) = tokio::join!(run(), run());
    let first = first.unwrap().unwrap();
    let second = second.unwrap().unwrap();
    assert_eq!(
        first.organization_records.fixed + second.organization_records.fixed,
        1
    );
    assert_eq!(first.member_counts.fixed + second.member_counts.fixed, 1);
    assert_state(&db, 3, 1).await;
}
