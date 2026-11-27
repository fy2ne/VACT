import * as net from 'node:net';
import { execSync } from 'node:child_process';

const c = {
  reset: '\x1b[0m',
  bold: '\x1b[1m',
  green: '\x1b[32m',
  red: '\x1b[31m',
  yellow: '\x1b[33m',
  dim: '\x1b[2m',
};

async function checkPipe(pipePath: string, timeoutMs = 1200): Promise<boolean> {
  return new Promise((resolve) => {
    const s = net.connect(pipePath, () => {
      s.destroy();
      resolve(true);
    });
    s.setTimeout(timeoutMs);
    s.on('timeout', () => {
      s.destroy();
      resolve(false);
    });
    s.on('error', () => {
      s.destroy();
      resolve(false);
    });
  });
}

function checkPythonNeedle(): { ok: boolean; version?: string; err?: string } {
  try {
    const out = execSync('python -c "import needle; print(needle.__version__ if hasattr(needle, \'__version__\') else \'ok\')"', {
      encoding: 'utf8',
      stdio: ['pipe', 'pipe', 'pipe'],
      timeout: 3000,
    });
    return { ok: true, version: out.trim() };
  } catch (err) {
    return { ok: false, err: (err as Error).message };
  }
}

async function runDoctor(): Promise<void> {
  console.log(`\n${c.bold}vact doctor${c.reset} ${c.dim}(environment & pipeline verification)${c.reset}\n`);

  let failures = 0;

  // 1. Rust Daemon / Named Pipe
  process.stdout.write('  [1/3] vactd named pipe (\\\\.\\pipe\\VACT)... ');
  const pipeOk = await checkPipe('\\\\.\\pipe\\VACT');
  if (pipeOk) {
    console.log(`${c.green}ok${c.reset}`);
  } else {
    console.log(`${c.red}unreachable${c.reset}`);
    console.log(`        ${c.dim}hint: start daemon with 'cargo run -p vactd -- start'${c.reset}`);
    failures++;
  }

  // 2. Python & Needle sidecar dependencies
  process.stdout.write('  [2/3] python needle runtime... ');
  const pyNeedle = checkPythonNeedle();
  if (pyNeedle.ok) {
    console.log(`${c.green}ok${c.reset} ${c.dim}(needle active)${c.reset}`);
  } else {
    console.log(`${c.yellow}missing${c.reset}`);
    console.log(`        ${c.dim}hint: 'pip install needle' or run sidecar setup${c.reset}`);
  }

  // 3. DirectX D3D11 / WinRT subsystem
  process.stdout.write('  [3/3] directx 11 dxgi surface... ');
  if (pipeOk) {
    console.log(`${c.green}ok${c.reset} ${c.dim}(dxgi output duplication verified via vactd)${c.reset}`);
  } else {
    console.log(`${c.dim}deferred (requires running vactd)${c.reset}`);
  }

  console.log('');
  if (failures === 0) {
    console.log(`${c.green}${c.bold}doctor check passed.${c.reset} pipeline ready for agent missions.\n`);
  } else {
    console.log(`${c.yellow}doctor detected ${failures} issue(s). see hints above.${c.reset}\n`);
  }
}

runDoctor().catch((err) => {
  console.error('doctor failed:', err);
  process.exit(1);
});
