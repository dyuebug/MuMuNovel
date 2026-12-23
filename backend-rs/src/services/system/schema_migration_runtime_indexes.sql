CREATE INDEX ix_chapters_project_number ON chapters (project_id, chapter_number);
CREATE INDEX ix_batch_generation_active ON batch_generation_tasks (user_id, project_id)
    WHERE status IN ('pending', 'running');
