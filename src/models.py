"""核心資料模型定義。"""

from __future__ import annotations

from dataclasses import dataclass, field
from typing import Any


@dataclass(frozen=True)
class Region:
    """螢幕上的矩形區域（像素座標）。"""

    left: int
    top: int
    width: int
    height: int

    def to_mss_dict(self) -> dict[str, int]:
        return {
            "left": int(self.left),
            "top": int(self.top),
            "width": max(1, int(self.width)),
            "height": max(1, int(self.height)),
        }

    def offset(self, dx: int, dy: int) -> Region:
        return Region(
            left=self.left + dx,
            top=self.top + dy,
            width=self.width,
            height=self.height,
        )

    def to_dict(self) -> dict[str, int]:
        return {
            "left": int(self.left),
            "top": int(self.top),
            "width": int(self.width),
            "height": int(self.height),
        }

    @classmethod
    def from_dict(cls, data: dict[str, Any]) -> Region:
        return cls(
            left=int(data["left"]),
            top=int(data["top"]),
            width=int(data["width"]),
            height=int(data["height"]),
        )


@dataclass(frozen=True)
class ColorCalibration:
    """CIE LAB 色彩校準參數（抵抗低畫質與偏色）。"""

    empty_board_lab: tuple[float, float, float] = (20.0, 134.0, 108.0)
    tray_bg_lab: tuple[float, float, float] = (38.0, 135.0, 100.0)
    board_delta_threshold: float = 22.0
    tray_delta_threshold: float = 24.0
    tray_cell_scale: float = 0.48  # 下方預覽方塊單格相對於棋盤單格的縮放比例

    def to_dict(self) -> dict[str, Any]:
        return {
            "empty_board_lab": list(self.empty_board_lab),
            "tray_bg_lab": list(self.tray_bg_lab),
            "board_delta_threshold": float(self.board_delta_threshold),
            "tray_delta_threshold": float(self.tray_delta_threshold),
            "tray_cell_scale": float(self.tray_cell_scale),
        }

    @classmethod
    def from_dict(cls, data: dict[str, Any]) -> ColorCalibration:
        return cls(
            empty_board_lab=tuple(float(x) for x in data["empty_board_lab"]),  # type: ignore[arg-type]
            tray_bg_lab=tuple(float(x) for x in data["tray_bg_lab"]),  # type: ignore[arg-type]
            board_delta_threshold=float(data.get("board_delta_threshold", 22.0)),
            tray_delta_threshold=float(data.get("tray_delta_threshold", 24.0)),
            tray_cell_scale=float(data.get("tray_cell_scale", 0.48)),
        )


@dataclass
class CalibrationProfile:
    """單一遊戲畫面來源的完整校準設定。"""

    board_region: Region
    tray_region: Region
    colors: ColorCalibration = field(default_factory=ColorCalibration)
    window_title: str | None = None
    relative_to_window: bool = False
    detect_hz: float = 5.0

    def to_dict(self) -> dict[str, Any]:
        return {
            "window_title": self.window_title,
            "relative_to_window": self.relative_to_window,
            "detect_hz": float(self.detect_hz),
            "board_region": self.board_region.to_dict(),
            "tray_region": self.tray_region.to_dict(),
            "colors": self.colors.to_dict(),
        }

    @classmethod
    def from_dict(cls, data: dict[str, Any]) -> CalibrationProfile:
        raw_hz = float(data.get("detect_hz", 5.0))
        clamped_hz = max(0.5, min(10.0, raw_hz))
        return cls(
            window_title=data.get("window_title"),
            relative_to_window=bool(data.get("relative_to_window", False)),
            detect_hz=clamped_hz,
            board_region=Region.from_dict(data["board_region"]),
            tray_region=Region.from_dict(data["tray_region"]),
            colors=ColorCalibration.from_dict(data.get("colors", {})),
        )


@dataclass(frozen=True)
class BlockShape:
    """單一待放置方塊的正規化形狀。"""

    name: str
    cells: frozenset[tuple[int, int]]
    confidence: float = 1.0
    slot_index: int = -1

    @property
    def height(self) -> int:
        if not self.cells:
            return 0
        return max(r for r, _ in self.cells) + 1

    @property
    def width(self) -> int:
        if not self.cells:
            return 0
        return max(c for _, c in self.cells) + 1

    @property
    def size(self) -> int:
        return len(self.cells)

    def with_slot(self, slot_index: int, confidence: float | None = None) -> BlockShape:
        return BlockShape(
            name=self.name,
            cells=self.cells,
            confidence=self.confidence if confidence is None else confidence,
            slot_index=slot_index,
        )


@dataclass
class BoardDetection:
    """8×8 棋盤辨識結果。"""

    grid: list[list[bool]]
    confidences: list[list[float]]

    def to_bitboard(self) -> int:
        bits = 0
        for r in range(8):
            for c in range(8):
                if self.grid[r][c]:
                    bits |= 1 << (r * 8 + c)
        return bits

    @classmethod
    def from_bitboard(cls, bits: int) -> BoardDetection:
        grid = [[bool((bits >> (r * 8 + c)) & 1) for c in range(8)] for r in range(8)]
        conf = [[1.0 for _ in range(8)] for _ in range(8)]
        return cls(grid=grid, confidences=conf)


@dataclass(frozen=True)
class PlacementStep:
    """單一步驟的放置指引與消除預覽。"""

    slot_index: int
    shape: BlockShape
    row: int
    col: int
    cleared_rows: tuple[int, ...]
    cleared_cols: tuple[int, ...]
    board_before: int
    board_after: int

    @property
    def lines_cleared(self) -> int:
        return len(self.cleared_rows) + len(self.cleared_cols)

    @property
    def placed_cells(self) -> tuple[tuple[int, int], ...]:
        return tuple((self.row + dr, self.col + dc) for dr, dc in sorted(self.shape.cells))


@dataclass(frozen=True)
class SolutionPlan:
    """完整一輪（最多 3 塊）的最佳放置方案。"""

    steps: tuple[PlacementStep, ...]
    score: float
    total_lines_cleared: int
    combo_steps: int
    is_all_clear: bool
    elapsed_ms: float = 0.0
