"""校準設定檔 JSON 讀寫工具。"""

from __future__ import annotations

import json
from pathlib import Path

from src.models import CalibrationProfile

DEFAULT_PROFILE_PATH = Path("profiles") / "default.json"


def save_profile(profile: CalibrationProfile, path: Path = DEFAULT_PROFILE_PATH) -> None:
    """儲存校準設定至 JSON 檔案。"""
    path.parent.mkdir(parents=True, exist_ok=True)
    with path.open("w", encoding="utf-8") as fh:
        json.dump(profile.to_dict(), fh, ensure_ascii=False, indent=2)


def load_profile(path: Path = DEFAULT_PROFILE_PATH) -> CalibrationProfile | None:
    """載入校準設定；若檔案不存在或格式損毀則回傳 None。"""
    if not path.exists():
        return None
    try:
        with path.open("r", encoding="utf-8") as fh:
            data = json.load(fh)
        return CalibrationProfile.from_dict(data)
    except Exception:
        return None
