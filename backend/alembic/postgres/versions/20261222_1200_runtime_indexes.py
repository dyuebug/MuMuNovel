"""Index project chapter ranges and active chapter generation tasks."""

from alembic import op

revision = "20261222_runtime_indexes"
down_revision = "20261221_shared_tasks"
branch_labels = None
depends_on = None

UPGRADE_SQL = """
CREATE INDEX ix_chapters_project_number ON chapters (project_id, chapter_number);
CREATE INDEX ix_batch_generation_active ON batch_generation_tasks (user_id, project_id)
    WHERE status IN ('pending', 'running');
"""


def upgrade() -> None:
    for statement in UPGRADE_SQL.split(";"):
        if statement.strip():
            op.execute(statement.strip())


def downgrade() -> None:
    op.drop_index("ix_batch_generation_active")
    op.drop_index("ix_chapters_project_number")
