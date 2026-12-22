# Database Guidelines

> Database patterns and conventions for this project.

---

## Overview

Rust services use SeaORM with entities under `backend-rs/src/models/`. Compose deploys PostgreSQL and runs the Rust migration executor before the server. SQLite remains a build and test capability. See the [database guide](../../../docs/08-数据库设计.md).

## Query Patterns

- Scope lookups by the authenticated owner and resource. Keep a stable order when paginating.
- Preserve version, status and ownership checks at commit time. Check affected rows. Keep related writes in a transaction and verify rollback on partial failure.
- Trace polling, SSE, replay and UI consumers before changing task columns or defaults.
- Preserve query semantics when reusing repository code. Avoid holding transactions across model calls.

### Convention: Nullable CAS Fences Must Use Explicit NULL Predicates

When a SeaORM optimistic-lock or ownership fence accepts `Option<T>`, branch explicitly:

```rust
let update = match expected_task_id {
    Some(task_id) => update.filter(Column::ActiveTaskId.eq(task_id)),
    None => update.filter(Column::ActiveTaskId.is_null()),
};
```

Do not rely on `.eq(Option::None)` to produce portable SQL. A SQLite repository test may pass while
the production PostgreSQL update affects zero rows and surfaces as a false `stale_version`. Preserve
all other version/epoch/task/status predicates, add regression coverage for both NULL and non-NULL
branches, and validate critical orchestration paths against real PostgreSQL.

---

## Migrations

Review the Rust revision catalog, executable steps, existing SQL, ORM model, service DTO, test data and downstream consumers together. Exercise empty, previous and current schemas in isolation. Check lock contention and failure recovery. Do not change startup schema sync to bypass migrations.

The following Alembic rules apply to frozen metadata and support tooling.

### Convention: Central Alembic Model Registry

**What**: Alembic env files must load models through the centralized
`migrator_app.models.load_all_models()` entrypoint instead of
duplicating manual import lists.

**Why**: The project still keeps a frozen Python migrator metadata package for
schema health and legacy inspection. Centralizing the registry avoids env-file
drift, keeps PostgreSQL inspection consistent, and makes it
obvious which helper owns metadata population.

**Signature**:

```python
from migrator_app.models import Base, load_all_models

loaded_model_names: tuple[str, ...] = load_all_models()
```

**Contracts**:
- `migrator_app.models` exports the lazy model package, `Base`, and the
  Alembic `load_all_models()` helper for metadata population.
- Call `load_all_models()` before binding `target_metadata = Base.metadata`.
- The helper is expected to import every declared ORM model module so Alembic
  can see the full metadata set.
- The helper is used by `backend/alembic/postgres/env.py`; the legacy SQLite
  Alembic profile has been retired.
- The returned tuple is informational; the important side effect is metadata
  registration on `Base`.
- PostgreSQL Alembic env should resolve `DATABASE_URL` directly from
  environment variables and `.env` loading in the env module itself instead of
  depending on the retired `migrator_app.config` compatibility layer.
- Migration maintenance scripts should prefer standard-library logging over
  importing the retired `migrator_app.logger` compatibility layer.
- `migrator_app.config` and `migrator_app.logger` are retired from the
  migrator package. Test-only rollback adapters may resolve those historical
  module names through `backend/tests/test_support/retired_runtime_test_support.py`, but
  live migration code must not import them.
- The remaining Python database/session helper used by tests lives in
  `backend/tests/test_support/database_test_support.py`; production migrations remain independent of this test fixture.

**Validation & Error Matrix**:
- Helper not called before `target_metadata` setup -> Alembic metadata may be
  incomplete and revision health checks can miss tables.
- Helper called multiple times -> safe; repeated imports should not change the
  metadata contract.
- Legacy SQLite env is restored or imported -> reject; the profile is retired.
- Env module forgets to load `DATABASE_URL` locally -> the migration tool can
  fall back to the wrong connection string or import a broader Python config
  package than necessary.

**Good/Base/Bad Cases**:
- Good: the PostgreSQL environment loads the central registry before accessing metadata.
- Bad: an environment hard-codes imports, restores a retired SQLite gate or binds metadata before registration.

**Tests Required**:
- Add a focused test that calls `load_all_models()` and asserts representative
  Alembic tables exist in `Base.metadata.tables`.
- Keep Alembic versioning / revision health tests passing after registry
  changes.
- If env loading changes, run the schema migration metadata owner tests plus
  the revision health check.
- Test fixtures that call `Base.metadata.create_all()` should preload the full
  registry through `migrator_app.models.load_all_models()` when they need
  cross-table foreign keys such as `chapters` or `story_memories`.

**Wrong vs Correct**:

#### Wrong

```python
from migrator_app.models import Chapter, Project, User

target_metadata = Base.metadata
```

#### Correct

```python
from migrator_app.models import load_all_models

load_all_models()
target_metadata = Base.metadata
```

### Convention: Retired SQLite Alembic Profile

**What**: The SQLite Alembic profile is retired and no longer kept as a
runtime or inspection entrypoint. The repository should not add new code that
depends on `backend/alembic/sqlite/env.py`, `alembic-sqlite.ini`, or a legacy
SQLite migration gate.

**Why**: The final migration target is Rust-owned PostgreSQL schema
management. Keeping a second Alembic profile around invites drift, duplicate
bootstrap logic, and false confidence that SQLite is still a supported
migration path.

**Contract**:
- Rust `migration-executor` applies production migrations. The PostgreSQL Alembic environment supports historical inspection.
- SQLite migration scripts, if any historical copies remain in the tree, are
  archive-only source-map artifacts and must not be treated as supported
  runtime inputs.
- Tests should not rely on an opt-in SQLite gate to prove active behavior.

**Validation**:
- Search the active backend code for `MUMUNOVEL_ALLOW_LEGACY_SQLITE_ALEMBIC`
  and `backend/alembic/sqlite/env.py`; they should not appear in live
  implementation paths.
- If the repository still contains archived SQLite migration history, it must
  be isolated from the default migration flow and documented as retired.

---

## Naming and review

Register SeaORM models in `backend-rs/src/models/mod.rs`. Preserve table names and nullability. Trace database defaults independently of Rust and Python defaults. For example, compare [batch tasks](../../../backend-rs/src/models/batch_generation_task.rs) with [snapshots](../../../backend-rs/src/models/batch_generation_snapshot.rs) and the recovery consumer. Never infer cross-process safety from the generic in-memory task registry.

Shared task admission and the queued audit must commit together. Use the database clock for leases and a new owner token on each takeover. Reject stale progress, output and terminal writes. Keep chapter content, history, word totals and the pending analysis receipt in one transaction. See the [PostgreSQL test matrix](../../../docs/06-后端开发.md).
