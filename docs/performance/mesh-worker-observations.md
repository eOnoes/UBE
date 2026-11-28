# Mesh worker game-step and process-memory observations

Measured:2026-11-18. Engine implementation baseline:be06ae88a50eb87c9e8d6c8d67a19b5a763bbbdd.

This is a scoped stress measurement of a large collision surface in a small running game. It is not a district-scale graphics benchmark, a complete rendered-frame FPS result, or minimum-PC certification.

Each case runs in its own test process through the ordinary GameHost, real GPU owner and deferred collider replacement. The visible cube and original box collider remain usable while the new loose cooked surface decodes, uploads and prepares. Game callbacks raycast the working box, then the new triangle surface; completion arrives once on the next fixed tick. Prepublication scene documents and before/pending/after visible PNG/RGBA are identical because only collision changes.

Fixed-step times include owner polling, asset uploads, gameplay queries and physics. Screenshots occur outside those intervals. Cooking is reported separately. The publication step and following command-receipt step are separate from waiting. Each case then measures 32 steady steps. The fixed-step loop is unpaced apart from a cooperative 1 ms wait during replacement; its tick count is not a real-time frame-rate measurement. These are synthetic sinusoidal surfaces with quarter-metre cells, a flat supporting floor, one visible cube and no NPC population.

## Observed release results

| Collision triangles | Publication step | Steady step median | Waiting step p95 | Sampled peak private / working set |
| ---: | ---: | ---: | ---: | ---: |
| 32,768 | 0.29 ms | 0.06 ms | 0.16 ms | 388.5 / 216.3 MiB |
| 294,912 | 2.50 ms | 0.48 ms | 0.30 ms | 446.0 / 272.0 MiB |
| 991,232 | 6.89 ms | 1.61 ms | 0.11 ms | 661.9 / 483.5 MiB |

The near-million-triangle case completed replacement in approximately 743 ms of wall time while ordinary game steps continued. This includes resource decoding/upload as well as mesh preparation; it is not native construction time alone. Waiting-step maxima and the receipt step are retained in the JSON receipts.

## Observed debug results

| Collision triangles | Publication step | Steady step median | Sampled peak private / working set |
| ---: | ---: | ---: | ---: |
| 32,768 | 19.71 ms | 5.05 ms | 546.3 / 390.9 MiB |
| 294,912 | 175.56 ms | 43.32 ms | 620.5 / 464.2 MiB |
| 991,232 | 580.43 ms | 144.21 ms | 818.9 / 658.0 MiB |

Debug is unsuitable for frame-rate expectations on the larger meshes. Release and debug both enforce the same query, scene, rendered-image and ownership assertions.

## Memory interpretation and remaining work

Private bytes and working set are sampled from the actual test process every 10 ms, including fixture cooking and GPU/driver startup. They are sampled observations, not exact allocation or scratch peaks. Asset CPU/GPU/queued counters are sampled after fixed steps; a queued payload consumed between samples may not appear in that sampled maximum. The cooked UBEM header, payload hash, render counts and actual triangle-collision record counts were checked independently.

Every case ends with zero live asset, CPU, GPU and outstanding-job counters. Process private memory remains approximately 337–346 MiB afterward across these fresh-process cases; allocator and driver retention is not expected to be zero. A single close does not certify repeated replacement/cancellation churn, aggregate active/staged owners, or native scratch/peak bounds.

The stress assets exceed the project content guidance for typical props/buildings. Existing asset budgets were not raised. Split visible resources and author simpler collision geometry for real game content. A supplemental asset-check invocation lacked the fixture budgets file and therefore returned budget_config rather than asset acceptance; that output is retained and is not claimed as a passing check.

Remaining requirements include repeated large-mesh replacement/cancellation and lifetime faults, partial GPU upload/save-replacement negatives, loose restart/replay, native pending/error display, and eventual district-scale graphics/actor/navigation performance. The 32 GB RAM / 8 GB GPU / Ryzen 5 target remains uncertified.

## Reproduce and evidence

Run the ignored Rust test with `cargo test -p engine_runtime --release --features asset-tools,playtest-headless,resource-churn large_worker_replacement_preserves -- --ignored --nocapture --test-threads=1`. Set `UBE_MESH_WORKER_CELLS` to 128, 384 or 704 to select one size; omit it to run all three. This opens no desktop window or physical audio output. The development probe samples only its own process.

Final acceptance: `artifacts/phase-5/mesh-worker-scale-final-a74c9191ace64fd5abad6753e0e717b3/acceptance.json`.
It records 481 source inputs, two matching test executables, eight successful commands, six cases and 56 hashed evidence files. This was a test-only addition; the previous 36-check production milestone remains separately recorded. Machine identification and raw timing distributions are in the receipt.
