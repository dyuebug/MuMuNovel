# Repeated build scenario results

See environment.json, scenarios.jsonl and individual verbose logs for raw evidence.
All builds select the full default feature set; no tests are compiled or run.

| Variant | Scenario | n | Median seconds | Min | Max | Stdev |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| baseline | cold | 3 | 79.380 | 77.790 | 79.819 | 1.068 |
| baseline | warm | 3 | 0.647 | 0.647 | 0.689 | 0.024 |
| baseline | leaf-edit | 3 | 9.344 | 9.159 | 9.768 | 0.312 |
| baseline | shared-contract-edit | 3 | 9.118 | 8.973 | 12.156 | 1.797 |
| optimized | cold | 3 | 73.728 | 73.708 | 78.686 | 2.868 |
| optimized | warm | 3 | 0.513 | 0.493 | 0.675 | 0.100 |
| optimized | leaf-edit | 3 | 9.041 | 9.030 | 11.821 | 1.608 |
| optimized | shared-contract-edit | 3 | 9.387 | 9.296 | 9.888 | 0.319 |

Leaf edit changes the database driver's return expression from a literal to equivalent concat!.
Shared-contract edit changes the public schema-version literal to equivalent concat!.
Both edits change actual Rust tokens without changing runtime values. Only private copies are changed.
A restoration build separates leaf and contract scenarios; its time is not included in summary.
These are target-cold measurements, not cold filesystem/download cache measurements.
Differences include dependency/feature changes and source organization together; they cannot establish individual attribution.

## Interpretation

The full target-cold median changed by -7.12%; ordinary leaf-edit median changed by -3.24%; shared-contract median changed by 2.95%.
The small n=3 sample and observed variance do not establish a general speedup across edit kinds.
Verbose logs show the contract crate Fresh in all three optimized leaf edits.
All three optimized shared-contract edits rebuild both the contract crate and application.
The extracted boundary reduces recurring compilation scope for application-only edits but does not prevent consumers rebuilding after public-contract changes.
All 30 builds exited successfully. restoration-audit.json confirms both source snapshots were restored byte-for-byte.
The baseline snapshot is the pre-refactor source; the optimized snapshot predates subsequent compatibility tests, CI changes, and the production OpenAI SSE byte-decoding fix. Source/lock hashes in environment.json identify the measured snapshot. These medians are not a byte-identical final-tree benchmark.
