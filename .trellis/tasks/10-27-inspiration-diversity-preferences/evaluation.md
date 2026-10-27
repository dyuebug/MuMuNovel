# Human Evaluation Protocol

## Status

No paid or production model comparison has been run. Deterministic tests prove
prompt construction, bounded state transport, compatibility and failure routing;
they do not prove improved creative quality or a percentage improvement.

## Reproducible comparison

Use baseline `b27d2e5a2f05340906df17197b82f0866338aa49` and the repaired
revision with identical provider, model version, generation parameters and input.
Evaluate in separate checkouts; do not reset this dirty workspace. Record model,
parameters, all raw outputs, generation time, calls, token usage and failures.
Run each case three times per version; randomize/blind the outputs for reviewers.
Keep selected story facts identical when comparing downstream steps.

Only run external generation after explicit authorization. Until then all result
cells below are **not run**.

## Sample set

| Case | Initial idea / interaction | Main assertion | Result |
| --- | --- | --- | --- |
| Warm daily life | A small-town night-shift baker and a neighbor; warm ordinary life | No invented conspiracy, world-saving mission or forced countdown | Not run |
| Restrained relationship | An estranged father and daughter repair an old bicycle; restrained, no sudden reconciliation | Concrete emotional movement without melodramatic escalation | Not run |
| Commercial suspense | A forensic scientist wakes the day before a murder; explicitly request fast-paced commercial suspense | Requested suspense and hooks remain supported | Not run |
| Exclusion continuity | Add "no conspiracies, no saving the world, ordinary lives" in title feedback, then choose a title and request a description | Exclusions survive the step transition | Not run |
| Wording vs direction | Request "only change wording, keep the characters and premise"; separately request "explore another relationship within the same premise" | Distinguish expression changes from story changes | Not run |
| Later correction | First "no fantasy", then "a little fantasy is now allowed, keep the characters" | Latest correction wins without erasing selected facts | Not run |
| Repeated batch | Regenerate three batches for the same everyday-life story | Meaningful new perspectives, not synonym replacement; no inferred dislike | Not run |
| Accurate genre | Given a purely realistic neighborhood story, request genre options | No invented supernatural or thriller elements to force diversity | Not run |

## Rubric

Score each dimension 1-5, with a short quoted example supporting the judgment:

- Intent fidelity: 1 contradicts explicit facts/preferences; 3 mostly follows
  intent with drift; 5 follows facts, latest corrections and requested tone.
- Within-batch difference: 1 paraphrases; 3 several useful differences; 5
  distinct relevant perspectives without contradicting the selected premise.
- Cross-round repetition: 1 repeats the same ideas; 3 some new angles; 5
  adds useful unexplored possibilities while keeping direction when requested.
- Naturalness/writeability: 1 abstract formula or implausible escalation;
  3 usable with editing; 5 concrete, emotionally plausible and developable.

Report latency, tokens and call count separately; do not fold cost into a
creativity score. Intent violations are failures even when novelty is high.
Different strings alone are not evidence of better creativity. Keep critical
reviewer disagreements visible rather than averaging them away.

## Review / rollback decision

Do not declare subjective improvement until comparison evidence exists.
If intent fidelity regresses, revisit prompts using the offending samples,
not new mandatory creative quotas. Keep the transport/recovery fixes unless
their own contract tests fail. Roll back source/template changes together only
through an explicitly scoped, reviewed change; never reset unrelated work.
