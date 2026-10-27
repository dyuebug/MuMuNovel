from migrator_app.models import Base, load_all_models


def test_load_all_models_registers_alembic_metadata_tables():
    loaded_model_names = load_all_models()

    assert "Project" in loaded_model_names
    assert "Chapter" in loaded_model_names
    assert "BatchGenerationSnapshot" in loaded_model_names
    assert "NovelAutopilotRun" in loaded_model_names
    assert "NovelAutopilotStepRun" in loaded_model_names
    assert "NovelAutopilotHumanDecision" in loaded_model_names
    assert "projects" in Base.metadata.tables
    assert "chapters" in Base.metadata.tables
    assert "batch_generation_snapshots" in Base.metadata.tables
    assert "novel_autopilot_runs" in Base.metadata.tables
    assert "novel_autopilot_step_runs" in Base.metadata.tables
    human_decisions = Base.metadata.tables["novel_autopilot_human_decisions"]
    assert human_decisions.c.actor_user_id.type.length == 100
    assert human_decisions.c.guidance_digest.type.length == 128
    assert {
        foreign_key.target_fullname: foreign_key.ondelete
        for foreign_key in human_decisions.foreign_keys
    } == {
        "novel_autopilot_runs.id": "CASCADE",
        "novel_autopilot_step_runs.id": "SET NULL",
    }
    assert {
        index.name: tuple(column.name for column in index.columns)
        for index in human_decisions.indexes
    } == {
        "ix_novel_autopilot_human_decisions_run_created_at_id": (
            "run_id",
            "created_at",
            "id",
        ),
    }
