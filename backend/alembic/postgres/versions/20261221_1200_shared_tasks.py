"""Shared background task leases and bounded live output."""

from alembic import op

revision = "20261221_shared_tasks"
down_revision = "20260810_project_current_words_backfill"
branch_labels = None
depends_on = None

UPGRADE_SQL = """
CREATE TABLE background_tasks (
    task_id TEXT PRIMARY KEY,
    user_id TEXT NOT NULL,
    project_id TEXT NOT NULL,
    task_type TEXT NOT NULL,
    fingerprint TEXT,
    status TEXT NOT NULL CHECK (status IN ('pending','running','completed','failed','cancelled')),
    record JSONB NOT NULL,
    replay_payload JSONB,
    owner TEXT NOT NULL,
    lease_until TIMESTAMPTZ,
    version BIGINT NOT NULL DEFAULT 1,
    cursor_id BIGINT NOT NULL DEFAULT 0,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp(),
    CHECK ((status IN ('pending','running')) = (lease_until IS NOT NULL)),
    CHECK (record->>'task_id' = task_id AND record->>'user_id' = user_id AND record->>'status' = status)
);
CREATE UNIQUE INDEX background_tasks_active_key ON background_tasks(user_id,project_id,task_type,fingerprint)
    WHERE lease_until IS NOT NULL AND fingerprint IS NOT NULL;
CREATE INDEX background_tasks_expiry ON background_tasks(lease_until) WHERE lease_until IS NOT NULL;
CREATE INDEX background_tasks_user ON background_tasks(user_id,updated_at DESC,task_id);
CREATE UNLOGGED TABLE background_task_events (
    task_id TEXT NOT NULL REFERENCES background_tasks(task_id) ON DELETE CASCADE,
    cursor_id BIGINT NOT NULL,
    event JSONB NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp(),
    PRIMARY KEY (task_id,cursor_id)
);
CREATE INDEX background_task_events_time ON background_task_events(created_at);
"""


def upgrade() -> None:
    for statement in UPGRADE_SQL.split(";"):
        if statement.strip():
            op.execute(statement.strip())


def downgrade() -> None:
    op.drop_table("background_task_events")
    op.drop_table("background_tasks")
