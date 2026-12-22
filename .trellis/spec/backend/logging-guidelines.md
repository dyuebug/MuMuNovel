# Rust logging and diagnostics

## Bootstrap and transport

[main.rs](../../../backend-rs/src/main.rs) initializes tracing. Keep diagnostic logs on stderr for structured migration and release-preflight commands so stdout remains parseable. The [router](../../../backend-rs/src/api/router.rs) installs request IDs and traces HTTP requests. Preserve correlation through asynchronous work when available.

## Review checklist

- Record the operation, stage, safe task identifier, elapsed time and failure class. Prefer structured tracing fields. Use debug for diagnostic detail, info for lifecycle changes, warn for recoverable conditions and error for failed operations.
- Keep prompts, chapter content, reasoning, authentication headers, cookies, raw provider bodies and connection strings out of logs. Avoid secrets in query strings because request URIs may be recorded.
- Separate task progress from durable business decisions. Verify actual persisted state after retries or restarts. Logs alone do not prove completion.
- Inspect success, cancellation and error samples with synthetic data. Redact before sharing evidence. Preserve structured CLI output and check exit codes.
