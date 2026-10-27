import re
from pathlib import Path

import sqlalchemy as sa
from alembic.config import Config
from alembic.script import ScriptDirectory


BACKEND_ROOT = Path(__file__).resolve().parents[2]
RUST_MIGRATION_METADATA = (
    BACKEND_ROOT.parent
    / "backend-rs"
    / "src"
    / "services"
    / "schema_migration_metadata_service.rs"
)
HUMAN_DECISION_TABLE = "novel_autopilot_human_decisions"
HUMAN_DECISION_INDEX = "ix_novel_autopilot_human_decisions_run_created_at_id"
HUMAN_DECISION_REVISION = "20260807_autopilot_human_decisions"


def _alembic_scripts() -> ScriptDirectory:
    config = Config(str(BACKEND_ROOT / "alembic-postgres.ini"))
    config.set_main_option(
        "script_location",
        str(BACKEND_ROOT / "alembic" / "postgres"),
    )
    return ScriptDirectory.from_config(config)


def _rust_source() -> str:
    return RUST_MIGRATION_METADATA.read_text(encoding="utf-8")


def _rust_sql_steps(source: str, constant_name: str) -> list[str]:
    block_match = re.search(
        rf"const {re.escape(constant_name)}: &\[RustMigrationSqlStep\] = &\[(.*?)\n\];",
        source,
        re.DOTALL,
    )
    assert block_match is not None, (
        f"Rust migration SQL constant {constant_name} must be present"
    )

    steps = []
    for match in re.finditer(
        r'sql:\s*(?:r#"(.*?)"#|"([^"]*)")\s*,',
        block_match.group(1),
        re.DOTALL,
    ):
        steps.append(
            match.group(1) if match.group(1) is not None else match.group(2)
        )
    assert steps, (
        f"Rust migration SQL constant {constant_name} must contain SQL steps"
    )
    return steps


def _normalized_sql(steps: list[str]) -> str:
    return " ".join(" ".join(step.split()) for step in steps)


def test_human_decision_revision_matches_rust_revision_catalog():
    scripts = _alembic_scripts()
    alembic_revision = scripts.get_revision(HUMAN_DECISION_REVISION)
    assert alembic_revision is not None

    catalog_match = re.search(
        rf'MigrationRevisionCatalogEntry\s*\{{\s*'
        rf'revision:\s*"{HUMAN_DECISION_REVISION}",\s*'
        r'down_revision:\s*Some\("([^"]+)"\),\s*'
        r'filename:\s*"([^"]+)",\s*\}',
        _rust_source(),
        re.DOTALL,
    )
    assert catalog_match is not None

    assert alembic_revision.revision == HUMAN_DECISION_REVISION
    assert alembic_revision.down_revision == catalog_match.group(1)
    assert Path(alembic_revision.path).name == catalog_match.group(2)


def test_human_decision_alembic_operations_match_rust_executable_contract(
    monkeypatch,
):
    scripts = _alembic_scripts()
    revision = scripts.get_revision(HUMAN_DECISION_REVISION)
    assert revision is not None
    migration = revision.module

    created_tables: list[tuple[str, tuple[object, ...]]] = []
    created_indexes: list[tuple[str, str, tuple[str, ...], bool]] = []
    dropped_objects: list[tuple[str, str, str | None]] = []
    monkeypatch.setattr(
        migration.op,
        "create_table",
        lambda name, *elements, **_kwargs: created_tables.append((name, elements)),
    )
    monkeypatch.setattr(
        migration.op,
        "create_index",
        lambda name, table_name, columns, unique=False, **_kwargs: created_indexes.append(
            (name, table_name, tuple(columns), unique)
        ),
    )
    monkeypatch.setattr(
        migration.op,
        "drop_index",
        lambda name, table_name=None, **_kwargs: dropped_objects.append(
            ("index", name, table_name)
        ),
    )
    monkeypatch.setattr(
        migration.op,
        "drop_table",
        lambda name, **_kwargs: dropped_objects.append(("table", name, None)),
    )

    migration.upgrade()
    migration.downgrade()

    assert len(created_tables) == 1
    table_name, table_elements = created_tables[0]
    python_foreign_keys = {
        (
            tuple(constraint.column_keys),
            tuple(element.target_fullname for element in constraint.elements),
            constraint.ondelete,
        )
        for constraint in table_elements
        if isinstance(constraint, sa.ForeignKeyConstraint)
    }
    python_indexes = set(created_indexes)
    python_downgrade = set(dropped_objects)

    source = _rust_source()
    rust_upgrade = _normalized_sql(
        _rust_sql_steps(source, "AUTOPILOT_HUMAN_DECISIONS_UPGRADE_STEPS")
    )
    rust_downgrade = _normalized_sql(
        _rust_sql_steps(source, "AUTOPILOT_HUMAN_DECISIONS_DOWNGRADE_STEPS")
    )
    rust_table_match = re.search(
        r"CREATE TABLE\s+(\w+)",
        rust_upgrade,
        re.IGNORECASE,
    )
    rust_foreign_keys = {
        ((local_column,), (f"{target_table}.{target_column}",), ondelete.upper())
        for local_column, target_table, target_column, ondelete in re.findall(
            r"FOREIGN KEY\s*\((\w+)\)\s*REFERENCES\s+(\w+)\s*\((\w+)\)\s*"
            r"ON DELETE\s+(CASCADE|SET NULL)",
            rust_upgrade,
            re.IGNORECASE,
        )
    }
    rust_indexes = {
        (
            name,
            index_table,
            tuple(column.strip() for column in columns.split(",")),
            False,
        )
        for name, index_table, columns in re.findall(
            r"CREATE INDEX\s+(\w+)\s+ON\s+(\w+)\s*\(([^)]+)\)",
            rust_upgrade,
            re.IGNORECASE,
        )
    }
    rust_dropped_objects = {
        ("index", name, HUMAN_DECISION_TABLE)
        for name in re.findall(r"DROP INDEX\s+(\w+)", rust_downgrade, re.IGNORECASE)
    }
    rust_dropped_objects.update(
        ("table", name, None)
        for name in re.findall(r"DROP TABLE\s+(\w+)", rust_downgrade, re.IGNORECASE)
    )

    assert rust_table_match is not None
    assert table_name == rust_table_match.group(1) == HUMAN_DECISION_TABLE
    assert python_foreign_keys == rust_foreign_keys == {
        (("run_id",), ("novel_autopilot_runs.id",), "CASCADE"),
        (("source_step_id",), ("novel_autopilot_step_runs.id",), "SET NULL"),
    }
    assert python_indexes == rust_indexes == {
        (
            HUMAN_DECISION_INDEX,
            HUMAN_DECISION_TABLE,
            ("run_id", "created_at", "id"),
            False,
        )
    }
    assert python_downgrade == rust_dropped_objects == {
        ("index", HUMAN_DECISION_INDEX, HUMAN_DECISION_TABLE),
        ("table", HUMAN_DECISION_TABLE, None),
    }
