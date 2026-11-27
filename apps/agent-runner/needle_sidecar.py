#!/usr/bin/env python
"""
VACT Needle sidecar.

Tiny single-threaded HTTP server that exposes ONE warm needle.Needle
instance (fixed 5-tool surface) to the TypeScript agent runner on
localhost. Keeping the instance alive across requests means the engine
never re-binds or reloads weights between perception steps.

Protocol:
  GET  /health
       -> {"ok": true, "tools": ["click_target", "..."]}
  POST /complete   {"query": str, "max_tokens": int = 256}
       -> {"ok": true, "envelope": {...}, "latency_ms": float}

Every turn returns the raw needle envelope: function_calls, reasoning,
confidence, suppressed_calls, and (after strict grounding) any argument
paths the model hallucinated. The runner decides, gates on confidence,
and dispatches the action via the VACT daemon - no functions execute
here, so this is necessarily single-turn (complete(), never run()).

The 5 tools are a closed mapping of the 9 AgentActionChoice actions:
    click_target(id)   -> CLICK / FOCUS
    type_text(text,id) -> TYPE
    press_key(vk)      -> KEY
    scroll(delta_y)    -> SCROLL
    finish(message)    -> FINISH
WAIT is the natural refusal: an empty function_calls list.
"""

import json
import os
import sys
import time
from http.server import BaseHTTPRequestHandler, HTTPServer
from typing import Literal

os.environ.setdefault("NEEDLE_TELEMETRY", "0")
os.environ.setdefault("HF_HUB_DISABLE_SYMLINKS_WARNING", "1")

import needle
from needle.agent.tools import Field

HOST = os.environ.get("NEEDLE_SIDECAR_HOST", "127.0.0.1")
PORT = int(os.environ.get("NEEDLE_SIDECAR_PORT", "8765"))

SYSTEM = os.environ.get(
    "NEEDLE_SYSTEM",
    "You are a desktop automation agent acting through the VACT vector scene graph. "
    "Pick at most one tool per turn. A target_id is valid ONLY if it appears in the "
    "scene text exactly as [ID: #N]; any other number (frame counters, viewport sizes, "
    "pixel bounds) is not a clickable node - never emit those as target_id. "
    "Type exactly what you see in the mission.",
)

# Windows virtual key codes the model is allowed to emit (matches prompt.ts).
VK_CODES = [13, 27, 9, 32, 8, 46, 38, 40, 37, 39, 116, 122, 91]


@needle.tool(triggers=["click", "press", "select", "open", "tap", "focus", "launch"])
def click_target(
    target_id: int = Field(
        0,
        description="Scene graph node ID to click, exactly as it appears in the scene text as [ID: #N].",
    ),
) -> dict:
    """Click the UI element with the given node ID."""
    return {"action": "CLICK", "target_id": target_id}


@needle.tool(triggers=["click label", "click name", "choose label", "press button"])
def click_by_label(
    label: str = Field(
        "",
        min_length=1,
        max_length=100,
        description="Exact visible text or application label of the button to click.",
    ),
) -> dict:
    """Click a UI element or application by its visible name or text label."""
    return {"action": "CLICK_LABEL", "label": label}


@needle.tool(triggers=["type", "write", "input", "enter text", "paste", "set text"])
def type_text(
    text: str = Field(
        "",
        min_length=1,
        max_length=200,
        description="Exact text to type into the focused input field.",
    ),
    target_id: int = Field(
        0,
        description="Optional node ID of the target input field; 0 means the currently focused field.",
    ),
) -> dict:
    """Type text into the focused input field (or the given node)."""
    return {"action": "TYPE", "text": text, "target_id": target_id}


@needle.tool(triggers=["press", "key", "send key", "shortcut", "keyboard"])
def press_key(
    vk: Literal[13, 27, 9, 32, 8, 46, 38, 40, 37, 39, 116, 122, 91] = Field(
        13,
        description=(
            "Windows virtual key code: 13 Enter, 91 Windows key, 27 Escape, 9 Tab, "
            "32 Space, 8 Backspace, 46 Delete, 38/40 Up/Down arrow, 37/39 Left/Right "
            "arrow, 116 F5, 122 F11."
        ),
    ),
) -> dict:
    """Press a single Windows virtual key."""
    return {"action": "KEY", "vk": vk}


@needle.tool(triggers=["scroll", "wheel", "page down", "page up"])
def scroll(
    delta_y: int = Field(
        -120,
        ge=-1000,
        le=1000,
        description="Vertical scroll delta in mouse-wheel units; -120 scrolls up, 120 scrolls down.",
    ),
    target_id: int = Field(
        0,
        description="Optional node ID of the scrollable view; 0 means the currently focused window.",
    ),
) -> dict:
    """Scroll vertically within a container or document."""
    return {"action": "SCROLL", "delta_y": delta_y, "target_id": target_id}


@needle.tool(triggers=["done", "complete", "finished"])
def finish(
    message: str = Field(
        "",
        min_length=1,
        max_length=200,
        description="Short summary of what the agent accomplished.",
    ),
) -> dict:
    """Mark the mission as successfully completed."""
    return {"action": "FINISH", "message": message}


TOOLS = [click_target, click_by_label, type_text, press_key, scroll, finish]

_agent = None


def ensure_agent():
    global _agent
    if _agent is None:
        _agent = needle.Needle(tools=TOOLS, system=SYSTEM)
    return _agent


def tool_names():
    return [t.__name__ for t in TOOLS]


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def _send(self, obj, code=200):
        data = json.dumps(obj).encode("utf-8")
        self.send_response(code)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        try:
            self.wfile.write(data)
        except (BrokenPipeError, ConnectionResetError, ConnectionAbortedError):
            # Client went away mid-response (impatient timeouts, aborted runs).
            # Not an engine problem — stay up and serve the next request.
            pass

    def do_GET(self):
        if self.path.startswith("/health"):
            self._send({"ok": True, "tools": tool_names(), "port": PORT, "pid": os.getpid()})
        else:
            self._send({"ok": False, "error": "not found"}, 404)

    def do_POST(self):
        if not self.path.startswith("/complete"):
            return self._send({"ok": False, "error": "not found"}, 404)
        length = int(self.headers.get("Content-Length", "0"))
        try:
            body = json.loads(self.rfile.read(length) or b"{}")
        except (json.JSONDecodeError, ValueError) as exc:
            return self._send({"ok": False, "error": f"bad json: {exc}"}, 400)

        query = str(body.get("query", ""))
        try:
            max_tokens = int(body.get("max_tokens", 256))
        except (TypeError, ValueError):
            max_tokens = 256
        max_tokens = max(32, min(max_tokens, 1024))
        if not query.strip():
            return self._send({"ok": False, "error": "empty query"}, 400)

        agent = ensure_agent()
        t0 = time.perf_counter()
        try:
            envelope = agent.complete(query, max_new_tokens=max_tokens)
        except Exception as exc:
            return self._send(
                {"ok": False, "error": f"needle error: {exc}"},
                500,
            )
        latency_ms = (time.perf_counter() - t0) * 1000.0
        return self._send(
            {"ok": True, "envelope": envelope, "latency_ms": round(latency_ms, 2)}
        )


def main():
    # Loud port conflicts: HTTPServer enables SO_REUSEADDR by default, which
    # lets a second sidecar silently share the port and split traffic with a
    # stale instance. Refuse that — one sidecar per port, always.
    HTTPServer.allow_reuse_address = False
    try:
        server = HTTPServer((HOST, PORT), Handler)
    except OSError as exc:
        print(f"Cannot listen on {HOST}:{PORT} ({exc}).")
        print("Another sidecar is already running there — reuse it instead of starting a second one.")
        print("Find it with: Get-Process python* | Select-Object Id, StartTime")
        sys.exit(1)

    agent = ensure_agent()
    schema = [t.__name__ for t in TOOLS]

    banner = sys.stdout.isatty()
    if banner:
        print("=" * 62)
        print("  VACT Needle sidecar")
        print(f"  listening on http://{HOST}:{PORT}")
        print(f"  tools: {', '.join(schema)}")
        print("=" * 62)
        print("  warming the engine on the first /complete (weights are cached)...")
        print()

    try:
        server.serve_forever()
    except KeyboardInterrupt:
        if banner:
            print("\n  shutting down...")
        server.server_close()


if __name__ == "__main__":
    main()