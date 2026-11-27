# 🎬 VACT Agent Runner (`vact-agent`)
### Powered by offline Needle Local (needle3)

[![License: Apache 2.0](https://img.shields.io/badge/License-Apache_2.0-blue.svg?style=flat-square)](https://opensource.org/licenses/Apache-2.0)
[![TypeScript](https://img.shields.io/badge/TypeScript-Strict-blue?style=flat-square)](https://www.typescriptlang.org/)
[![Needle](https://img.shields.io/badge/Needle-Local%20Offline-34C759?style=flat-square)](https://github.com/cactus-compute/needle)

An autonomous AI desktop agent engine powered by **Needle Local** — a fully offline tool-calling engine with zero API quota and zero token cost.

---

## ⚡ Highlights

- **Zero Screenshots & Zero Vision Latency:** Operates on lightweight vector scene DAGs (< 2 KB per frame) directly in model context.
- **Direct GPU Photometric Color Grounding:** Dominant RGB, hex code (`#FF3B30`), and semantic colors (`red`, `blue`, `green`, `orange`, `yellow`) extracted directly from the GPU frame buffer in $<1\,\mu\text{s}$.
- **Interactive CLI Wizard:** Color-coded quota profiles, live model scanner (`[S]`), custom model input (`[C]`), cinema presets — plus a one-click offline Needle backend (`[3]`).
- **Fully Offline:** The local Needle engine with no API key, no rate limits, and no tokens.

---

## 🚀 Quick Setup & Authentication

### 1. Install Dependencies
```bash
cd apps/agent-runner
npm install
```

### 2. Configure Needle Local (Offline, Zero Quota)
No API key. Install the engine once, point the runner at your Python:
```bash
pip install cactus-needle
```
In `.env`:
```env
VACT_BACKEND=needle
NEEDLE_PYTHON=C:\Python311\python.exe
# NEEDLE_SIDECAR_URL=http://127.0.0.1:8765   # only if you run the sidecar yourself on a custom address
# VACT_STEP_DELAY_MS=150                      # inter-step pause (default 150 for needle, 1800 for cloud)
```
(`NEEDLE_PYTHON` must point at a Python with `cactus-needle` installed — run
`where python` to find yours. Plain `python` works if it is already the right
interpreter, not the Windows Store shim. The provider only ever dials
`NEEDLE_SIDECAR_URL`; the sidecar's own `NEEDLE_SIDECAR_HOST`/`PORT` just decide
where it listens, so keep the two in agreement if you change the port.)
Then launch — the TypeScript provider spawns `needle_sidecar.py` automatically
and pre-loads the weights before step 1. Or run the sidecar yourself in a
second terminal (`python needle_sidecar.py`) and the provider will reuse it.

---

## 🎮 Interactive CLI Wizard

Simply run:
```bash
npm run dev
```

The interactive wizard will guide you to:
1. Select AI Backend (`Needle Local [3]` — offline, no key needed).
2. Choose from the full fleet of models (with color-coded RPM/TPM limits), type a custom model (`[C]`), or scan live models (`[S]`). Skipped for Needle (fixed `needle3` engine).
3. Select a preset mission or enter a custom prompt.

---

## 🌵 Needle Local Backend (Offline)

`--backend needle` swaps the cloud brain for a local one without touching the
daemon, the SDK, or the action dispatch. Same perception (`formatSceneForLLM`),
same `AgentActionChoice` contract — only `decideAction()` changes address.

### How it works

```
vact-agent (TS) --POST /complete--> needle_sidecar.py --complete()--> needle3.cact (35 MB, CPU)
     ^                                    |
     +--- AgentActionChoice ---------------+  (CLICK/TYPE/KEY/SCROLL/FINISH/WAIT)
```

- `needle_sidecar.py` holds **one warm** `needle.Needle` instance with a fixed
  5-tool surface (`click_target`, `type_text`, `press_key`, `scroll`, `finish`)
  on `127.0.0.1:8765`. Single-threaded on purpose: the engine allows one
  active instance per process, and history travels explicitly in each query.
- `src/providers/needle.ts` implements `ILLMProvider` (`name='Needle Local'`,
  `tokensUsed: 0`). Empty `function_calls` (Needle's natural refusal) maps to
  `WAIT` — it **never auto-finishes**; only a `finish` tool call ends a mission.
- Inter-step pacing drops from 1800 ms (cloud anti-429) to 150 ms for needle
  (`agent.ts`), overridable with `VACT_STEP_DELAY_MS`.

### Tool mapping (5 tools covering 5 of 9 actions)

| Needle tool | Args | VACT actions |
|---|---|---|
| `click_target` | `target_id: int` (explicit, evidenced — never defaults to 0) | CLICK |
| `type_text` | `text: str` (evidenced or numeric), `target_id: int = 0` | TYPE |
| `press_key` | `vk: Literal[13,27,9,32,8,46,38,40,37,39,116,122,91]` | KEY |
| `scroll` | `delta_y: int = -120` | SCROLL |
| `finish` | `message: str` | FINISH |

`WAIT` = refusal.

### Grounding (no training needed)

Five training-free guardrails keep the 121M model honest:

1. **Query sanitation** (`sanitizeNeedleQuery`) — strips `#N` distractors that
   are not node IDs (`Frame #123` → `Frame <seq>`), drops viewport sizes and
   per-node pixel geometry (`bounds=[...]`, `center=(...)`), keeping only
   `[ID: #N]`, labels, and annotations.
2. **ID evidence check** (`isEvidentTargetId`) — a declared `target_id` must
   literally appear as `[ID: #N]` in the query, otherwise the call is rejected
   to `WAIT`. `0` (focused control) is always allowed.
3. **Text evidence check** (`isEvidentText`) — typed text must appear verbatim
   in the mission/scene/history, or have every word evidenced there (covers
   composite payloads like `Result: 16384`, computed results, and timestamps
   that are never verbatim in the mission). Invented words — even with digits
   attached (`Chrome999`) — are rejected to `WAIT`.
4. **Stuck recovery** (`stripHistorySection`) — after 3 straight `WAIT`s, the
   accumulated wait-history is dropped from the outbound query (evidence checks
   still run against the full text) so the turn re-focuses on the live scene
   instead of the model's own stale reasoning.
5. **Confidence gate + step timeout** — refusals below 0.7 confidence `WAIT`
   with the model's reasoning preserved in the log; `suppressed_calls` surface
   in `--debug`. Every sidecar call carries a 120 s abort timeout
   (`NEEDLE_STEP_TIMEOUT_MS`) so a hung engine can never hang a mission.

### Observed performance (low-end Windows PC, CPU)

- ~5 s/turn warm (`prefill ~110 tps`, `decode ~40 tps`), first turn slower
  (one-time weight load, cached afterwards). No network, no 429s, no tokens.
- Deterministic missions (e.g. preset 4: *Open Calculator, calculate 256\*64*)
  are the right benchmark: compare step latency and completion.

### Attribution

The local engine is **Needle 3 by Cactus Compute** ([repo](https://github.com/cactus-compute/needle),
[weights](https://huggingface.co/Cactus-Compute/needle3)), Apache-2.0. VACT only
*calls* it over localhost — no vendored code. If you redistribute a modified
copy, keep the Apache license, mark your changed files, and retain the Cactus
attribution (see `LICENSE`, §4). Product branding stays **VACT**; credit the
engine as "powered by Needle 3 — Cactus Compute".

### Runbook — you operate the terminals

No automation touches your shell: you run these, in order, and report back
what each prints. Three terminals:

**Terminal 1 — the daemon** (leave it running):
```powershell
cd C:\Users\fy2ne\Music\VACT
cargo run -p vactd -- start
```
Expect: `IPC Server listening on TCP 127.0.0.1:4242` plus frame logs.
Verify it answers (should print nothing on success, fail loudly otherwise):
```powershell
Test-NetConnection -ComputerName 127.0.0.1 -Port 4242
```
Expect: `TcpTestSucceeded : True`.

**Terminal 2 — the sidecar** (leave it running; skip if the provider spawns it):
```powershell
cd C:\Users\fy2ne\Music\VACT\apps\agent-runner
C:\Users\fy2ne\Python311\python.exe -u needle_sidecar.py
```
Expect the banner with `listening on http://127.0.0.1:8765` and the 5 tools.
Keep this window visible: engine tracebacks print here, which is exactly how
a dead turn gets diagnosed.

**Terminal 3 — the mission:**
```powershell
cd C:\Users\fy2ne\Music\VACT\apps\agent-runner
$env:NEEDLE_PYTHON = "C:\Users\fy2ne\Python311\python.exe"
npm.cmd run dev -- --backend needle --max-steps 20 --mission "YOUR MISSION"
```
Expect first: `Reusing running sidecar ... (pid NNNN)` (if Terminal 2 is up)
or `Spawning sidecar ...` + `Sidecar warm ... (pid NNNN)` (if not). The `(pid …)`
tells you *which* process serves — if a stale orphan ever answers, you will see
a PID you don't recognize.

**If a turn fails with `fetch failed`:** the serving sidecar died. Look at
Terminal 2 for the traceback first. To clear wreckage from aborted runs (only
ever kill sidecars, never anything else):
```powershell
Get-CimInstance Win32_Process -Filter "Name LIKE 'python%' AND CommandLine LIKE '%needle_sidecar%'"
```
Confirm every listed process is a sidecar, then stop it from Task Manager (or
`Stop-Process -Id <pid>`), and restart Terminal 2. A second sidecar can no
longer silently share the port — it exits loudly with `Cannot listen`, which
means you reuse the running one instead.

**Hands off the mouse during a mission. <kbd>F12</kbd> freezes all dispatch
instantly.**

---

## 🧪 Testing & Validation

Run the test suite:
```bash
npm test
```

Typecheck:
```bash
npm run typecheck
```

---

## 👥 Authors

- **fy2ne ([@fy2ne](https://github.com/fy2ne))**: Core Architecture, DirectX GPU Compute & Rust Daemon (`<hello@fy2ne.me>`)

## 📄 License

Licensed under the **Apache License 2.0** — see the [`LICENSE`](../../LICENSE) file for details.
