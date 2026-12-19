# -*- coding: utf-8 -*-
"""macOS 視窗取得：以最前視窗或選取視窗取得邊界，供擷圖與自動校準使用。"""

import subprocess
import sys


def _run_applescript(script):
    try:
        out = subprocess.run(
            ["osascript", "-e", script],
            capture_output=True,
            text=True,
            timeout=5,
        )
        if out.returncode != 0:
            return None, (out.stderr or out.stdout or "").strip()
        return (out.stdout or "").strip(), None
    except Exception as e:
        return None, str(e)


def get_frontmost_window_bounds():
    """
    取得目前最前（focus）視窗的邊界。
    回傳 (left, top, width, height) 或 None；另回傳視窗名稱供顯示。
    macOS 座標：螢幕左上為原點，y 向下為正。
    """
    # System Events: position 與 size 為 {x,y} 與 {width, height}，左上角座標
    script = '''
    tell application "System Events"
        set frontApp to first process whose frontmost is true
        set appName to name of frontApp
        try
            set w to front window of frontApp
            set pos to position of w
            set siz to size of w
            set x to item 1 of pos
            set y to item 2 of pos
            set wd to item 1 of siz
            set ht to item 2 of siz
            return appName & "|" & x & "|" & y & "|" & wd & "|" & ht
        on error
            return "NO_WINDOW"
        end try
    end tell
    '''
    result, err = _run_applescript(script)
    if result is None or result == "NO_WINDOW" or not result.strip():
        return None, None, err
    parts = result.split("|")
    if len(parts) != 5:
        return None, None, "無法解析視窗邊界: " + result
    try:
        name = parts[0]
        x = int(round(float(parts[1])))
        y = int(round(float(parts[2])))
        w = int(round(float(parts[3])))
        h = int(round(float(parts[4])))
    except ValueError:
        return None, None, "座標非數字: " + result
    if w <= 0 or h <= 0:
        return None, None, "視窗寬高無效"
    return (x, y, w, h), name, None


def list_visible_windows():
    """
    列出可見視窗（名稱與邊界），供使用者選擇。
    回傳 [(app_name, window_name, (x,y,w,h)), ...] 或 None。
    """
    script = '''
    tell application "System Events"
        set out to ""
        set procs to (processes whose background only is false)
        repeat with p in procs
            try
                set wins to (windows of p whose visible is true)
                repeat with w in wins
                    try
                        set pos to position of w
                        set siz to size of w
                        set appName to name of p
                        set winName to name of w
                        set x to item 1 of pos
                        set y to item 2 of pos
                        set wd to item 1 of siz
                        set ht to item 2 of siz
                        if wd > 50 and ht > 50 then
                            set out to out & appName & "||" & winName & "||" & x & "||" & y & "||" & wd & "||" & ht & "\\n"
                        end if
                    end try
                end repeat
            end try
        end repeat
        return out
    end tell
    '''
    result, err = _run_applescript(script)
    if result is None:
        return None, err
    lines = [ln.strip() for ln in (result or "").strip().split("\n") if "||" in ln]
    out = []
    for ln in lines:
        parts = ln.split("||")
        if len(parts) >= 6:
            try:
                x, y = int(round(float(parts[2]))), int(round(float(parts[3])))
                w, h = int(round(float(parts[4]))), int(round(float(parts[5])))
                if w > 50 and h > 50:
                    out.append((parts[0], parts[1], (x, y, w, h)))
            except ValueError:
                pass
    return out, None


if __name__ == "__main__":
    # 測試：列印最前視窗
    bounds, name, err = get_frontmost_window_bounds()
    if err:
        print("錯誤:", err, file=sys.stderr)
    elif bounds:
        print("最前視窗:", name)
        print("邊界 (left, top, width, height):", bounds)
    else:
        print("無法取得最前視窗")
