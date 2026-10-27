# Inspiration repair design

## Boundaries and data flow

Keep the existing wizard and tracked background client. The page owns bounded session feedback; the service module owns shared API types. Requests carry optional `context.preferences` (chronological explicit feedback strings) and `context.recent_options` (same-step previously displayed candidates). Existing JSON task payload persistence carries these fields without database changes. Cache restoration normalizes the new optional feedback field; old caches default to no feedback. Recent options are projected from existing AI messages rather than persisted as another source of truth.

Feedback is limited to the latest 12 entries, each 1,000 Unicode characters. Same-step recent candidates are limited to 18 entries, each 500 characters. Latest explicit changes supersede earlier conflicting feedback; omission or non-selection does not imply dislike. Initial idea and selected title/description/theme remain distinct context fields. Step-local requests such as changing wording should not automatically change later story facts: prompt instructions distinguish local formatting feedback from continuing creative preferences.

Both generate/refine paths use one prompt-construction boundary. Render original template placeholders once, without recursively replacing brace-containing user values. Preserve unknown placeholders and JSON braces. Do not change global formatter semantics; add an opt-in single-pass formatter in the existing template service and use it for inspiration.

## Prompt policy

Replace only inspiration bundled templates and guards. Preserve template identifiers, tracking marker, JSON shape, and managed hash metadata. No mandatory commercial formulas or fixed allocation of creative roles. Each step defines its own useful diversity: naming perspectives, plausible story developments, thematic readings, or accurate genre facets. Explicit commercial intent remains supported. Quick completion also follows this policy and carries session context so it cannot undo preferences at confirmation.

## Retry and validation

Keep the three-attempt budget. Parse failures and option validation failures both enter the same bounded repair loop. Repair prompts include the concrete reason and bounded prior response, ask to preserve valid candidates and change only broken/duplicate candidates, and keep creative intent unchanged. Avoid unproven semantic thresholds or extra scoring calls. Structural validity is deterministic; semantic quality remains an evaluation concern.

## Research truthfulness

Add optional `research_status` with `not_requested` / `not_performed` for the current owner. A query is planning data, not execution evidence. UI claims research use only with explicit `used` status and non-empty usable assets; legacy assets remain visible as cached references without a success claim. Do not wire external research in this task.

## Compatibility and failure behavior

New context fields are optional and bounded at the model boundary even for direct callers. Old request shapes, task types, fallback options, manual entry, and response fields remain valid. Keep 502/503/504 fallback and configuration/auth failures distinct. Fix the page's StrictMode mounted-guard reset while touching the same async path; stale completions remain rejected.

## Rollback and risks

No migration, deployment, or external service change. Roll back this task's source/template edits together if needed; do not reset unrelated work. Prompt changes cannot prove creative quality on their own. Deterministic provider tests prove prompts, retry routing and state transport; a documented human comparison is required before a subjective improvement claim.
