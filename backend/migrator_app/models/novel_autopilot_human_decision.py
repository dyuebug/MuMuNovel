"""Durable novel autopilot human-decision audit model for Alembic metadata."""

from __future__ import annotations

from sqlalchemy import BigInteger, Column, DateTime, ForeignKey, Index, String

from migrator_app.models import Base


class NovelAutopilotHumanDecision(Base):
    """Immutable record of one accepted human decision for a durable Run."""

    __tablename__ = "novel_autopilot_human_decisions"
    __table_args__ = (
        Index(
            "ix_novel_autopilot_human_decisions_run_created_at_id",
            "run_id",
            "created_at",
            "id",
        ),
    )

    id = Column(String(36), primary_key=True)
    run_id = Column(
        String(36),
        ForeignKey("novel_autopilot_runs.id", ondelete="CASCADE"),
        nullable=False,
    )
    actor_user_id = Column(String(100), nullable=False)
    source_step_id = Column(
        String(36),
        ForeignKey("novel_autopilot_step_runs.id", ondelete="SET NULL"),
        nullable=True,
    )
    decision = Column(String(32), nullable=False)
    guidance_digest = Column(String(128), nullable=True)
    run_version_before = Column(BigInteger, nullable=False)
    run_version_after = Column(BigInteger, nullable=False)
    run_epoch_before = Column(BigInteger, nullable=False)
    run_epoch_after = Column(BigInteger, nullable=False)
    created_at = Column(DateTime, nullable=False)
