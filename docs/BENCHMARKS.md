# VACT Benchmarks

Reproducible measurements taken on a low-power baseline machine (**Intel(R) HD Graphics 4400**, DX11.1, Windows 10/11, release builds).

## How to Run

```powershell
# 1. Protocol, hierarchy, diffing, and binary wire codec (CPU)
cargo run --release -p vact-protocol --example bench_protocol

# 2. Native Direct3D 11 CS 5.0 3-pass perception pipeline (GPU, 1920x1080 x100)
cargo run --release -p vactd -- bench
```

## Measured Results (Intel HD Graphics 4400)

### GPU Perception Pipeline (`vactd bench`)

3-pass HLSL Compute Shader 5.0 pipeline (`pass0_prep.hlsl` → `pass1_edges.hlsl` → `pass2_ccl.hlsl`) at **1920×1080** over 100 iterations (470 extracted `GpuBoxDesc` components):

| Metric | Value | Notes |
|---|---|---|
| Median (p50) | **12.5 ms** | Fits inside the 16.6 ms 60 FPS budget |
| Mean | **50.1 ms** | Skewed by periodic driver/readback stalls |
| p99 | **99.5 ms** | Open optimization target (per-pass GPU timestamps + zero-copy DXGI surface bind) |
| Previous `wgpu` baseline (64×64 passthrough) | **36.45 ms** | Fell back to OpenGL on HD 4400; removed |

### Core Geometry & VACT/2.0 Wire Codec (`bench_protocol`)

| Stage | Workload | Mean | p50 | p99 |
|---|---|---|---|---|
| `vact_core::build_hierarchy` | 500 boxes (O(N log N) sweep) | **304.0 µs** | **283.2 µs** | **743.7 µs** |
| `wire::encode_ipc_binary` (Snapshot) | 300 nodes | **81.1 µs** | **74.1 µs** | — |
| `wire::decode_ipc_binary` (Snapshot) | 300 nodes | **132.8 µs** | **121.8 µs** | — |
| `wire::encode_ipc_binary` (Diff) | 10 mutations | **0.5 µs** | **0.5 µs** | — |
| `wire::decode_ipc_binary` (Diff) | 10 mutations | **1.7 µs** | **1.5 µs** | — |
| `StateTracker::process_frame` (Snapshot + Diff) | 300 nodes, 10 changed | **28.6 ms** | **25.2 ms** | **106.5 ms** |

### Wire Payload Sizes (Binary VACT/2.0 vs JSON)

| Frame Type | JSON | VACT/2.0 Binary (`b"VACT"`) | Reduction |
|---|---|---|---|
| Full Snapshot (300 nodes) | 40,997 B | **22,553 B** | **45.0% smaller** |
| Incremental Diff (10 mutations) | 1,038 B | **288 B** | **72.3% smaller** |
| Uncompressed 1080p BGRA frame | 8,294,400 B | — | **99.996% smaller** (vs 288 B diff) |

## Known Bottlenecks Being Tracked

1. **GPU p99 tail latency (99.5 ms):** Per-frame CPU→GPU upload of the 8.3 MB BGRA buffer and staging readback sync spikes on HD 4400. Binding the `IDXGIOutputDuplication` texture directly as Pass 0 SRV and adding D3D11 timestamp queries is next.
2. **Diff matching on 300+ nodes (25.2 ms p50):** Multi-cue matching in `vact-protocol/src/diff.rs` needs spatial bucketing to drop below 1 ms at 300+ nodes.
