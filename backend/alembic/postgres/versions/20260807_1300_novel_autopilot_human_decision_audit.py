"""Add durable novel autopilot human decision audit records.

Revision ID: 20260807_autopilot_human_decisions
Revises: 20260807_autopilot_retry_backoff
Create Date: 2026-08-07 13:00:00
"""

from typing import Sequence, Union

from alembic import op
import sqlalchemy as sa


revision: str = "20260807_autopilot_human_decisions"
down_revision: Union[str, None] = "20260807_autopilot_retry_backoff"
branch_labels: Union[str, Sequence[str], None] = None
depends_on: Union[str, Sequence[str], None] = None


def upgrade() -> None:
    op.create_table(
        "novel_autopilot_human_decisions",
        sa.Column("id", sa.String(length=36), nullable=False),
        sa.Column("run_id", sa.String(length=36), nullable=False),
        sa.Column("actor_user_id", sa.String(length=100), nullable=False),
        sa.Column("source_step_id", sa.String(length=36), nullable=True),
        sa.Column("decision", sa.String(length=32), nullable=False),
        sa.Column("guidance_digest", sa.String(length=128), nullable=True),
        sa.Column("run_version_before", sa.BigInteger(), nullable=False),
        sa.Column("run_version_after", sa.BigInteger(), nullable=False),
        sa.Column("run_epoch_before", sa.BigInteger(), nullable=False),
        sa.Column("run_epoch_after", sa.BigInteger(), nullable=False),
        sa.Column("created_at", sa.DateTime(), nullable=False),
        sa.ForeignKeyConstraint(
            ["run_id"], ["novel_autopilot_runs.id"], ondelete="CASCADE"
        ),
        sa.ForeignKeyConstraint(
            ["source_step_id"],
            ["novel_autopilot_step_runs.id"],
            ondelete="SET NULL",
        ),
        sa.PrimaryKeyConstraint("id"),
    )
    op.create_index(
        "ix_novel_autopilot_human_decisions_run_created_at_id",
        "novel_autopilot_human_decisions",
        ["run_id", "created_at", "id"],
        unique=False,
    )


def downgrade() -> None:
    op.drop_index(
        "ix_novel_autopilot_human_decisions_run_created_at_id",
        table_name="novel_autopilot_human_decisions",
    )
    op.drop_table("novel_autopilot_human_decisions")
