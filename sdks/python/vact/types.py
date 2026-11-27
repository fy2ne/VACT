"""
Type definitions for the VACT Python SDK.

Mirrors the VACT/1.0 wire specification (`crates/vact-protocol`):
- exactly 7 node types — unknown wire values raise instead of coercing,
  so protocol violations can never hide as fake nodes;
- bounds as ``[x1, y1, x2, y2]`` absolute screen pixels (NOT x/y/w/h);
- ``Viewport.scale_factor`` and ``SceneGraph.protocol`` / ``timestamp_us``.
"""

from __future__ import annotations

from dataclasses import dataclass, field
from enum import Enum
from typing import Any, Dict, List, Optional, Tuple


class NodeType(str, Enum):
    CONTAINER = "CONTAINER"
    BUTTON = "BUTTON"
    INPUT_FIELD = "INPUT_FIELD"
    TEXT = "TEXT"
    IMAGE = "IMAGE"
    LIST = "LIST"
    ICON = "ICON"

    @classmethod
    def from_wire(cls, value: object) -> "NodeType":
        """Parse a wire ``type`` string; raise on anything outside the spec."""
        try:
            return cls(str(value))
        except ValueError:
            raise ValueError(f"Unknown VACT node type on the wire: {value!r}") from None


@dataclass
class Viewport:
    width: int = 1920
    height: int = 1080
    scale_factor: float = 1.0

    @classmethod
    def from_dict(cls, data: Dict[str, Any]) -> "Viewport":
        return cls(
            width=int(data.get("width", 1920)),
            height=int(data.get("height", 1080)),
            scale_factor=float(data.get("scale_factor", 1.0)),
        )


@dataclass
class SceneNode:
    id: int
    node_type: NodeType
    bounds: List[int]  # [x1, y1, x2, y2] absolute screen pixels
    label: Optional[str] = None
    value: Optional[str] = None
    interactable: Optional[bool] = None
    focused: Optional[bool] = None
    disabled: Optional[bool] = None
    source: Optional[str] = None
    class_name: Optional[str] = None
    phash: Optional[str] = None
    color: Optional[str] = None
    color_hex: Optional[str] = None
    children: List["SceneNode"] = field(default_factory=list)

    @classmethod
    def from_dict(cls, data: Dict[str, Any]) -> "SceneNode":
        raw_bounds = data.get("bounds", [0, 0, 0, 0])
        bounds = [int(v) for v in list(raw_bounds)[:4]]
        while len(bounds) < 4:
            bounds.append(0)
        return cls(
            id=int(data.get("id", 0)),
            node_type=NodeType.from_wire(data.get("type", data.get("node_type"))),
            bounds=bounds,
            label=data.get("label"),
            value=data.get("value"),
            interactable=data.get("interactable"),
            focused=data.get("focused"),
            disabled=data.get("disabled"),
            source=data.get("source"),
            class_name=data.get("class_name"),
            phash=data.get("phash"),
            color=data.get("color"),
            color_hex=data.get("color_hex"),
            children=[cls.from_dict(c) for c in data.get("children", [])],
        )

    def rect(self) -> Tuple[int, int, int, int]:
        """Bounds as an ``(x, y, w, h)`` rect for drawing / mouse math."""
        x1, y1, x2, y2 = self.bounds
        return (x1, y1, max(0, x2 - x1), max(0, y2 - y1))

    def center(self) -> Tuple[int, int]:
        """Centre point ``(cx, cy)`` in absolute screen pixels."""
        x1, y1, x2, y2 = self.bounds
        return ((x1 + x2) // 2, (y1 + y2) // 2)


@dataclass
class SceneGraph:
    protocol: str
    seq: int
    timestamp_us: int
    viewport: Viewport
    root: SceneNode
    active_window: Optional[str] = None

    @classmethod
    def from_dict(cls, data: Dict[str, Any]) -> "SceneGraph":
        return cls(
            protocol=str(data.get("protocol", "VACT/1.0")),
            seq=int(data.get("seq", 0)),
            timestamp_us=int(data.get("timestamp_us", 0)),
            viewport=Viewport.from_dict(data.get("viewport", {})),
            root=SceneNode.from_dict(data.get("root", {"id": 0, "type": "CONTAINER", "bounds": [0, 0, 0, 0]})),
            active_window=data.get("active_window"),
        )


@dataclass
class ActionResult:
    ok: bool
    action: str = ""
    route: str = "DIRECT"  # "DIRECT" | "GHOST" (SCREAMING_SNAKE_CASE on the wire)
    target_id: int = 0
    error: Optional[str] = None
