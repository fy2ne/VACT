/**
 * Unit Tests for the Needle Local provider helpers (pure functions, no sidecar needed)
 */

import { describe, it, expect } from 'vitest';
import {
  sanitizeNeedleQuery,
  isEvidentTargetId,
  isEvidentText,
  stripHistorySection,
  buildNeedleQuery,
  NEEDLE_QUERY_HEADER,
  NeedleProvider,
} from '../providers/needle.js';

describe('sanitizeNeedleQuery', () => {
  it('neutralises frame counters that collide with node IDs', () => {
    const out = sanitizeNeedleQuery('=== DESKTOP STATE (Frame #123) ===\n- [ID: #12] ICON "Search"');
    expect(out).toContain('Frame <seq>');
    expect(out).toContain('[ID: #12]');
    expect(out).not.toContain('123');
  });

  it('removes viewport sizes and pixel geometry', () => {
    const out = sanitizeNeedleQuery(
      'Viewport: 1920x1080\n- [ID: #14] INPUT_FIELD "Name" bounds=[x:340, y:980, w:900, h:50] center=(790,1005)'
    );
    expect(out).toContain('Viewport: <size omitted>');
    expect(out).not.toContain('1920');
    expect(out).not.toContain('bounds=');
    expect(out).not.toContain('center=');
    expect(out).toContain('[ID: #14]');
  });

  it('keeps labels, annotations and affordances intact', () => {
    const out = sanitizeNeedleQuery('- [ID: #21] BUTTON "File Explorer" [TASKBAR APP LAUNCHER] [CLICKABLE]');
    expect(out).toContain('"File Explorer"');
    expect(out).toContain('[TASKBAR APP LAUNCHER]');
    expect(out).toContain('[CLICKABLE]');
  });
});

describe('isEvidentTargetId', () => {
  it('accepts 0 (focused control) and evidenced IDs, rejects the rest', () => {
    const q = '- [ID: #12] ICON "Search"';
    expect(isEvidentTargetId(q, 0)).toBe(true);
    expect(isEvidentTargetId(q, 12)).toBe(true);
    expect(isEvidentTargetId(q, 21)).toBe(false);
    expect(isEvidentTargetId(q, 1920)).toBe(false);
  });
});

describe('isEvidentText', () => {
  it('accepts text evidenced in mission or scene, and numeric payloads', () => {
    const q = 'MISSION: "Open Calculator, calculate 256*64"\n- [ID: #12] ICON "Search"';
    expect(isEvidentText(q, 'Calculator')).toBe(true);
    expect(isEvidentText(q, 'calculator')).toBe(true); // case-insensitive
    expect(isEvidentText(q, 'Search')).toBe(true);
    expect(isEvidentText(q, '16384')).toBe(true); // computed result, not verbatim
    expect(isEvidentText(q, '06:55')).toBe(true); // timestamp
  });

  it('rejects invented words and empty text', () => {
    const q = 'MISSION: "Open Calculator"\n- [ID: #12] ICON "Search"';
    expect(isEvidentText(q, 'Chrome')).toBe(false);
    expect(isEvidentText(q, 'Chrome999')).toBe(false); // digits don't launder invented words
    expect(isEvidentText(q, '')).toBe(false);
    expect(isEvidentText(q, '   ')).toBe(false);
  });

  it('accepts composite payloads whose words are all evidenced', () => {
    const q = 'MISSION: "calculate 256*64, open Notepad and write the result"';
    expect(isEvidentText(q, 'Result: 16384')).toBe(true);
    expect(isEvidentText(q, '256*64')).toBe(true);
  });
});

describe('buildNeedleQuery', () => {
  it('prepends the compact header and keeps mission/scene intact', () => {
    const user = 'MISSION: "Open Calculator"\n- [ID: #12] ICON "Search"';
    const out = buildNeedleQuery(user);
    expect(out.startsWith(NEEDLE_QUERY_HEADER)).toBe(true);
    expect(out).toContain('MISSION: "Open Calculator"');
    expect(out).toContain('[ID: #12]');
    // The shared cloud SYSTEM_PROMPT (~2.5KB of schemas) must never be
    // smuggled in: the header budget stays under 1KB.
    expect(NEEDLE_QUERY_HEADER.length).toBeLessThan(1000);
    expect(out.length).toBeLessThan(user.length + 1000);
  });

  it('sanitizes distractors while building', () => {
    const out = buildNeedleQuery('=== STATE (Frame #7) ===\nViewport: 1920x1080\n- [ID: #12] ICON "Search"');
    expect(out).toContain('Frame <seq>');
    expect(out).toContain('Viewport: <size omitted>');
    expect(out).toContain('[ID: #12]');
  });
});

describe('stripHistorySection', () => {
  const full = [
    'MISSION: "Open Calculator"',
    '=== DESKTOP STATE (Frame <seq>) ===',
    '- [ID: #12] ICON "Search"',
    '=== RECENT ACTION HISTORY ===',
    'Step 1: Waited 600ms for UI settle',
    'Step 2: Waited 600ms for UI settle',
    '',
    'What is your next action to progress the mission? Return JSON.',
  ].join('\n');

  it('replaces the history body but keeps mission, scene and trailing instruction', () => {
    const out = stripHistorySection(full, 4);
    expect(out).toContain('MISSION: "Open Calculator"');
    expect(out).toContain('[ID: #12]');
    expect(out).toContain('What is your next action');
    expect(out).not.toContain('Waited 600ms');
    expect(out).toContain('4 uncertain turns');
  });

  it('passes through queries without a history section', () => {
    const q = 'MISSION: "hi"';
    expect(stripHistorySection(q, 9)).toBe(q);
  });
});

describe('NeedleProvider._mapCall', () => {
  it('resolves click_by_label to matching node ID', () => {
    const provider = new NeedleProvider({ spawnSidecar: false });
    const query = '- [ID: #42] BUTTON "Submit"\n- [ID: #10] BUTTON "Cancel"';
    const mapped = (provider as any)._mapCall('click_by_label', { label: 'Submit' }, query, 'click submit');
    expect(mapped).toEqual({
      action: 'CLICK',
      target_id: 42,
      thought: 'click submit (matched label "submit")',
    });
  });

  it('rejects click_by_label when label is not in query', () => {
    const provider = new NeedleProvider({ spawnSidecar: false });
    const query = '- [ID: #42] BUTTON "Submit"';
    const mapped = (provider as any)._mapCall('click_by_label', { label: 'NonExistent' }, query, undefined);
    expect(mapped).toBeNull();
  });
});
