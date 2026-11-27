/**
 * Unit Tests for AgentRunner & Provider Factory
 */

import { describe, it, expect } from 'vitest';
import { formatSceneForLLM, formatSceneForNeedle, buildUserPrompt } from '../prompt.js';
import { getProvider } from '../providers/index.js';
import type { SceneGraph } from 'vact-sdk';

const mockSceneGraph: SceneGraph = {
  protocol: 'VACT/1.0',
  seq: 1042,
  timestamp_us: 1000000,
  active_window: 'Blender 4.2',
  viewport: { width: 1920, height: 1080, scale_factor: 1.0 },
  root: {
    id: 1,
    type: 'CONTAINER',
    bounds: [0, 0, 1920, 1080],
    children: [
      {
        id: 14,
        type: 'INPUT_FIELD',
        bounds: [340, 980, 1240, 1030],
        label: 'Camera Focal Length',
        value: '50mm',
        interactable: true,
        focused: true,
      },
      {
        id: 18,
        type: 'BUTTON',
        bounds: [1600, 980, 1680, 1030],
        label: 'Render Frame',
        interactable: true,
        disabled: false,
      },
    ],
  },
};

describe('Prompt & Scene Serialization', () => {
  it('formats scene graph into compact text representation', () => {
    const formatted = formatSceneForLLM(mockSceneGraph);
    expect(formatted).toContain('Active Foreground Window: "Blender 4.2"');
    expect(formatted).toContain('[ID: #14] INPUT_FIELD "Camera Focal Length"');
    expect(formatted).toContain('[ID: #18] BUTTON "Render Frame"');
    expect(formatted).toContain('[FOCUSED]');
  });

  it('needle scene formatter is compact and keeps only actionable nodes', () => {
    // 40 nodes: 20 interactive + 20 inert containers. Needle must show a
    // small subset (capped, no geometry) — the full scene is 40-75KB on a
    // real desktop and blows the 121M model's context.
    const children = Array.from({ length: 40 }, (_, i) => ({
      id: i + 1,
      type: i < 20 ? 'BUTTON' : 'CONTAINER',
      bounds: [10 + i * 20, 100, 30 + i * 20, 130] as [number, number, number, number],
      label: i < 20 ? `Btn ${i}` : undefined,
      interactable: i < 20 ? true : undefined,
    }));
    const graph: SceneGraph = {
      protocol: 'VACT/1.0',
      seq: 7,
      timestamp_us: 1000,
      active_window: 'Discord',
      viewport: { width: 1920, height: 1080, scale_factor: 1.0 },
      root: { id: 0, type: 'CONTAINER', bounds: [0, 0, 1920, 1080], children },
    };

    const full = formatSceneForLLM(graph);
    const needle = formatSceneForNeedle(graph);

    expect(needle.length).toBeLessThan(2048);
    expect(needle.length).toBeLessThan(full.length);
    expect(needle).toContain('[ID: #1] BUTTON "Btn 0"');
    expect(needle).not.toContain('CONTAINER');
    expect(needle).not.toContain('bounds=');
    // buildUserPrompt accepts the needle formatter
    const prompt = buildUserPrompt('m', graph, [], undefined, formatSceneForNeedle);
    expect(prompt).toContain('INTERACTIVE CONTROLS');
  });

  it('correctly formats bounds as [x1, y1, w, h] and annotates taskbar apps', () => {
    const taskbarScene: SceneGraph = {
      protocol: 'VACT/1.0',
      seq: 200,
      timestamp_us: 2000000,
      active_window: 'Desktop',
      viewport: { width: 1920, height: 1080, scale_factor: 1.0 },
      root: {
        id: 1,
        type: 'CONTAINER',
        bounds: [0, 0, 1920, 1080],
        children: [
          {
            id: 2,
            type: 'ICON',
            bounds: [100, 1040, 140, 1076],
            label: 'DaVinci Resolve',
            interactable: true,
          },
          {
            id: 3,
            type: 'ICON',
            bounds: [50, 1040, 90, 1076],
            label: 'Search',
            interactable: true,
          },
        ],
      },
    };

    const formatted = formatSceneForLLM(taskbarScene);
    // Bounds should be w: 40 (140 - 100), h: 36 (1076 - 1040)
    expect(formatted).toContain('bounds=[x:100, y:1040, w:40, h:36]');
    expect(formatted).toContain('[TASKBAR APP LAUNCHER: DaVinci Resolve - CLICK TO OPEN/FOCUS]');
    expect(formatted).toContain('[TASKBAR SEARCH ICON - CLICK TO SEARCH]');
  });

  it('builds complete user prompt with history and retrieved assets', () => {
    const prompt = buildUserPrompt(
      'Search drone footage and import',
      mockSceneGraph,
      ['Step 1: Found assets'],
      ['[Asset 1] 4K drone footage']
    );
    expect(prompt).toContain('MISSION: "Search drone footage and import"');
    expect(prompt).toContain('📦 RETRIEVED ASSET INVENTORY');
    expect(prompt).toContain('[Asset 1] 4K drone footage');
    expect(prompt).toContain('Step 1: Found assets');
  });
});

describe('Provider Factory', () => {
  it('instantiates the offline Needle Local backend without credentials', () => {
    const p = getProvider('needle');
    expect(p.name).toBe('Needle Local');
    expect(p.model).toBe('needle3');
    const alias = getProvider('local');
    expect(alias.name).toBe('Needle Local');
  });
});
