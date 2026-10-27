# Completion Audit

## Scope

Audit against the eight PRD acceptance criteria, the approved design, and the
implementation checklist. Baseline remains `b27d2e5` on `dev`; no new commit,
push, branch, migration, external retrieval service or deployment is required
or authorized for this development deliverable.

## Requirement-by-requirement evidence

| PRD criterion | Current implementation and authoritative checks | Result |
| --- | --- | --- |
| 1. Render both roles in generation/refinement | Both entry paths delegate to `generate_option_batch` and `build_option_prompts`; Rust `inspiration_prompts_render_both_roles_for_every_step_and_refinement` checks all four steps and both feedback states. `inspiration_formatter_does_not_render_user_values_recursively` checks empty optional fields, unknown placeholders, JSON braces and literal placeholders inside user values. | Proven for prompt construction |
| 2. Remove creative quotas; preserve structure | Reviewed bundled title/description/theme/genre/quick templates and guards; user intent governs commercial style. `inspiration_template_hashes_and_sync_rules_match_new_contents` checks content hashes, current/legacy sync metadata and removed formulas. `validate_options` still enforces schema/count/length/normalized duplicate rules. | Proven for configured behavior |
| 3. Preference continuity | Browser tests assert outgoing feedback, reload, subsequent description/theme/genre requests, genre refinement, and confirmation cache. Task-result recovery and checkpoint-only legacy recovery both assert the next outgoing context. Quick completion asserts outgoing preferences. | Proven for supported client paths |
| 4. Compatibility, bounded history and correction order | Rust legacy request and bounds tests; browser `bounds feedback...`, `keeps later preference corrections...`, old-cache and checkpoint-only recovery tests. Recent options are derived only from same-step AI options; genre accuracy and latest-correction semantics are explicit prompt contracts. | Proven for transport, bounds and instructions |
| 5. Targeted retry and truthful errors | Rust captured-call tests cover invalid JSON -> duplicate options -> valid result, first-attempt success, three-attempt exhaustion, immediate auth propagation, configuration status mapping and temporary-gateway classification. Repair retains the original user prompt and bounded prior output. | Proven for deterministic retry/error behavior |
| 6. Truthful research display | Rust emits `not_requested`/`not_performed`, never fabricates assets. Browser tests cover query-only, old cached assets without explicit use status, `used` without assets, and explicit `used` with assets. Busy-state copy also no longer claims research use. | Proven for candidate-generation display |
| 7. Preserve wizard/manual/retry/recovery/fallback | Browser full-wizard and genre-refinement test reaches confirmation with selected facts; temporary failure tests cover direct retry, recovered retry/manual input, specific manual labels, legacy retry wording and disabling research before retry. Old genre confirmations are not actionable. Stale legacy resume keys are cleared without polling. Rust tests preserve 502/503/504 classification and fallback fields. | Proven for scoped regressions |
| 8. Evaluation rubric and sample set | `evaluation.md` contains eight cases, fixed-provider/model comparison procedure, four scored dimensions and latency/token/call reporting. Real-model results are explicitly not run. | Deliverable exists; no subjective improvement claim |

The Rust prompt-policy assertions and browser mock outputs do not prove that a
real model obeys preferences or produces better prose. Those are intentionally
not reported as measured outcomes. The authorized code/contract repair and the
repeatable evaluation protocol are complete independently of an optional paid
model comparison.

## Additional defects found during the audit

- A completed background result with a temporary-generation error restored
  facts but not the active step/retry request. It now restores both and offers
  retry/manual entry. The two new browser paths would fail on the earlier code.
- `我自己输入简介/主题/类型`, `让AI重新生成`, and the research-disable fallback
  were not all routed as controls. They can no longer become selected story
  facts; disabling research retries the same step with research disabled.
- Disabled historical genre batches still exposed a confirmation button.
  It is now hidden, and the full-wizard test asserts only the active batch
  has a confirmation control after refinement.

## Final verification and limitations

See `implement.md` for exact commands and outcomes. Tests use local,
deterministic HTTP mocks and the actual frontend tracked background-task
client. Rust tests run the compiled test harness after a Windows PDB-linker
workaround. They do not exercise a paid provider, deployed database, or live
research integration. The old real-backend-only resume smoke is not claimed
as run; its stale-key contract has independent offline browser coverage here.

Frontend build/lint, Rust type/format checks, diff whitespace and UTF-8/no-BOM
checks are required in addition to the focused tests. Existing Vite circular
vendor-chunk warning and the standard Windows test-link PDB limit are recorded,
not silently treated as product defects.

No task archiving or journal scripts are run because those scripts auto-commit.
Development completion does not authorize those repository mutations. Unrelated
user files remain outside the change set.
