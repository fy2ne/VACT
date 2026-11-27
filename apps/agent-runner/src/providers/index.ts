/**
 * Provider Factory
 *
 * VACT agent runner is currently single-backend: the offline Needle Local
 * engine (see providers/needle.ts). The ILLMProvider interface stays so a
 * future fast local backend can drop in without touching the runner.
 */

import type { ILLMProvider } from './base.js';
import { NeedleProvider } from './needle.js';

export type { ILLMProvider, LLMResponse } from './base.js';
export { NeedleProvider } from './needle.js';

export type BackendType = 'needle' | 'local';

export function getProvider(
  backend: BackendType = 'needle',
  _model?: string,
  _apiKey?: string,
  _projectId?: string,
  _location?: string
): ILLMProvider {
  const norm = backend.toLowerCase();

  switch (norm) {
    case 'needle':
    case 'needle-local':
    case 'local':
      // Needle takes no positional args (model is fixed to needle3):
      // endpoint/python selection lives in NEEDLE_SIDECAR_URL / NEEDLE_PYTHON.
      return new NeedleProvider({ baseUrl: process.env['NEEDLE_SIDECAR_URL'] });

    default:
      throw new Error(
        `Invalid backend: "${backend}". VACT agent runner currently supports only 'needle' (offline Needle Local).`
      );
  }
}
