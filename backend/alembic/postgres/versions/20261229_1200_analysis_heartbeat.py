"""Track model wait activity without changing analysis start or completion times."""

from alembic import op

revision = "20261229_analysis_heartbeat"
down_revision = "20261222_runtime_indexes"
branch_labels = None
depends_on = None


def upgrade() -> None:
    op.execute("ALTER TABLE analysis_tasks ADD COLUMN heartbeat_at TIMESTAMP WITHOUT TIME ZONE")


def downgrade() -> None:
    op.execute("ALTER TABLE analysis_tasks DROP COLUMN heartbeat_at")
