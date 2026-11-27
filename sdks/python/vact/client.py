"""
VACT Python client (Windows named-pipe transport).

Speaks the real VACT/1.0 wire protocol (``crates/vact-protocol/src/ipc.rs``):

- framing: 4-byte little-endian length prefix + JSON body;
- client -> server: ``HANDSHAKE {protocol, capabilities}``,
  ``ACTION {action, target_id, text?, delta_y?, vk?, label?, action_result?}``;
- server -> client: ``HANDSHAKE_ACK {viewport}``, ``SNAPSHOT {...}``,
  ``DIFF {...}``, ``ACTION_RESULT {action, target_id, route, ok, error?}``.

Design notes (read before automating anything real):

- This client is **snapshot-only**: :meth:`get_scene` returns the latest full
  ``SNAPSHOT``. Per-frame ``DIFF`` messages are skipped, so state can lag the
  live desktop between snapshots. For live diff-merged state, use the
  TypeScript SDK (or implement DIFF merge — see ``vact-protocol`` semantics).
- Nothing here ever reports success it did not see: disconnected calls raise
  :class:`ConnectionError`, unanswered actions raise :class:`TimeoutError`,
  and ``ok`` defaults to ``False`` when the daemon omits it.
- Windows-only (the daemon is a Win32 service). ``connect()`` on any other
  platform raises :class:`OSError` immediately instead of pretending.
"""

import json
import struct
import sys
import time
from typing import Any, Dict, List, Optional

from .types import ActionResult, SceneGraph

PROTOCOL = "VACT/1.0"
DEFAULT_PIPE = r"\\.\pipe\VACT"
_CAPABILITIES = ["snapshot", "diff", "action"]
_MAX_FRAME_BYTES = 10 * 1024 * 1024  # mirrors the daemon's recv_msg cap


class VactClient:
    """Synchronous client for the VACT daemon. Use as a context manager."""

    def __init__(self, pipe_name: str = DEFAULT_PIPE, timeout_s: float = 10.0):
        self.pipe_name = pipe_name
        self.timeout_s = timeout_s
        self._pipe = None
        self._graph: Optional[SceneGraph] = None

    # ── lifecycle ──────────────────────────────────────────────────────

    def connect(self) -> "VactClient":
        """Open the pipe, handshake, and wait for the first snapshot."""
        if sys.platform != "win32":
            raise OSError(
                "VACT daemon runs on Windows only; "
                f"connect() is not supported on {sys.platform}."
            )
        try:
            import win32file
        except ImportError as exc:
            raise OSError(
                "pywin32 is required on Windows: pip install pywin32"
            ) from exc

        try:
            self._pipe = win32file.CreateFile(
                self.pipe_name,
                win32file.GENERIC_READ | win32file.GENERIC_WRITE,
                0,
                None,
                win32file.OPEN_EXISTING,
                0,
                None,
            )
        except Exception as exc:
            self._pipe = None
            raise ConnectionError(
                f"Could not open {self.pipe_name}: {exc}. "
                'Is "cargo run -p vactd -- start" running?'
            ) from exc

        deadline = time.monotonic() + self.timeout_s
        self._send({"type": "HANDSHAKE", "protocol": PROTOCOL, "capabilities": list(_CAPABILITIES)})
        ack = self._read_msg(deadline)
        if not isinstance(ack, dict) or ack.get("type") != "HANDSHAKE_ACK":
            self.close()
            raise ConnectionError(f"Bad handshake reply from daemon: {ack!r}")

        # Drain to the first full snapshot (DIFFs need a base to merge into).
        while True:
            if time.monotonic() > deadline:
                self.close()
                raise TimeoutError("Timed out waiting for the first SNAPSHOT from vactd.")
            msg = self._read_msg(deadline)
            if isinstance(msg, dict) and msg.get("type") == "SNAPSHOT":
                self._graph = SceneGraph.from_dict(msg)
                break
        return self

    def is_connected(self) -> bool:
        return self._pipe is not None

    def close(self) -> None:
        """Close the pipe handle (idempotent)."""
        handle, self._pipe = self._pipe, None
        if handle is not None:
            try:
                handle.close()
            except Exception:
                pass

    def __enter__(self) -> "VactClient":
        return self.connect()

    def __exit__(self, *exc_info: Any) -> None:
        self.close()

    # ── perception ─────────────────────────────────────────────────────

    def get_scene(self, timeout_s: float = 2.0) -> SceneGraph:
        """Return the latest full SNAPSHOT seen (snapshot-only semantics).

        Drains everything already queued without blocking, then — only if no
        snapshot has ever been seen — blocks up to ``timeout_s`` for one.
        """
        self._require_connected()
        self._drain_available()
        if self._graph is not None:
            return self._graph
        deadline = time.monotonic() + timeout_s
        while True:
            if time.monotonic() > deadline:
                raise TimeoutError("No SNAPSHOT arrived from vactd in time.")
            msg = self._read_msg(deadline)
            if isinstance(msg, dict) and msg.get("type") == "SNAPSHOT":
                self._graph = SceneGraph.from_dict(msg)
                return self._graph
            # DIFF / ACK / stray results: skipped (see module docstring).

    # ── actions ────────────────────────────────────────────────────────

    def click(self, target_id: int, timeout_s: Optional[float] = None) -> ActionResult:
        """Click a scene node by ID."""
        return self._dispatch("CLICK", target_id, {}, timeout_s)

    def type_text(self, target_id: int, text: str, timeout_s: Optional[float] = None) -> ActionResult:
        """Type text into the focused control (``target_id=0``) or a node."""
        return self._dispatch("TYPE", target_id, {"text": text}, timeout_s)

    def scroll(self, target_id: int, delta_y: int = -120, timeout_s: Optional[float] = None) -> ActionResult:
        """Scroll vertically (negative = up, positive = down, 120 = one notch)."""
        return self._dispatch("SCROLL", target_id, {"delta_y": delta_y}, timeout_s)

    def key(self, target_id: int, vk: int, timeout_s: Optional[float] = None) -> ActionResult:
        """Send a Windows virtual-key press."""
        return self._dispatch("KEY", target_id, {"vk": vk}, timeout_s)

    def focus(self, target_id: int, timeout_s: Optional[float] = None) -> ActionResult:
        """Move keyboard focus to a scene node without clicking."""
        return self._dispatch("FOCUS", target_id, {}, timeout_s)

    def learn(
        self,
        target_id: int,
        label: str,
        action_result: Optional[str] = None,
        timeout_s: Optional[float] = None,
    ) -> ActionResult:
        """Teach a semantic label to the VACT spatial-semantic cache."""
        extra: Dict[str, Any] = {"label": label}
        if action_result is not None:
            extra["action_result"] = action_result
        return self._dispatch("LEARN", target_id, extra, timeout_s)

    def _dispatch(
        self,
        action: str,
        target_id: int,
        extra: Dict[str, Any],
        timeout_s: Optional[float],
    ) -> ActionResult:
        self._require_connected()
        deadline = time.monotonic() + (self.timeout_s if timeout_s is None else timeout_s)
        payload: Dict[str, Any] = {"type": "ACTION", "action": action, "target_id": target_id}
        payload.update(extra)
        self._send(payload)
        while True:
            if time.monotonic() > deadline:
                raise TimeoutError(f"No ACTION_RESULT for {action} #{target_id} in time.")
            msg = self._read_msg(deadline)
            if not isinstance(msg, dict):
                continue
            if msg.get("type") == "SNAPSHOT":
                self._graph = SceneGraph.from_dict(msg)
                continue
            if msg.get("type") != "ACTION_RESULT":
                continue
            return ActionResult(
                ok=bool(msg.get("ok", False)),
                action=str(msg.get("action", action)),
                route=str(msg.get("route", "DIRECT")),
                target_id=int(msg.get("target_id", target_id)),
                error=msg.get("error"),
            )

    # ── transport ──────────────────────────────────────────────────────

    def _require_connected(self) -> None:
        if self._pipe is None:
            raise ConnectionError(
                f"Not connected to {self.pipe_name}. Call connect() first "
                '(or use "with VactClient() as client:").'
            )

    def _send(self, obj: Dict[str, Any]) -> None:
        import win32file

        assert self._pipe is not None
        body = json.dumps(obj).encode("utf-8")
        data = struct.pack("<I", len(body)) + body
        view = memoryview(data)
        while view:
            _rc, n = win32file.WriteFile(self._pipe, view.tobytes())
            if n <= 0:
                raise ConnectionError("Pipe write failed (daemon closed the connection?).")
            view = view[n:]

    def _read_msg(self, deadline: float) -> Any:
        header = self._read_exact(4, deadline)
        (length,) = struct.unpack("<I", header)
        if length == 0 or length > _MAX_FRAME_BYTES:
            raise ConnectionError(f"Bad frame length from daemon: {length}.")
        payload = self._read_exact(length, deadline)
        return json.loads(payload.decode("utf-8"))

    def _read_exact(self, n: int, deadline: float) -> bytes:
        import win32file

        assert self._pipe is not None
        chunks: List[bytes] = []
        remaining = n
        while remaining > 0:
            if time.monotonic() > deadline:
                raise TimeoutError("Timed out reading from vactd.")
            _rc, data = win32file.ReadFile(self._pipe, remaining)
            if not data:
                raise ConnectionError("Daemon closed the pipe mid-frame.")
            chunks.append(data)
            remaining -= len(data)
        return b"".join(chunks)

    def _drain_available(self) -> None:
        """Consume all immediately-queued frames without blocking (best effort)."""
        assert self._pipe is not None
        try:
            import win32pipe
        except ImportError:
            return
        for _ in range(256):  # livelock cap: never spin forever on a hot daemon
            try:
                _data, avail, _left = win32pipe.PeekNamedPipe(self._pipe, 0)
            except Exception:
                return
            if not avail:
                return
            try:
                msg = self._read_msg(time.monotonic() + 5.0)
            except Exception:
                return
            if isinstance(msg, dict) and msg.get("type") == "SNAPSHOT":
                self._graph = SceneGraph.from_dict(msg)
