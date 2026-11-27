/**
 * Common Types for VACT Agent Runner
 */

export interface AgentActionChoice {
  /** The action to execute: CLICK | TYPE | SCROLL | KEY | FOCUS | LEARN | SEARCH | FINISH | WAIT */
  action: 'CLICK' | 'TYPE' | 'SCROLL' | 'KEY' | 'FOCUS' | 'LEARN' | 'SEARCH' | 'FINISH' | 'WAIT';
  /** Target Node ID from the scene graph */
  target_id?: number;
  /** Text payload for TYPE */
  text?: string;
  /** Search query for SEARCH (Parallel Partner API) */
  query?: string;
  /** Scroll delta for SCROLL */
  delta_y?: number;
  /** Virtual key code for KEY */
  vk?: number;
  /** Semantic label for LEARN */
  label?: string;
  /** Action result outcome for LEARN */
  action_result?: string;
  /** Final summary message when action is FINISH */
  message?: string;
  /** Reasoning explanation from LLM */
  thought?: string;
}

const VALID_ACTION_VERBS = [
  'CLICK',
  'TYPE',
  'SCROLL',
  'KEY',
  'FOCUS',
  'LEARN',
  'SEARCH',
  'FINISH',
  'WAIT',
] as const;

/**
 * Runtime guard for provider output: cloud models return free-form JSON, so
 * a missing/garbage `action` must degrade to WAIT instead of flowing into
 * the dispatcher as an unknown verb.
 */
export function isAgentActionChoice(value: unknown): value is AgentActionChoice {
  if (!value || typeof value !== 'object') return false;
  const action = (value as Record<string, unknown>)['action'];
  return (
    typeof action === 'string' &&
    (VALID_ACTION_VERBS as readonly string[]).includes(action)
  );
}

export interface StepTrace {
  step: number;
  thought?: string;
  action: AgentActionChoice;
  durationMs: number;
  nodeInfo?: string;
  route?: 'DIRECT' | 'GHOST';
  success: boolean;
  error?: string;
}

export interface AgentMissionResult {
  mission: string;
  provider: string;
  model: string;
  steps: StepTrace[];
  completed: boolean;
  totalDurationMs: number;
  totalTokensUsed: number;
  finalMessage?: string;
  logPath?: string;
}
