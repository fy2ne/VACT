<div align="center">

# 🐍 VACT Python SDK

[![PyPI version](https://img.shields.io/badge/pypi-v0.1.0-blue.svg)](https://pypi.org/project/vact/)
[![Python 3.10+](https://img.shields.io/badge/python-3.10+-brightgreen.svg)](https://python.org)
[![License: Apache-2.0](https://img.shields.io/badge/License-Apache_2.0-blue.svg)](https://opensource.org/licenses/Apache-2.0)
**Sub-Pixel Vector Scene Graphs & Direct3D11 Hardware Action Dispatch for Autonomous AI Agents**

*Built by fy2ne ([@fy2ne](https://github.com/fy2ne)).*

</div>

---

## ⚡ Installation

```bash
pip install vact pywin32
```

(`pywin32` carries the named-pipe transport and only installs on Windows —
the daemon is a Win32 service.)

---

## 🚀 Quickstart: Offline Needle Agent

```python
import json
from vact import VactClient

# 1. Connect to VACT 60 FPS Sub-Pixel Vector Engine
# (raises ConnectionError if the daemon isn't running — never fakes it)
with VactClient() as client:
    scene = client.get_scene()

    print(f"Active Foreground Window: {scene.active_window}")
    print(f"Root Viewport: {scene.viewport.width}x{scene.viewport.height}")

    # 2. Query Needle Local with the Compact Vector AST
    # (point this at your Needle sidecar or any compatible endpoint)
    import urllib.request

    prompt = f"""
    You are an autonomous GUI agent.
    Active Window: {scene.active_window}
    User Mission: Open Notepad and write 'Automated via VACT'

    Return JSON: {{"action": "CLICK" | "TYPE" | "KEY", "target_id": <int>, "text": "<string>"}}
    """

    req = urllib.request.Request(
        "http://127.0.0.1:8765/complete",
        data=json.dumps({"query": prompt}).encode(),
        headers={"Content-Type": "application/json"}
    )
    with urllib.request.urlopen(req) as resp:
        action = json.loads(resp.read())

    # 3. Dispatch Physical Hardware Action (Zero-Vision Overhead)
    # (raises TimeoutError if the daemon never answers — never fakes ok=True)
    if action["action"] == "CLICK":
        result = client.click(action["target_id"])
    elif action["action"] == "TYPE":
        result = client.type_text(action["target_id"], action.get("text", ""))
    else:
        raise ValueError(f"Unsupported action: {action['action']}")

    print(f"✅ Dispatched via VACT 60 FPS Bus! ok={result.ok} route={result.route} error={result.error}")
```

> **Scope note:** this client is snapshot-only — `get_scene()` returns the
> latest full `SNAPSHOT` and skips per-frame `DIFF`s. For live diff-merged
> state, use the TypeScript SDK.

---

## 🏛️ Architecture

```
                                   ┌───────────────────────────┐
                                   │   Your LLM Backend        │
                                   │   (Needle Local, etc.)    │
                                   └─────────────▲─────────────┘
                                                │ Compact Vector AST
                                                │ (<300 tokens / frame)
                                  ┌─────────────▼─────────────┐
                                  │      VACT Python SDK      │
                                  │       `vact-python`       │
                                  └─────────────▲─────────────┘
                                                 │ \\.\pipe\VACT
                                                 │ (Named Pipe / 60 FPS)
┌───────────────────────────────────────────────▼───────────────────────────────────────────────┐
│                                       vactd Rust Daemon                                       │
│  ┌──────────────────────┐   ┌─────────────────────────────┐   ┌────────────────────────────┐  │
 │  │ D3D11 GPU Bilateral  │ ➜ │  CCL Vectorizer (CPU)       │ ➜ │ Hardware Action Dispatcher │  │
│  │ (0.8ms Shader Pass)  │   │  (Incremental Delta DAG)    │   │ (SendInput Sub-Pixel Synced│  │
│  └──────────────────────┘   └─────────────────────────────┘   └────────────────────────────┘  │
└───────────────────────────────────────────────────────────────────────────────────────────────┘
```

---

## 📜 License

Licensed under the **Apache License 2.0**.
Copyright © 2026 **fy2ne ([@fy2ne](https://github.com/fy2ne))**.
