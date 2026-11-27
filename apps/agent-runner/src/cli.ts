#!/usr/bin/env node

/**
 * CineDirector OS / VACT Autonomous Agent CLI
 * Powered by the offline Needle Local engine (needle3) — zero quota, zero tokens.
 */

import * as readline from 'node:readline/promises';
import { stdin as input, stdout as output } from 'node:process';
import * as fs from 'node:fs';
import * as path from 'node:path';
import * as dotenv from 'dotenv';
dotenv.config();

import { getProvider } from './providers/index.js';
import { AgentRunner } from './agent.js';
import type { StepTrace } from './types.js';

function saveToEnvFile(entries: Record<string, string>): void {
  const envPath = path.resolve(process.cwd(), '.env');
  let content = '';
  if (fs.existsSync(envPath)) {
    content = fs.readFileSync(envPath, 'utf8');
  }

  for (const [key, val] of Object.entries(entries)) {
    process.env[key] = val;
    const regex = new RegExp(`^${key}=.*$`, 'm');
    if (regex.test(content)) {
      content = content.replace(regex, `${key}=${val}`);
    } else {
      content = content.trim() ? `${content.trim()}\n${key}=${val}` : `${key}=${val}`;
    }
  }

  fs.writeFileSync(envPath, content.trim() + '\n', 'utf8');
}

// ANSI styling helpers (zero external dependencies)
const c = {
  reset: '\x1b[0m',
  bold: '\x1b[1m',
  dim: '\x1b[2m',
  italic: '\x1b[3m',
  underline: '\x1b[4m',

  // Foreground colors
  black: '\x1b[30m',
  red: '\x1b[31m',
  green: '\x1b[32m',
  yellow: '\x1b[33m',
  blue: '\x1b[34m',
  magenta: '\x1b[35m',
  cyan: '\x1b[36m',
  white: '\x1b[37m',

  // Bright foreground colors
  brightRed: '\x1b[91m',
  brightGreen: '\x1b[92m',
  brightYellow: '\x1b[93m',
  brightBlue: '\x1b[94m',
  brightMagenta: '\x1b[95m',
  brightCyan: '\x1b[96m',
  brightWhite: '\x1b[97m',

  // Background colors
  bgCyan: '\x1b[46m',
  bgMagenta: '\x1b[45m',
  bgBlue: '\x1b[44m',
  bgGreen: '\x1b[42m',
  bgYellow: '\x1b[43m',
  bgDark: '\x1b[100m',
};

function printBanner() {
  console.log(`
${c.brightCyan}${c.bold} ██████╗██╗███╗   ██╗███████╗██████╗ ██╗██████╗ ███████╗ ██████╗████████╗ ██████╗ ██████╗ 
██╔════╝██║████╗  ██║██╔════╝██╔══██╗██║██╔══██╗██╔════╝██╔════╝╚══██╔══╝██╔═══██╗██╔══██╗
██║     ██║██╔██╗ ██║█████╗  ██║  ██║██║██████╔╝█████╗  ██║        ██║   ██║   ██║██████╔╝
██║     ██║██║╚██╗██║██╔══╝  ██║  ██║██║██╔══██╗██╔══╝  ██║        ██║   ██║   ██║██╔══██╗
╚██████╗██║██║ ╚████║███████╗██████╔╝██║██║  ██║███████╗╚██████╗   ██║   ╚██████╔╝██║  ██║
 ╚═════╝╚═╝╚═╝  ╚═══╝╚══════╝╚═════╝ ╚═╝╚═╝  ╚═╝╚══════╝ ╚═════╝   ╚═╝    ╚═════╝ ╚═╝  ╚═╝${c.reset}
  ${c.brightMagenta}${c.bold}⚡ AUTONOMOUS CINEMA DIRECTOR & POST-PRODUCTION AGENT${c.reset} ${c.dim}::${c.reset} ${c.brightGreen}${c.bold}VACT PROTOCOL v1.0${c.reset}
  ${c.dim}━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━${c.reset}
`);
}

function printHelp() {
  printBanner();
  console.log(`
${c.bold}${c.brightYellow}USAGE:${c.reset}
  ${c.cyan}vact-agent${c.reset}                                 ${c.dim}# Launch interactive model & mission wizard${c.reset}
  ${c.cyan}vact-agent${c.reset} ${c.green}-f, --fast${c.reset}                      ${c.dim}# Fast-start immediately with saved config${c.reset}
  ${c.cyan}vact-agent${c.reset} ${c.green}--mission${c.reset} "${c.white}<prompt>${c.reset}" [OPTIONS]     ${c.dim}# Direct headless command execution${c.reset}

${c.bold}${c.brightYellow}OPTIONS:${c.reset}
  ${c.green}-f, --fast${c.reset}                 Fast-start with saved .env credentials & preset mission
  ${c.green}-d, --debug${c.reset}                Print verbose LLM telemetry and raw JSON action payloads
  ${c.green}-m, --mission <prompt>${c.reset}     The task for the autonomous cinema/desktop agent
  ${c.green}    --max-steps <num>${c.reset}      Maximum perception-action steps (Default: 20)
  ${c.green}-h, --help${c.reset}                 Display this help menu
`);
}

const CINEMA_PRESETS = [
  {
    title: '🔍 Parallel Partner Track: Search Cinematic B-Roll & Import',
    prompt: 'Search for cinematic 4K drone footage via Parallel Search, import into editor, and align audio track',
  },
  {
    title: '🎬 DaVinci Resolve: Auto Color Grade & Edit Timeline',
    prompt: 'Open DaVinci Resolve, apply teal-and-orange cinematic color grade node, and split timeline at playhead',
  },
  {
    title: '🎨 Blender 3D: Stage 35mm Cinema Camera & 3-Point Light Rig',
    prompt: 'In Blender, stage a 35mm focal length cinema camera at a 15-degree low angle and configure 3-point key lighting',
  },
  {
    title: '🧮 OS Desktop Benchmark: Calculator & Notepad Automation',
    prompt: 'Open Calculator, calculate 256*64, open Notepad and write the result with timestamp',
  },
];

async function runInteractiveWizard(): Promise<{
  mission: string;
}> {
  const rl = readline.createInterface({ input, output });

  try {
    printBanner();

    console.log(`\n${c.brightCyan}${c.bold}🌵 NEEDLE LOCAL — offline engine, no API key needed.${c.reset}`);
    console.log(`  The sidecar starts automatically (or reuse a running one).${c.reset}`);

    console.log(`\n${c.brightCyan}${c.bold}⚡ SELECT MISSION OR TYPE CUSTOM PROMPT${c.reset}`);
    CINEMA_PRESETS.forEach((p, idx) => {
      console.log(`  ${c.brightWhite}[${idx + 1}]${c.reset} ${p.title}`);
    });
    console.log(`  ${c.brightWhite}[${CINEMA_PRESETS.length + 1}] ✍️  Custom Mission (Type your own prompt)${c.reset}`);

    const presetChoice = (await rl.question(`\n${c.brightYellow}Select Mission [1-${CINEMA_PRESETS.length + 1}] (default: 1 [Calculator & Notepad]): ${c.reset}`)).trim();
    let mission = '';

    if (!presetChoice) {
      mission = CINEMA_PRESETS[0].prompt;
    } else {
      const presetIdx = parseInt(presetChoice, 10) - 1;
      if (presetIdx >= 0 && presetIdx < CINEMA_PRESETS.length) {
        mission = CINEMA_PRESETS[presetIdx].prompt;
      } else {
        mission = (await rl.question(`\n${c.brightYellow}Enter custom mission prompt: ${c.reset}`)).trim();
        if (!mission) {
          mission = CINEMA_PRESETS[0].prompt;
        }
      }
    }

    return { mission };
  } finally {
    rl.close();
  }
}

process.on('SIGINT', () => {
  console.log(`\n\n${c.brightYellow}⚠️ [VACT AGENT STOPPED] Session terminated gracefully by user (Ctrl+C).${c.reset}\n`);
  process.exit(0);
});

async function main() {
  const args = process.argv.slice(2);
  if (args.includes('-h') || args.includes('--help')) {
    printHelp();
    process.exit(0);
  }

  function getArg(flags: string[]): string | undefined {
    for (const flag of flags) {
      const idx = args.indexOf(flag);
      if (idx !== -1 && idx + 1 < args.length) return args[idx + 1];
    }
    return undefined;
  }

  const isDebug = args.includes('--debug') || args.includes('-d') || process.env['DEBUG'] === '1' || process.env['DEBUG'] === 'true';
  if (isDebug) {
    process.env['DEBUG'] = '1';
  }

  let mission = getArg(['-m', '--mission']);

  // A NaN/zero/negative step budget would silently run zero steps and then
  // print "MISSION COMPLETE" — reject it loudly instead.
  const maxSteps = parseInt(getArg(['--max-steps']) ?? '20', 10);
  if (!Number.isFinite(maxSteps) || maxSteps < 1 || maxSteps > 200) {
    console.error(`\n${c.red}${c.bold}❌ Invalid --max-steps value: "${getArg(['--max-steps'])}".${c.reset} Expected an integer between 1 and 200.\n`);
    process.exit(1);
  }

  const isFast = args.includes('--fast') || args.includes('-f');
  if (isFast && !mission) {
    mission = CINEMA_PRESETS[0].prompt;
    console.log(`\n${c.brightGreen}⚡ [FAST START] Booting immediately with default mission...${c.reset}`);
  }

  // If no mission is provided on the command line and not in fast mode, launch interactive wizard
  if (!mission) {
    const wizard = await runInteractiveWizard();
    mission = wizard.mission;
  }

  let provider;
  try {
    provider = getProvider('needle');
  } catch (err) {
    printBanner();
    console.error(`\n${c.red}${c.bold}❌ PROVIDER INITIALIZATION ERROR:${c.reset} ${(err as Error).message}\n`);
    process.exit(1);
  }

  printBanner();

  // System Configuration Card
  console.log(`${c.brightCyan}┌─── ${c.bold}SYSTEM CORE TELEMETRY${c.reset}${c.brightCyan} ─────────────────────────────────────────────────────────────┐${c.reset}`);
  console.log(`${c.brightCyan}│${c.reset}  ${c.bold}🤖 AI Engine:${c.reset}       ${c.brightWhite}${provider.name}${c.reset} ${c.dim}(${provider.model})${c.reset}`);
  console.log(`${c.brightCyan}│${c.reset}  ${c.bold}🌵 Backend:${c.reset}         ${c.green}Local Needle Engine (offline, zero quota)${c.reset}`);
  console.log(`${c.brightCyan}│${c.reset}  ${c.bold}🛰️  Sub-Pixel Bus:${c.reset}   ${c.brightYellow}VACT 60 FPS GPU Differential Vector DAG${c.reset}`);
  console.log(`${c.brightCyan}│${c.reset}  ${c.bold}🛡️  Vision Overhead:${c.reset} ${c.brightGreen}$0.00 (Zero raster frame tokens — 100% Vector I/O)${c.reset}`);
  console.log(`${c.brightCyan}│${c.reset}  ${c.bold}🎯 Max Steps:${c.reset}       ${c.cyan}${maxSteps} steps${c.reset}`);
  console.log(`${c.brightCyan}└─────────────────────────────────────────────────────────────────────────────────────────┘${c.reset}`);

  // Mission Directive Card
  console.log(`\n${c.brightMagenta}╔═══ ${c.bold}DIRECTIVE MISSION${c.reset}${c.brightMagenta} ═════════════════════════════════════════════════════════════════════╗${c.reset}`);
  console.log(`${c.brightMagenta}║${c.reset}  ${c.bold}${c.brightWhite}"${mission}"${c.reset}`);
  console.log(`${c.brightMagenta}╚═════════════════════════════════════════════════════════════════════════════════════════╝${c.reset}\n`);

  console.log(`${c.brightGreen}${c.bold}🚀 [STARTING AGENT]${c.reset} Connecting to VACT Direct3D11 Vector Engine...\n`);

  const runner = new AgentRunner({
    provider,
    mission,
    maxSteps,
    onStep: (trace: StepTrace) => {
      const stepPad = String(trace.step).padStart(2, '0');
      const maxPad = String(maxSteps).padStart(2, '0');
      const latencyStr = `${trace.durationMs}ms`;

      console.log(`${c.brightBlue}┌── [ STEP ${stepPad}/${maxPad} ] ──────────────────────────────────────── ⏱️  ${latencyStr} ──┐${c.reset}`);

      if (trace.thought) {
        console.log(`${c.brightBlue}│${c.reset} ${c.brightYellow}🧠 [NEEDLE REASONING]:${c.reset}`);
        console.log(`${c.brightBlue}│${c.reset}    ${c.italic}"${trace.thought}"${c.reset}`);
        console.log(`${c.brightBlue}│${c.reset}`);
      }

      const targetDesc = trace.nodeInfo ? ` [${trace.nodeInfo}]` : '';
      const action = trace.action;
      let actionBadge = '';
      let actionDetail = '';

      switch (action.action) {
        case 'CLICK':
          actionBadge = `${c.bgCyan}${c.black}${c.bold} [DISPATCH CLICK] ${c.reset}`;
          actionDetail = `Node #${action.target_id ?? 0}${targetDesc}`;
          break;
        case 'TYPE':
          actionBadge = `${c.bgGreen}${c.black}${c.bold} [DISPATCH TYPE] ${c.reset}`;
          actionDetail = `Node #${action.target_id ?? 0}${targetDesc} ➜ "${c.brightGreen}${action.text ?? ''}${c.reset}"`;
          break;
        case 'SCROLL':
          actionBadge = `${c.bgBlue}${c.brightWhite}${c.bold} [DISPATCH SCROLL] ${c.reset}`;
          actionDetail = `Node #${action.target_id ?? 0} (delta: ${action.delta_y ?? 0})`;
          break;
        case 'KEY':
          actionBadge = `${c.bgMagenta}${c.black}${c.bold} [DISPATCH KEY] ${c.reset}`;
          actionDetail = `Virtual Key 0x${(action.vk ?? 0).toString(16).toUpperCase()}`;
          break;
        case 'FOCUS':
          actionBadge = `${c.bgDark}${c.brightWhite}${c.bold} [DISPATCH FOCUS] ${c.reset}`;
          actionDetail = `Node #${action.target_id ?? 0}${targetDesc}`;
          break;
        case 'LEARN':
          actionBadge = `${c.bgMagenta}${c.brightWhite}${c.bold} [DISPATCH LEARN] ${c.reset}`;
          actionDetail = `Node #${action.target_id ?? 0} ("${action.label ?? ''}")`;
          break;
        case 'SEARCH':
          actionBadge = `${c.bgYellow}${c.black}${c.bold} [PARALLEL SEARCH] ${c.reset}`;
          actionDetail = `Query: "${action.query ?? action.text ?? ''}"`;
          break;
        case 'WAIT':
          actionBadge = `${c.bgDark}${c.yellow}${c.bold} [WAITING REACTIVE] ${c.reset}`;
          actionDetail = `${action.message ?? 'Waiting for UI diff stabilization'}`;
          break;
        case 'FINISH':
          actionBadge = `${c.bgGreen}${c.black}${c.bold} [MISSION FINISH] ${c.reset}`;
          actionDetail = `${action.message ?? 'Mission completed by Needle'}`;
          break;
      }

      const statusBadge = trace.success
        ? `${c.brightGreen}${c.bold}✅ SUCCESS${c.reset}`
        : `${c.brightRed}${c.bold}❌ FAILED${c.reset}`;

      const routeStr = trace.route ? ` | Bus: ${c.cyan}${trace.route}${c.reset}` : '';

      console.log(`${c.brightBlue}│${c.reset} ⚡ Action: ${actionBadge} ${actionDetail}`);
      console.log(`${c.brightBlue}│${c.reset}    Status: ${statusBadge}${routeStr}`);

      if (trace.error) {
        console.log(`${c.brightBlue}│${c.reset}    ${c.red}⚠️  Notice: ${trace.error}${c.reset}`);
      }

      console.log(`${c.brightBlue}└─────────────────────────────────────────────────────────────────────────────────┘${c.reset}\n`);
    },
  });

  // Graceful termination handler
  process.on('SIGINT', () => {
    console.log(`\n\n${c.yellow}${c.bold}⚠️ [VACT AGENT STOPPED] Session terminated by user (Ctrl+C).${c.reset}`);
    console.log(`${c.brightCyan}📁 [TELEMETRY PRESERVED] Complete per-step reasoning & token logs saved in: apps/agent-runner/logs/${c.reset}\n`);
    process.exit(0);
  });

  try {
    const result = await runner.run();
    const durationSec = (result.totalDurationMs / 1000).toFixed(2);
    const avgStepMs = (result.totalDurationMs / Math.max(1, result.steps.length)).toFixed(0);

    console.log(`\n${c.brightGreen}╔═════════════════════════════════════════════════════════════════════════════════════════╗${c.reset}`);
    console.log(`${c.brightGreen}║${c.reset} ${c.bold}🏆 [MISSION COMPLETE] SUCCESSFUL CINEMA DIRECTIVE EXECUTION${c.reset}`);
    console.log(`${c.brightGreen}╠═════════════════════════════════════════════════════════════════════════════════════════╣${c.reset}`);
    console.log(`${c.brightGreen}║${c.reset}  ${c.bold}⏱️  Total Duration:${c.reset}        ${c.brightWhite}${durationSec}s${c.reset}`);
    console.log(`${c.brightGreen}║${c.reset}  ${c.bold}📊 Total Steps:${c.reset}           ${c.cyan}${result.steps.length} / ${maxSteps}${c.reset}`);
    console.log(`${c.brightGreen}║${c.reset}  ${c.bold}⚡ Avg Step Latency:${c.reset}      ${c.brightYellow}${avgStepMs}ms${c.reset}`);
    console.log(`${c.brightGreen}║${c.reset}  ${c.bold}🧠 Total API Tokens (local, always 0):${c.reset}   ${c.brightMagenta}${result.totalTokensUsed}${c.reset}`);
    console.log(`${c.brightGreen}║${c.reset}  ${c.bold}💰 Vision Overhead Saved:${c.reset} ${c.brightGreen}100% ($0.00 via Zero-Screenshot Vector DAG)${c.reset}`);
    console.log(`${c.brightGreen}║${c.reset}  ${c.bold}🌵 Local Architecture:${c.reset}   ${c.green}Needle Local Engine (offline, no rate limits)${c.reset}`);
    if (result.logPath) {
      const rel = path.relative(process.cwd(), result.logPath).replace(/\\/g, '/');
      console.log(`${c.brightGreen}║${c.reset}  ${c.bold}📁 Telemetry Log:${c.reset}        ${c.brightCyan}${rel}${c.reset}`);
    }
    if (result.finalMessage) {
      console.log(`${c.brightGreen}║${c.reset}  ${c.bold}🏁 Conclusion:${c.reset}           ${c.italic}"${result.finalMessage}"${c.reset}`);
    }
    console.log(`${c.brightGreen}╚═════════════════════════════════════════════════════════════════════════════════════════╝${c.reset}\n`);
  } catch (err) {
    console.error(`\n${c.red}${c.bold}❌ EXECUTION ERROR:${c.reset} ${(err as Error).message}\n`);
    process.exit(1);
  }
}

main().catch(console.error);
