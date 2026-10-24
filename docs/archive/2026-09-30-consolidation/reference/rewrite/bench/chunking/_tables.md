## Raw measurements

Each row aggregates the repetitions of one arm. `trunc` = fraction of repetitions that ended with a non-`stop` finish reason OR lost a tail marker.

| Model | Arm | Reps | Units | Out/In words | Coverage | Last-Q cov | Trunc | Err recall | False-edit words | Hazard | Tail | Fail modes | Wall s (med) | tok/s |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| Qwen3.8-2B-Q8_0 | prose/single/p1 | 2 | 1 | 1.0 | 1.0 | 1.0 | 2/2 | 0.895 | 0.0 | 0/0 | 2/3 | - | 55.61 | 14.95 |
| Qwen3.8-2B-Q8_0 | prose/seq60/p1 | 2 | 17 | 0.999 | 1.0 | 1.0 | 0/2 | 0.842 | 1.0 | 0/0 | 3/3 | - | 62.59 | 13.45 |
| Qwen3.8-2B-Q8_0 | prose/seq40/p1 | 1 | 28 | 0.999 | 1.0 | 1.0 | 0/1 | 0.895 | 1 | 0/0 | 3/3 | - | 68.64 | 12.4 |
| Qwen3.8-2B-Q8_0 | prose/seq120/p1 | 2 | 9 | 1.0 | 1.0 | 1.0 | 0/2 | 0.895 | 0.0 | 0/0 | 3/3 | - | 57.805 | 14.45 |
| Qwen3.8-2B-Q8_0 | prose/seq250/p1 | 1 | 6 | 1.0 | 1.0 | 1.0 | 0/1 | 0.895 | 0 | 0/0 | 3/3 | - | 55.54 | 15.0 |
| Qwen3.8-2B-Q8_0 | markdown/single/p1 | 1 | 1 | 1.002 | 1.0 | 1.0 | 0/1 | 0.9 | 1 | 0/0 | 3/3 | - | 44.73 | 15.2 |
| Qwen3.8-2B-Q8_0 | markdown/seq120/p1 | 1 | 18 | 1.322 | 0.933 | 1.0 | 0/1 | 0.9 | 1 | 0/0 | 3/3 | - | 69.1 | 13.6 |
| Qwen3.8-2B-Q8_0 | code_urls/single/p1 | 1 | 1 | 0.982 | 0.893 | 1.0 | 0/1 | 0.75 | 0 | 10/17 | 3/3 | - | 43.08 | 15.1 |
| Qwen3.8-2B-Q8_0 | code_urls/seq120/p1 | 1 | 16 | 1.454 | 0.929 | 1.0 | 0/1 | 0.75 | 0 | 16/17 | 3/3 | meta | 73.89 | 13.4 |

## Per-input detail (finish reasons, sentence coverage)

| Model | Input | Arm | Units | Rep | finish_reason(s) | Sentences matched | Tail survived | Truncated | Failure |
|---|---|---|---|---|---|---|---|---|---|
| Qwen3.8-2B-Q8_0 | prose | prose/single/p1 | 1 | 1 | stop | 37/37 | 2/3 | YES | - |
| Qwen3.8-2B-Q8_0 | prose | prose/single/p1 | 1 | 2 | stop | 37/37 | 2/3 | YES | - |
| Qwen3.8-2B-Q8_0 | prose | prose/seq60/p1 | 17 | 1 | stop | 37/37 | 3/3 | no | - |
| Qwen3.8-2B-Q8_0 | prose | prose/seq60/p1 | 17 | 2 | stop | 37/37 | 3/3 | no | - |
| Qwen3.8-2B-Q8_0 | prose | prose/seq40/p1 | 28 | 1 | stop | 37/37 | 3/3 | no | - |
| Qwen3.8-2B-Q8_0 | prose | prose/seq120/p1 | 9 | 1 | stop | 37/37 | 3/3 | no | - |
| Qwen3.8-2B-Q8_0 | prose | prose/seq120/p1 | 9 | 2 | stop | 37/37 | 3/3 | no | - |
| Qwen3.8-2B-Q8_0 | prose | prose/seq250/p1 | 6 | 1 | stop | 37/37 | 3/3 | no | - |
| Qwen3.8-2B-Q8_0 | markdown | markdown/single/p1 | 1 | 1 | stop | 30/30 | 3/3 | no | - |
| Qwen3.8-2B-Q8_0 | markdown | markdown/seq120/p1 | 18 | 1 | stop | 28/30 | 3/3 | no | - |
| Qwen3.8-2B-Q8_0 | code_urls | code_urls/single/p1 | 1 | 1 | stop | 25/28 | 3/3 | no | - |
| Qwen3.8-2B-Q8_0 | code_urls | code_urls/seq120/p1 | 16 | 1 | stop | 26/28 | 3/3 | no | meta |
