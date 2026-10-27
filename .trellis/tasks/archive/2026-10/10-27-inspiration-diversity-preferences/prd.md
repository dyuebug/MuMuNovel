# Inspiration diversity and preference continuity

## Goal

Make inspiration options faithful to user intent, meaningfully varied, and natural enough to develop into a story. Reduce repetition without replacing the existing rigid formulas with new fixed formulas.

The user requested analysis and repair planning for similar, mechanical outputs and authorized this Trellis task. Task creation is not implementation approval.

## Status and Baseline

- The user requested completion of the repair and development using the user-intent-first policy. The subsequent explicit request to commit authorizes scoped local commits and normal Trellis closeout; push and deployment remain unauthorized.
- Existing work was checkpointed on `dev` at `b27d2e5a2f05340906df17197b82f0866338aa49`. No push or branch change was performed.
- Existing excluded untracked files must remain untouched.
- This cross-layer task requires reviewed `design.md` and `implement.md` before `task.py start`.

## Confirmed Repository Findings

1. In `backend-rs/src/api/inspiration.rs`, initial generation and refinement append raw system-template content but render the user template. System context placeholders can remain unresolved. This does not mean the user idea is entirely absent from the prompts.
2. Global and step-specific guards overlap with `backend-rs/src/services/system_templates_data.json`. Mandatory hooks, conflict structures, transitions, and platform language constrain different ideas toward similar presentation.
3. `frontend/src/pages/Inspiration.tsx` retains chat messages but does not independently propagate accumulated preferences and exclusions across the wizard. Visible conversation history is not equivalent to model-visible preference continuity.
4. Validation covers structure, lengths, and normalized exact duplicates, not semantic diversity. Retries do not provide sufficiently specific failure reasons.
5. Inspiration research construction produces a query and empty assets without executing an inspiration research call. The frontend can nevertheless claim online research was used. Mocked payload tests do not establish real execution.
6. Preserve temporary upstream-failure fallback and authentication/configuration-error distinctions from task `06-28-inspiration-openai-stream-502`.

These findings establish defects and plausible repetition mechanisms, not measured causal contributions. Current provider/model behavior has not been verified through live generation.

## Requirements

### Proposed Compatible MVP

- Render system and user templates consistently in initial generation and refinement; prefer established formatting behavior over another formatter.
- Keep structured-output and validity rules explicit. Remove redundant creative prescriptions, subject to the default-style decision below.
- Preserve explicit preferences and exclusions across subsequent steps, refinements, cache restoration, and supported background-task recovery. Keep state bounded and compatible with old requests and caches.
- Separate preferences from recently displayed candidates. Not selecting an option must not imply dislike. Later explicit corrections must supersede earlier preferences without silently overriding committed story facts.
- Define variation by step: titles may vary framing of the same story; descriptions may vary meaningful story choices; genres prioritize accuracy. Do not alter a selected premise merely to increase difference.
- Supply concrete validation failures to retries. Distinguish structural repair from creative regeneration and avoid discarding valid candidates unnecessarily.
- Derive displayed research status from actual execution/use evidence, not the presence of a query. Preserve payload compatibility.
- Preserve the current wizard, response shapes, manual entry, retries, and temporary upstream-failure fallback unless a reviewed design explicitly changes them.

### Quality Evaluation

- Cover rendering, preference continuity, compatibility, retries, and truthful status with deterministic regressions.
- Document a small before/after sample set including quiet everyday-life and commercial high-conflict stories, repeated requests, exclusions, and later preference corrections.
- Judge intent fidelity, meaningful within-batch difference, cross-round repetition, naturalness/writeability, and latency/cost. Human judgment is primary; different strings alone do not prove creativity.
- Do not invoke paid/production generation without authorization or promise unmeasured percentage improvements.

## Acceptance Criteria

- [x] Both generation paths capture model prompts in tests and verify supported placeholders receive intended values, including empty optional fields and brace-containing user input.
- [x] Prompt tests verify creative quotas are removed or scoped according to the approved style policy while retaining JSON/schema requirements.
- [x] A preference such as "no conspiracies, no saving the world, ordinary people's daily lives" survives later steps, refinements, and supported cache/background restoration.
- [x] Legacy requests/caches accept absent new fields; bounded history, preference corrections, and separation of preferences from displayed candidates have regression coverage.
- [x] Retry tests cover specific failure feedback, successful validation, and authentication/configuration errors that must not masquerade as creative success.
- [x] Query-only or empty-asset payloads do not claim online research use. Any success display is backed by the execution/use contract agreed in design.
- [x] Targeted regressions preserve manual entry, wizard progression, background recovery, temporary 502/503/504 fallback, and option response compatibility.
- [x] A repeatable quality rubric and sample set exist before declaring subjective improvement. Report real-model results only if actually run with authorization.

## Out of Scope for the Proposed MVP

- Full external inspiration research integration or redesign of the project-generation research pipeline.
- A mandatory new story-direction step or broad UI redesign.
- Vector databases, multi-agent generation, or mandatory multi-call LLM scoring.
- Fixed creative allocations such as six story engines or hard-coded safe/experimental ratios.
- Temperature-only fixes, unrelated cleanup, deployment, push, or additional commits.

## Resolved Product Policy

Explicit user intent governs the default. Platform/commercial high-conflict style is used when requested, not imposed on every idea.

Implementation assumption following the user's request to complete development: use the recommended policy, without a new mandatory UI setting. Users can request commercial style through their idea or feedback. This supports quiet and non-commercial stories, at the cost of fewer obligatory marketing hooks.

## Planning Follow-up

After the style decision, finalize preference boundaries and bounded history behavior in `design.md`, document implementation order and targeted checks in `implement.md`, and obtain review before business-code implementation.

## Notes

- Keep `prd.md` focused on requirements, constraints, and acceptance criteria.
- Lightweight tasks can remain PRD-only.
- For complex tasks, add `design.md` for technical design and `implement.md` for execution planning before `task.py start`.
