"""Negative controls for the isolated workload. No database or Docker required."""
import sys
from pathlib import Path
from types import SimpleNamespace

import pytest


@pytest.fixture(scope="module")
def suite():
    with pytest.MonkeyPatch.context() as patch:
        patch.syspath_prepend(str(Path(__file__).resolve().parents[2] / "tools"))
        import run_release_workload as runner
        import workload_scenario as scenario
        yield SimpleNamespace(runner=runner, scenario=scenario)


def test_business_failure_is_not_http_success(suite):
    class Client:
        def request(self, *args, **kwargs):
            return SimpleNamespace(status_code=200, json=lambda: {"success": False})

    with pytest.raises(RuntimeError, match="business"):
        suite.scenario.api(Client(), "/api/projects")


@pytest.mark.parametrize("scope, ready", [("runtime", True), ("production_release", False)])
def test_release_scope_and_readiness_are_required(suite, monkeypatch, scope, ready):
    def response(_, path):
        if path in ("/livez", "/health"):
            return {"status": "ok"}
        release = path == "/releasez"
        return {"status": "ready", "runtime_ready": True, "release_ready": ready if release else True,
                "readiness_scope": scope if release else "runtime"}

    monkeypatch.setattr(suite.scenario, "api", response)
    with pytest.raises(RuntimeError, match="/releasez"):
        suite.scenario.probe(None)


@pytest.mark.parametrize("fault", ["foreign", "missing_result", "missing_done", "failed"])
def test_stream_requires_matching_task_and_completion(suite, fault):
    events = [{"type": kind, "task_id": "a", "status": "running" if kind == "connected" else "completed"}
              for kind in ("connected", "result", "done")]
    suite.scenario.validate_stream(events, "a")
    if fault == "foreign":
        events[1]["task_id"] = "b"
    elif fault == "failed":
        events[-1]["status"] = "failed"
    else:
        events.pop(1 if fault == "missing_result" else 2)
    with pytest.raises(RuntimeError):
        suite.scenario.validate_stream(events, "a")


def test_metrics_separate_requests_and_journeys(suite):
    metrics = suite.scenario.Metrics()
    with pytest.raises(TimeoutError):
        with metrics.measure("edit"), metrics.measure("http.save"):
            raise TimeoutError
    report = metrics.summary(2)
    assert report["requests"] == report["http_errors"] == 1
    assert report["failures"] == {"edit": 1, "http.save": 1}
    assert report["requests_per_second"] == 0.5


@pytest.mark.parametrize("change", [
    {"requests": 20}, {"model_calls": 2}, {"model_calls": 0},
    {"failures": {"http.open": 1}}, {"journey_errors": ["TimeoutError"]},
])
def test_cannot_pass_incomplete_stage(suite, change):
    row = {"failures": {}, "journey_errors": [], "requests": 21, "model_calls": 1,
           "latency_ms": {key: {"count": 3 if key == "edit" else 1}
                          for key in ("edit", "polish", "model", "server_task")}}
    suite.runner.validate_stage(row, 1, 3)
    with pytest.raises(RuntimeError):
        suite.runner.validate_stage({**row, **change}, 1, 3)


def test_failed_run_writes_negative_evidence(suite, monkeypatch, tmp_path):
    def fail(*_, **kwargs):
        assert kwargs['model_delay_ms'] == 200
        raise RuntimeError("private debug message")

    monkeypatch.setattr(sys, "argv", ["run_release_workload.py"])
    monkeypatch.setattr(suite.runner, "TARGET", tmp_path)
    monkeypatch.setattr(suite.runner, "run", fail)
    with pytest.raises(RuntimeError):
        suite.runner.main()
    saved = next(tmp_path.rglob("acceptance-*.json")).read_text(encoding="utf-8")
    assert '"functional_pass": false' in saved
    assert "private debug message" not in saved



def test_window_p95_uses_first_and_last_thirds(suite):
    metrics = suite.scenario.Metrics()
    metrics.samples["edit"] = [1, 1, 70, 90, 2, 2]
    metrics.samples["polish"] = [7, 9]
    assert metrics.windows() == {"edit": [1.0, 2.0]}


@pytest.mark.parametrize("fault", ["lost_result", "silent_retry", "lost_reason"])
def test_local_restore_rejects_incorrect_recovery(suite, monkeypatch, tmp_path, fault):
    scenario = suite.scenario
    model = SimpleNamespace(calls=0)
    lab = SimpleNamespace(cwd=tmp_path, model=model, start_local=lambda: None, restore=lambda: None)
    runtime = tmp_path / "data/runtime"
    runtime.mkdir(parents=True)
    (runtime / "background_tasks.json").write_text(
        '{"items":[{"task_id":"saved","status":"completed"},{"task_id":"later","status":"pending"}]}',
        encoding="utf-8",
    )

    def polish(*_):
        model.calls += 1
        return "saved"

    writer = SimpleNamespace(client=None, login=lambda: None, verify=lambda: None, connect=lambda _: None,
                             polish=polish)

    def response(_, path, *args, **kwargs):
        if path == scenario.TASKS:
            return {"task_id": "later"}
        if path.endswith("/saved"):
            return {"status": "completed", "result": {"original_text": "快照前润色",
                    "polished_text": "" if fault == "lost_result" else scenario.MODEL_TEXT}}
        if fault == "silent_retry":
            model.calls += 1
        return {"status": "failed", "terminal_reason": None if fault == "lost_reason" else "restart_required"}

    monkeypatch.setattr(scenario, "probe", lambda _: None)
    monkeypatch.setattr(scenario, "api", response)
    with pytest.raises(RuntimeError, match="snapshot result|interrupted task|local replay"):
        scenario.local_recovery(lab, writer)
