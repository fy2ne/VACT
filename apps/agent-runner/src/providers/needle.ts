/**
 * Local Needle Provider Adapter
 *
 * Offline tool-calling brain via the Python sidecar (needle_sidecar.py),
 * which holds one warm needle.Needle instance with a fixed 5-tool surface:
 *
 *   click_target  -> CLICK
 *   type_text     -> TYPE
 *   press_key     -> KEY (closed VK enum)
 *   scroll        -> SCROLL
 *   finish        -> FINISH
 *
 * FOCUS, LEARN and SEARCH have no needle tool and degrade to WAIT. Missions
 * built around Parallel SEARCH cannot progress here (the CLI warns upfront).
 *
 * An empty function_calls list is Needle's natural refusal and maps to WAIT.
 * We NEVER auto-FINISH on a refusal. A finish tool call is the only way the
 * mission completes under this backend.
 *
 * Training-free grounding hardening (this is what lets a 121M model aim):
 *  1. Query sanitation: strip `#N` distractors that are not node IDs
 *     (e.g. `Frame #123` -> `Frame <seq>`, viewport sizes, pixel geometry).
 *  2. ID evidence check: a declared target_id must literally appear in the
 *     query text as `[ID: #N]`. Otherwise -> WAIT.
 *  3. Text evidence check: typed text must be evidenced in the query, or be
 *     a numeric payload (computed results, timestamps). Otherwise -> WAIT.
 *  4. Stuck recovery: after 3 straight WAITs the wait-history is dropped
 *     from the outbound query so the turn re-focuses on the live scene.
 *  5. Confidence gate on refusals: empty calls with confidence < threshold
 *     are treated as uncertain and map to WAIT with the reasoning preserved.
 */

import { spawn, type ChildProcess } from 'node:child_process';
import * as fs from 'node:fs';
import * as path from 'node:path';
import { fileURLToPath } from 'node:url';
import type { ILLMProvider, LLMResponse } from './base.js';
import type { AgentActionChoice } from '../types.js';

export interface NeedleFunctionCall {
  name: string;
  arguments?: Record<string, unknown>;
}

export interface NeedleEnvelope {
  type?: string;
  function_calls?: NeedleFunctionCall[];
  reasoning?: string;
  confidence?: number | null;
  suppressed_calls?: NeedleFunctionCall[];
  validation?: {
    ungrounded?: unknown;
    negation?: boolean;
  };
  [key: string]: unknown;
}

export interface NeedleProviderOptions {
  /** Sidecar base URL. Default: http://127.0.0.1:8765 (or NEEDLE_SIDECAR_URL). */
  baseUrl?: string;
  /** Confidence floor for accepting a refusal as a deliberate no-op. Default 0.7. */
  confidenceThreshold?: number;
  /** Max tokens per needle turn. Default 256. */
  maxTokens?: number;
  /** Python executable used to spawn the sidecar. Default: NEEDLE_PYTHON or 'python'. */
  pythonBin?: string;
  /** Auto-spawn the sidecar when it is not reachable. Default true. */
  spawnSidecar?: boolean;
  /** Consecutive WAITs before the message escalates (still WAITs, never auto-finish). Default 6. */
  maxConsecutiveWaits?: number;
}

const VALID_VKS = [13, 27, 9, 32, 8, 46, 38, 40, 37, 39, 116, 122, 91];

/** Parse env millisecond values defensively: garbage in -> safe fallback out. */
function parsePositiveMs(raw: string | undefined, fallback: number): number {
  const n = parseInt(raw ?? '', 10);
  return Number.isFinite(n) && n > 0 ? n : fallback;
}

function resolveBaseUrl(explicit?: string): string {
  return (
    explicit ??
    process.env['NEEDLE_SIDECAR_URL'] ??
    'http://127.0.0.1:8765'
  );
}

function resolvePythonBin(explicit?: string): string {
  if (explicit) return explicit;
  if (process.env['NEEDLE_PYTHON']) return process.env['NEEDLE_PYTHON'];

  const candidates = [
    'C:\\Users\\fy2ne\\Python311\\python.exe',
    'python.exe',
    'py',
    'python3',
  ];
  for (const c of candidates) {
    try {
      if (fs.existsSync(c)) return c;
    } catch {
      // ignore
    }
  }
  return 'python';
}

/**
 * Strip numeric distractors that are not `[ID: #N]` node references.
 * Needle only ever emits node IDs, so pixel geometry is pure
 * hallucination surface for it: frame counters, viewport sizes, and per-node
 * pixel bounds are all removed or neutralised. Labels, annotations, and the
 * wireframe stay untouched.
 */
export function sanitizeNeedleQuery(query: string): string {
  return (
    query
      // Per-node pixel geometry: `bounds=[x:340, y:980, w:900, h:50] center=(790,1005)` -> dropped
      .replace(/\s*bounds=\[[^\]]*\]/g, '')
      .replace(/\s*center=\([^)]*\)/g, '')
      // `Viewport: 1920x1080` -> `Viewport: <size omitted>`
      .replace(/Viewport:\s*\d+\s*(x|by)\s*\d+/gi, 'Viewport: <size omitted>')
      // Any other `WxH` dimension pair -> `W by H`
      .replace(/(\d+)\s*x\s*(\d+)/gi, '$1 by $2')
      // `Frame #123` -> `Frame <seq>` (a scene-graph counter, not a node;
      // the runner already passes explicit history, so the number is useless)
      .replace(/(?<!\[ID: )#(\d+)/g, '$1')
      .replace(/Frame \d+/g, 'Frame <seq>')
  );
}

/**
 * A declared target_id is grounded only if it appears in the (sanitized)
 * query text as `[ID: #N]`. 0 means "the focused control" and is always fine.
 */
export function isEvidentTargetId(query: string, id: number): boolean {
  return id === 0 || query.includes(`[ID: #${id}]`);
}

/**
 * Compact per-turn header for the needle engine. The runner's shared
 * SYSTEM_PROMPT is written for frontier cloud models (~2.5KB of JSON schemas,
 * anti-loop rules, and color catalogs); forwarding it verbatim to a 121M
 * local model wastes most of its context window on instructions it cannot
 * use — the tool schemas already carry the action contract. This header keeps
 * only the operational essentials the schemas don't cover, then the mission
 * + scene + history follow unchanged.
 */
export const NEEDLE_QUERY_HEADER = [
  '[VACT mission protocol — local needle engine]',
  'Read the MISSION and the live scene below. Pick at most one tool per turn.',
  '• To open an app or search on Windows: call press_key(vk=91) to press Windows Key, then type_text with the name (e.g. "chrome"), then press_key(vk=13) to press Enter.',
  '• To click an element: call click_target(target_id) with [ID: #N] from the scene, or click_by_label with its visible name.',
  '• To type into the active field or address bar: call type_text(text="...").',
  '• Call finish only when the user mission is completely finished.',
].join('\n');

/** Assemble the outbound query: compact header + sanitized mission/scene/history. */
export function buildNeedleQuery(userPrompt: string): string {
  return sanitizeNeedleQuery(`${NEEDLE_QUERY_HEADER}\n\n${userPrompt}`);
}

/**
 * Typed text is grounded if it appears anywhere in the query (mission,
 * visible labels/values, or prior history) — or if every word in it is
 * evidenced there. The word-coverage rule covers composite payloads like
 * "Result: 16384" (computed results, counts, timestamps) while still
 * rejecting invented words: "Chrome999" fails because "chrome" has no
 * evidence, even though it carries digits.
 */
export function isEvidentText(query: string, text: string): boolean {
  const t = text.trim().toLowerCase();
  if (!t || t.length > 500) return false;
  const q = query.toLowerCase();
  if (q.includes(t)) return true;
  const words = t.split(/[^a-z]+/).filter((w) => w.length >= 2);
  if (words.length === 0) return /\d/.test(t); // pure numbers/symbols: results, timestamps
  return words.every((w) => q.includes(w));
}

/**
 * When the model is stuck in a WAIT loop, its own prior reasoning and the
 * runner's wait-history become noise that crowds out the current scene.
 * After the threshold, replace just the history body (keeping the mission,
 * the scene, and the trailing instruction) so the turn re-focuses.
 */
export function stripHistorySection(query: string, waits: number): string {
  const marker = '=== RECENT ACTION HISTORY ===';
  const mIdx = query.indexOf(marker);
  if (mIdx === -1) return query;
  const tailMarker = 'What is your next action';
  const tIdx = query.indexOf(tailMarker, mIdx);
  const head = query.slice(0, mIdx + marker.length);
  const tail = tIdx === -1 ? '' : query.slice(tIdx);
  return `${head}\n(history omitted after ${waits} uncertain turns — re-inspect the current scene)\n\n${tail}`;
}

function findSidecarScript(): string {
  // Both src/providers/ (tsx dev) and dist/providers/ (compiled) sit exactly
  // two levels below the agent-runner root, next to needle_sidecar.py.
  const here = path.dirname(fileURLToPath(import.meta.url));
  const candidate = path.resolve(here, '..', '..', 'needle_sidecar.py');
  if (fs.existsSync(candidate)) return candidate;
  throw new Error(
    `needle_sidecar.py not found (looked in ${candidate}). ` +
      `Run the sidecar manually: python needle_sidecar.py`
  );
}

/**
 * Probe the sidecar. Returns the serving process PID when healthy, `null`
 * when unreachable — the PID lets logs show *which* sidecar answers, so a
 * stale orphan can never silently serve a mission unattributed.
 */
async function checkHealth(baseUrl: string, timeoutMs = 1500): Promise<number | null> {
  try {
    const ctrl = new AbortController();
    const t = setTimeout(() => ctrl.abort(), timeoutMs);
    const res = await fetch(`${baseUrl}/health`, { signal: ctrl.signal });
    clearTimeout(t);
    if (!res.ok) return null;
    const data = (await res.json().catch(() => null)) as { pid?: unknown } | null;
    return typeof data?.pid === 'number' ? data.pid : null;
  } catch {
    return null;
  }
}

export class NeedleProvider implements ILLMProvider {
  public readonly name = 'Needle Local';
  public readonly model = 'needle3';

  private readonly _baseUrl: string;
  private readonly _threshold: number;
  private readonly _maxTokens: number;
  private readonly _pythonBin: string;
  private readonly _spawnSidecar: boolean;
  private readonly _maxConsecutiveWaits: number;
  private _child: ChildProcess | null = null;
  private _warm = false;
  private _consecutiveWaits = 0;
  /** Non-WAIT actions returned this run — gates premature finish calls. */
  private _actionCount = 0;

  public constructor(options: NeedleProviderOptions = {}) {
    this._baseUrl = resolveBaseUrl(options.baseUrl);
    this._threshold = options.confidenceThreshold ?? 0.7;
    this._maxTokens = options.maxTokens ?? 64;
    this._pythonBin = resolvePythonBin(options.pythonBin);
    this._spawnSidecar = options.spawnSidecar ?? true;
    this._maxConsecutiveWaits = options.maxConsecutiveWaits ?? 6;
    // Reap a spawned sidecar when this process exits (registered once per instance).
    process.once('exit', () => this._killSidecar());
  }

  private async _ensureSidecar(): Promise<void> {
    if (this._warm) return;
    const existingPid = await checkHealth(this._baseUrl);
    if (existingPid !== null) {
      // A sidecar is already serving (manual start, or a previous run).
      // Adopt it visibly instead of stacking a second process on the port.
      console.log(`   \x1b[92m✓ [Needle] Reusing running sidecar at ${this._baseUrl} (pid ${existingPid})\x1b[0m`);
      this._warm = true;
      return;
    }
    if (!this._spawnSidecar) {
      throw new Error(
        `Needle sidecar is not reachable at ${this._baseUrl}. ` +
          `Start it with: ${this._pythonBin} needle_sidecar.py`
      );
    }

    const script = findSidecarScript();
    console.log(`   \x1b[96m🔌 [Needle] Spawning sidecar: ${this._pythonBin} ${path.basename(script)}...\x1b[0m`);
    // Never orphan a previous child when re-spawning after a mid-run death.
    if (this._child) this._killSidecar();
    // Mutable box (not a bare `let`): the assignment happens inside the
    // 'error' callback, which TS control-flow analysis cannot see — a plain
    // `let x: Error | null` would narrow to `never` in the check below.
    const spawnFailure: { error: Error | null } = { error: null };
    this._child = spawn(this._pythonBin, [script], {
      cwd: path.dirname(script),
      stdio: 'ignore',
      detached: false,
    });
    this._child.once('error', (err) => {
      spawnFailure.error = err as Error;
    });
    if (typeof this._child.unref === 'function') this._child.unref();

    const warmupMs = parsePositiveMs(process.env['NEEDLE_WARMUP_TIMEOUT_MS'], 300000);
    const deadline = Date.now() + warmupMs;
    let announced = false;
    while (Date.now() < deadline) {
      // Fail fast on spawn errors (bad python path, missing module) instead
      // of burning the whole warmup window polling a dead process.
      if (spawnFailure.error) {
        throw new Error(
          `Needle sidecar failed to start (${this._pythonBin} ${script}): ${spawnFailure.error.message}. ` +
            `Set NEEDLE_PYTHON to a Python with cactus-needle installed, or start the sidecar manually.`
        );
      }
      const spawnedPid = await checkHealth(this._baseUrl);
      if (spawnedPid !== null) {
        this._warm = true;
        console.log(`   \x1b[92m✓ [Needle] Sidecar warm at ${this._baseUrl} (pid ${spawnedPid})\x1b[0m`);
        // No warmup probe: the first mission step pays the cold-start cost
        // directly. A blocking probe just stalls the mission on slow machines.
        return;
      }
      if (!announced) {
        console.log(`   \x1b[2m[Needle] Waiting for warmup (first boot loads weights, can take a minute)...\x1b[0m`);
        announced = true;
      }
      await new Promise((r) => setTimeout(r, 2000));
    }
    throw new Error(
      `Needle sidecar did not warm up at ${this._baseUrl} within ${Math.round(warmupMs / 1000)}s. ` +
        `Start it manually: ${this._pythonBin} ${script}`
    );
  }

  private _killSidecar(): void {
    try {
      this._child?.kill();
    } catch {}
    this._child = null;
  }

  private async _complete(query: string): Promise<{ envelope: NeedleEnvelope; latencyMs: number }> {
    // AbortController + setTimeout (same pattern as checkHealth): works on
    // every supported Node without DOM lib types, and NaN-safe via parsePositiveMs.
    const timeoutMs = parsePositiveMs(process.env['NEEDLE_STEP_TIMEOUT_MS'], 120000);
    const ctrl = new AbortController();
    const timer = setTimeout(() => ctrl.abort(), timeoutMs);
    let res: Response;
    try {
      res = await fetch(`${this._baseUrl}/complete`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ query, max_tokens: this._maxTokens }),
        signal: ctrl.signal,
      });
    } finally {
      clearTimeout(timer);
    }
    if (!res.ok) {
      const text = await res.text().catch(() => '');
      throw new Error(`Needle sidecar error (${res.status}): ${text.slice(0, 300)}`);
    }
    const data = (await res.json()) as {
      ok: boolean;
      envelope?: NeedleEnvelope;
      latency_ms?: number;
      error?: string;
    };
    if (!data.ok || !data.envelope) {
      throw new Error(`Needle sidecar error: ${data.error ?? 'empty envelope'}`);
    }
    return { envelope: data.envelope, latencyMs: data.latency_ms ?? 0 };
  }

  public async decideAction(systemPrompt: string, userPrompt: string): Promise<LLMResponse> {
    await this._ensureSidecar();

    // NOTE: systemPrompt (the shared Gemini contract) is intentionally NOT
    // forwarded — see NEEDLE_QUERY_HEADER. The engine's own system prefix
    // stays constant so the instance never needs a rebind.
    void systemPrompt;
    const query = buildNeedleQuery(userPrompt);

    // Stuck recovery: after 3 straight WAITs, send the scene without the
    // accumulated wait-history. Evidence checks below still run against the
    // full query (history can legitimately hold typed results).
    const stuck = this._consecutiveWaits >= 3;
    const outbound = stuck ? stripHistorySection(query, this._consecutiveWaits) : query;
    const historyStripped = outbound !== query;

    let envelope: NeedleEnvelope;
    let latencyMs = 0;
    try {
      const out = await this._complete(outbound);
      envelope = out.envelope;
      latencyMs = out.latencyMs;
    } catch (err) {
      // Sidecar died mid-run: reap it and clear the warm flag so the next
      // step re-spawns cleanly instead of stacking children.
      this._killSidecar();
      this._warm = false;
      throw err;
    }

    const rawText = JSON.stringify(envelope).slice(0, 4000);
    const thought = typeof envelope.reasoning === 'string' && envelope.reasoning.trim()
      ? envelope.reasoning.trim().slice(0, 500)
      : undefined;

    if (process.env['DEBUG'] === '1' || process.env['DEBUG'] === 'true') {
      console.log(
        `\n[DEBUG NEEDLE ${latencyMs}ms conf=${envelope.confidence} q=${outbound.length}ch${historyStripped ? ' history-stripped' : ''}]:`,
        rawText.slice(0, 500)
      );
    }

    const calls = envelope.function_calls ?? [];
    const conf = typeof envelope.confidence === 'number' ? envelope.confidence : null;

    if (calls.length === 0) {
      this._consecutiveWaits += 1;
      const uncertain = conf !== null && conf < this._threshold;
      const suppressed = envelope.suppressed_calls ?? [];
      const suppressedNote =
        suppressed.length > 0
          ? ` Withheld: ${suppressed.map((c) => c.name).join(', ')}.`
          : '';
      const lowConfNote = uncertain
        ? ` Low confidence (${conf}).`
        : ` Confidence ${conf ?? 'n/a'}.`;
      const stuckNote =
        this._consecutiveWaits >= this._maxConsecutiveWaits
          ? ` Stuck after ${this._consecutiveWaits} uncertain turns — still waiting for UI to change.`
          : '';
      return {
        action: {
          action: 'WAIT',
          message: `Needle refusal (no applicable tool).${lowConfNote}${suppressedNote}${stuckNote}`.slice(0, 300),
          thought,
        },
        rawText,
        tokensUsed: 0,
      };
    }

    const first = calls[0];
    const args = (first.arguments ?? {}) as Record<string, unknown>;

    // VACT dispatches one action per step: act on the first call and record
    // the rest in the thought trail so nothing is silently lost.
    let mappedThought = thought;
    const extras = calls.slice(1);
    if (extras.length > 0) {
      const names = extras.map((c) => c.name).join(', ');
      mappedThought = `${thought ?? ''} (+${extras.length} extra call(s) dropped: ${names})`
        .trim()
        .slice(0, 500);
    }

    const mapped = this._mapCall(first.name, args, query, mappedThought);

    if (mapped === null) {
      this._consecutiveWaits += 1;
      return {
        action: {
          action: 'WAIT',
          message: `Needle emitted unusable call "${first.name}" — re-inspecting.`.slice(0, 300),
          thought,
        },
        rawText,
        tokensUsed: 0,
      };
    }

    this._consecutiveWaits = 0;
    this._actionCount += 1;
    return { action: mapped, rawText, tokensUsed: 0 };
  }

  /**
   * Map the first needle call to an AgentActionChoice, or return null when the
   * call cannot be grounded (target IDs must be evidenced in the query text).
   */
  private _mapCall(
    name: string,
    args: Record<string, unknown>,
    query: string,
    thought: string | undefined
  ): AgentActionChoice | null {
    // Strict integer parsing: missing, null, float, "#12"-style strings and
    // NaN all yield null (rejected) instead of silently becoming CLICK 0 or
    // an unintended Enter key. Only genuine integers pass.
    const asInt = (v: unknown): number | null => {
      if (typeof v === 'number' && Number.isInteger(v)) return v;
      if (typeof v === 'string' && /^-?\d+$/.test(v.trim())) {
        const n = parseInt(v.trim(), 10);
        if (Number.isSafeInteger(n)) return n;
      }
      return null;
    };

    switch (name) {
      case 'click_target': {
        // CLICK requires an explicit evidenced node: no defaulting to 0
        // (the system prompt forbids targeting Node #0).
        const id = asInt(args['target_id']);
        if (id === null || !isEvidentTargetId(query, id)) return null;
        return { action: 'CLICK', target_id: id, thought };
      }
      case 'click_by_label': {
        const label = String(args['label'] ?? args['text'] ?? '').trim().toLowerCase();
        if (!label) return null;
        const lines = query.split('\n');
        for (const line of lines) {
          if (line.toLowerCase().includes(label)) {
            const m = line.match(/\[ID:\s*#(\d+)\]/);
            if (m) {
              const id = parseInt(m[1], 10);
              if (Number.isSafeInteger(id) && id > 0) {
                return { action: 'CLICK', target_id: id, thought: `${thought ?? ''} (matched label "${label}")`.trim() };
              }
            }
          }
        }
        return null;
      }
      case 'type_text': {
        // target_id 0 (focused control) is the legitimate default here.
        const id = asInt(args['target_id']) ?? 0;
        if (!isEvidentTargetId(query, id)) return null;
        const text = String(args['text'] ?? '');
        if (!isEvidentText(query, text)) return null;
        return { action: 'TYPE', target_id: id, text, thought };
      }
      case 'press_key': {
        // No Enter default: a missing vk is malformed, not an instruction.
        const vk = asInt(args['vk']);
        if (vk === null || !VALID_VKS.includes(vk)) return null;
        return { action: 'KEY', target_id: 0, vk, thought };
      }
      case 'scroll': {
        const id = asInt(args['target_id']) ?? 0;
        if (!isEvidentTargetId(query, id)) return null;
        return { action: 'SCROLL', target_id: id, delta_y: asInt(args['delta_y']) ?? -120, thought };
      }
      case 'finish': {
        // Anti-finish guard: the 121M model loves to declare victory on step 1
        // without doing anything. Require real progress first — at least 2
        // dispatched actions — otherwise refuse and keep the mission alive.
        if (this._actionCount < 2) {
          return null;
        }
        return {
          action: 'FINISH',
          message: String(args['message'] ?? 'Mission completed (Needle Local)'),
          thought,
        };
      }
      default:
        return null;
    }
  }
}
