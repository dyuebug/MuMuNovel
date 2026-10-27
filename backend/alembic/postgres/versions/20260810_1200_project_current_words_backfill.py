"""Reconcile project word totals from formal chapters.

Revision ID: 20260810_project_current_words_backfill
Revises: 20260807_autopilot_human_decisions
Create Date: 2026-08-10 12:00:00
"""

from typing import Sequence, Union

from alembic import op
import sqlalchemy as sa


revision: str = "20260810_project_current_words_backfill"
down_revision: Union[str, None] = "20260807_autopilot_human_decisions"
branch_labels: Union[str, Sequence[str], None] = None
depends_on: Union[str, Sequence[str], None] = None


PROJECT_CURRENT_WORDS_BACKFILL_SQL = """
UPDATE projects AS p
SET current_words = totals.current_words,
    updated_at = CURRENT_TIMESTAMP
FROM (
    SELECT project_rows.id AS project_id,
           LEAST(
               COALESCE(SUM(GREATEST(chapter_rows.word_count, 0)), 0),
               2147483647
           )::INTEGER AS current_words
    FROM projects AS project_rows
    LEFT JOIN chapters AS chapter_rows
        ON chapter_rows.project_id = project_rows.id
    GROUP BY project_rows.id
) AS totals
WHERE p.id = totals.project_id
  AND p.current_words IS DISTINCT FROM totals.current_words
"""


def upgrade() -> None:
    op.execute(sa.text(PROJECT_CURRENT_WORDS_BACKFILL_SQL))


def downgrade() -> None:
    # The pre-reconciliation aggregate values cannot be reconstructed safely.
    pass
