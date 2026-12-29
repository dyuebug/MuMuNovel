import re
from pathlib import Path

from alembic.config import Config
from alembic.script import ScriptDirectory
from migrator_app.models import AnalysisTask


BACKEND_ROOT = Path(__file__).resolve().parents[2]
RUST_MIGRATION_METADATA = (
    BACKEND_ROOT.parent
    / "backend-rs"
    / "src"
    / "services"
    / "system"
    / "migrations.rs"
)
REVISION = "20260810_project_current_words_backfill"
DOWN_REVISION = "20260807_autopilot_human_decisions"
MIGRATION_FILENAME = "20260810_1200_project_current_words_backfill.py"
RUST_SQL_CONSTANT = "PROJECT_CURRENT_WORDS_BACKFILL_UPGRADE_STEPS"


def _alembic_scripts() -> ScriptDirectory:
    config = Config(str(BACKEND_ROOT / "alembic-postgres.ini"))
    config.set_main_option(
        "script_location",
        str(BACKEND_ROOT / "alembic" / "postgres"),
    )
    return ScriptDirectory.from_config(config)


def _rust_source() -> str:
    return RUST_MIGRATION_METADATA.read_text(encoding="utf-8")


def _normalized_sql(sql: str) -> str:
    return " ".join(sql.split()).rstrip(";")


def _rust_backfill_sql(source: str) -> str:
    block_match = re.search(
        rf"const {RUST_SQL_CONSTANT}: &\[RustMigrationSqlStep\]\s*=\s*"
        r"&\[(.*?)\n\];",
        source,
        re.DOTALL,
    )
    assert block_match is not None, "Rust backfill SQL constant must be present"
    sql_match = re.search(
        r'sql:\s*r#"(.*?)"#\s*,',
        block_match.group(1),
        re.DOTALL,
    )
    assert sql_match is not None, "Rust backfill SQL step must be present"
    return sql_match.group(1)


def test_analysis_heartbeat_is_nullable_and_follows_runtime_indexes(monkeypatch):
    scripts = _alembic_scripts()
    head = "20261229_analysis_heartbeat"
    assert scripts.get_current_head() == head
    assert f'pub(crate) const POSTGRES_ALEMBIC_HEAD: &str = "{head}";' in _rust_source()
    revision = scripts.get_revision(head)
    assert revision.down_revision == "20261222_runtime_indexes"
    statements = []
    monkeypatch.setattr(revision.module.op, "execute", statements.append)
    revision.module.upgrade()
    revision.module.downgrade()
    assert statements == [
        "ALTER TABLE analysis_tasks ADD COLUMN heartbeat_at TIMESTAMP WITHOUT TIME ZONE",
        "ALTER TABLE analysis_tasks DROP COLUMN heartbeat_at",
    ]
    heartbeat = AnalysisTask.__table__.c.heartbeat_at
    assert heartbeat.nullable and heartbeat.default is None and heartbeat.server_default is None
    assert str(heartbeat.type) == str(AnalysisTask.__table__.c.started_at.type)


def test_shared_tasks_follow_project_current_words_backfill(monkeypatch):
    scripts = _alembic_scripts()
    indexes = scripts.get_revision("20261222_runtime_indexes")
    assert indexes.down_revision == "20261221_shared_tasks"
    sql = RUST_MIGRATION_METADATA.with_name("schema_migration_runtime_indexes.sql")
    assert indexes.module.UPGRADE_SQL.strip() == sql.read_text(encoding="utf-8").strip()
    shared = scripts.get_revision(indexes.down_revision)
    assert shared.down_revision == REVISION
    statements = []
    monkeypatch.setattr(shared.module.op, "execute", statements.append)
    shared.module.upgrade()
    sql = RUST_MIGRATION_METADATA.with_name("schema_migration_shared_tasks.sql").read_text(encoding="utf-8")
    assert statements == [step.strip() for step in sql.split(";") if step.strip()]
    revision = scripts.get_revision(REVISION)
    assert revision is not None
    assert revision.down_revision == DOWN_REVISION
    assert Path(revision.path).name == MIGRATION_FILENAME

    source = _rust_source()
    catalog_entry = re.search(
        r"MigrationRevisionCatalogEntry\s*\{\s*"
        rf'revision:\s*"{REVISION}",\s*'
        rf'down_revision:\s*Some\("{DOWN_REVISION}"\),\s*'
        rf'filename:\s*"{MIGRATION_FILENAME}",\s*\}}',
        source,
        re.DOTALL,
    )
    assert catalog_entry is not None


def test_project_current_words_backfill_matches_rust_sql_and_is_fail_safe(
    monkeypatch,
):
    revision = _alembic_scripts().get_revision(REVISION)
    assert revision is not None
    migration = revision.module
    executed_sql: list[str] = []
    monkeypatch.setattr(
        migration.op,
        "execute",
        lambda statement: executed_sql.append(str(statement)),
    )

    migration.upgrade()
    migration.downgrade()

    assert len(executed_sql) == 1
    python_sql = _normalized_sql(executed_sql[0])
    rust_sql = _normalized_sql(_rust_backfill_sql(_rust_source()))
    assert python_sql == rust_sql
    assert "UPDATE projects AS p" in python_sql
    assert "LEFT JOIN chapters AS chapter_rows" in python_sql
    assert "SUM(GREATEST(chapter_rows.word_count, 0))" in python_sql
    assert "LEAST(" in python_sql and "2147483647" in python_sql
    assert "p.current_words IS DISTINCT FROM totals.current_words" in python_sql
    assert "updated_at = CURRENT_TIMESTAMP" in python_sql

