# Backend Development Guidelines

> Best practices for backend development in this project.

---

## Overview

This directory contains project-specific backend conventions extracted from the
current MuMuNovel codebase. The goal is to describe how backend code actually
works today, including the Rust bootstrap and module boundaries, shared-runtime task
patterns, and migration-sensitive areas.

---

## Guidelines Index

| Guide | Description | Status |
|-------|-------------|--------|
| [Directory Structure](./directory-structure.md) | Module organization and file layout | Filled |
| [Database Guidelines](./database-guidelines.md) | ORM patterns, queries, migrations | Filled |
| [Error Handling](./error-handling.md) | Error types, handling strategies | Filled |
| [Quality Guidelines](./quality-guidelines.md) | Code standards, forbidden patterns | Filled |
| [Rust Build Configurations](./build-configurations.md) | Cargo feature matrix, workspace ownership, measurements, and transport compatibility | Filled |
| [Logging Guidelines](./logging-guidelines.md) | Structured logging, log levels | Filled |
| [Inspiration Contract](./inspiration-contract.md) | Prompt rendering, feedback/history, recovery, and research truthfulness | Filled |
| [Autopilot Invocation Audit](./autopilot-invocation-audit.md) | R7 durable audit schema, lifecycle, privacy, and read contract | Filled |
| [Durable Novel Autopilot](./durable-novel-autopilot.md) | Resumable whole-book orchestration, API/DB/task fences, privacy, completion, and validation | Filled |

---

## How to Use These Guidelines

Read these before changing backend code:

1. [Directory Structure](./directory-structure.md)
2. [Database Guidelines](./database-guidelines.md)
3. [Error Handling](./error-handling.md)
4. [Logging Guidelines](./logging-guidelines.md)
5. [Quality Guidelines](./quality-guidelines.md)
   Read [Rust Build Configurations](./build-configurations.md) when changing Cargo,
   build images/CI, workspace ownership, or optional DB/MCP dependencies.
   Read [Inspiration Contract](./inspiration-contract.md) when changing inspiration prompts, session payloads, retry, or research labels.
6. [Autopilot Invocation Audit](./autopilot-invocation-audit.md) when changing `novel_autopilot` audit, migration, or history behavior
7. [Durable Novel Autopilot](./durable-novel-autopilot.md) when changing `novel_book_autopilot`, Run/Step persistence, recovery, completion, or Workbench contracts

Also read `../guides/index.md` when the task involves cross-layer changes,
repeated patterns, config changes, route/schema payload updates, or task/state
shape changes.

## Current project references

- [Architecture and task ownership](../../../docs/architecture/evolution.zh-CN.md)
- [Rust implementation boundaries](../../../backend-rs/CLAUDE.md)
- [Python support and retirement review](../../../backend/CLAUDE.md)

Use English for these specifications. Historical scenarios describe their original migration stage. Follow the current Rust entrypoints for new behavior.
