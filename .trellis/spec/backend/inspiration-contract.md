# Inspiration Prompt and Session Contract

## 1. Scope / Trigger

Applies to inspiration candidate generation, refinement, quick completion,
background recovery, and research-use labels. Owners are
`backend-rs/src/api/story/inspiration.rs`, `prompt_template_service.rs`, and
`frontend/src/features/inspiration/sessionContext.ts`.

## 2. Signatures

- `POST /api/inspiration/generate-options`: `step`, `context`, optional research fields.
- `POST /api/inspiration/refine-options`: same fields plus `feedback`, optional `previous_options`.
- `POST /api/inspiration/quick-generate`: existing story fields plus optional `context`.
- `PromptTemplateService::format_prompt_once(template, parameters) -> String`.
- `buildInspirationContext(context, preferences, messages, step) -> InspirationContext`.

## 3. Contracts

- `context.preferences?: string[]` contains explicit chronological feedback:
  latest 12 non-empty entries, each at most 1,000 Unicode characters. Latest
  explicit correction supersedes conflicting older feedback; local wording
  feedback must not become a global plot restriction.
- `context.recent_options?: string[]` contains same-step display history:
  latest 18 non-empty candidates, each at most 500 Unicode characters.
  Non-selection is not dislike. Genre accuracy takes precedence over novelty.
- Both system and user templates are rendered from original source once.
  User text containing `{title}` is data, not another template to expand.
  Unknown placeholders and JSON braces remain unchanged. Do not change the
  global legacy formatter semantics to implement inspiration-specific behavior.
- Default creative policy follows user intent, including quiet everyday
  stories; commercial hooks are conditional on explicit intent. Do not impose
  replacement quotas for plot engines or mandatory twists.
- Results include bounded `session_context`; client checkpoints carry
  `inspiration_context`. Preferences survive cache and supported task recovery.
  Old requests/caches without these fields remain valid.
- Candidate responses expose `research_status`: current backend returns
  `not_requested` or `not_performed`. A query is not evidence of execution.
  UI may claim use only with explicit `used` plus non-empty usable assets.
  Legacy assets remain cached references, not proof of live research.
- Template content changes require matching `content_hash` and sync-rule
  current hashes; preserve legacy hashes for managed upgrade recognition.

## 4. Validation & Error Matrix

| Condition | Required result |
| --- | --- |
| Valid options on first attempt | Return without an extra AI call |
| Invalid JSON, duplicate, count or length failure | Retry with the concrete error and bounded previous output; preserve valid candidates |
| Three structural attempts exhausted | Existing manual/retry fallback, not fabricated creative success |
| Authentication/configuration error | Propagate error, no creative retries |
| Upstream 502/503/504 | Existing temporary fallback with session context |
| Restored candidate result contains an error | Restore step, context and retry request; offer retry/manual entry without consuming fallback labels as story facts |
| Query only, legacy assets, or `used` without assets | No claim that online research was used |

## 5. Good / Base / Bad Cases

- Good: "no conspiracies" survives a title refinement, reload, and description generation.
- Base: an old cache with no preferences restores with an empty feedback list.
- Bad: treating every unselected title as rejected content or forcing conflict
  escalation into a story requested as warm daily life.

## 6. Tests Required

- Rust `inspiration` tests capture prompts for all four steps and both paths,
  brace-containing values, bounded history, template hashes, targeted repair,
  auth routing, temporary fallback and legacy request compatibility.
- Playwright `inspiration-preferences.spec.ts` verifies feedback transport,
  correction order, cache/task restoration, retry/manual entry, quick completion,
  full wizard/genre refinement, and absence of false research claims. Test
  result-context and checkpoint-only recovery separately. Fallback controls
  (`让AI重新生成`, step-specific manual-entry labels, and research-disable retry)
  are actions, not candidate content. Disabled genre batches must not expose
  an active confirmation button.
- `inspiration-web-research-payload.spec.ts` verifies cumulative reference
  transport through real client background-task routes using deterministic mocks.
- Build/lint and scoped rustfmt must pass. Mock tests establish contracts,
  not subjective creativity; paid real-model evaluation requires authorization.

## 7. Wrong vs Correct

```ts
// Wrong: request metadata is not execution evidence.
const used = Boolean(response.research_query);

// Correct: require an explicit use result and actual usable references.
const used = response.research_status === 'used' && usableAssets.length > 0;
```

```rust
// Wrong: a second expansion can interpret user-authored braces as variables.
let rendered = render(render(template, params), params);
// Correct: expand only tokens originating in the bundled template.
let rendered = PromptTemplateService::format_prompt_once(template, params);
```
