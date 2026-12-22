import json
from pathlib import Path
from types import SimpleNamespace

import pytest

from tests.test_support.batch_generation_status_read_owner_test_adapter import (
    build_batch_task_terminal_status,
    build_legacy_batch_task_terminal_status,
)
from tools import run_batch_terminal_status_smoke as smoke


@pytest.mark.parametrize("case", json.loads(
    Path(__file__).with_name("batch_terminal_cases.json").read_text(encoding="utf-8")
))
def test_manual_review_projection_and_smoke(case, monkeypatch):
    failure = case["failure"]
    task = SimpleNamespace(status="failed", failed_chapters=[failure])
    projection = build_batch_task_terminal_status(task)
    assert projection == case["expected"]
    legacy = build_legacy_batch_task_terminal_status(task)
    assert legacy == {
        "terminal_reason": "manual_review",
        "terminal_label": failure.get("quality_gate_label", "需人工复核"),
        "review_required": True,
        "can_resume": False,
    }
    payload = {**vars(task), **projection}
    monkeypatch.setattr(smoke, "http_get_json", lambda *args, **kwargs: payload)
    args = dict(base_url="http://localhost", scenario_name="review", task_id="t",
                smoke_user_id="u", expected_terminal_label="执行失败", http_timeout=1)
    assert smoke.verify_scenario(**args).ok
    payload.update(legacy)
    with pytest.raises(smoke.SmokeFailure):
        smoke.verify_scenario(**args)
