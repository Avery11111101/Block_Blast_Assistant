# -*- coding: utf-8 -*-
"""
步驟四：操作
- 依給定的「方塊中心（相對視窗）」與「目標中心（相對視窗）」執行滑鼠拖曳
- 使用 dragTo 做完整拖曳（按下→移動→放開），避免 macOS 上 mouseDown+moveTo+mouseUp 不被辨識
- 可先下推方塊到空白區，掃描放大後再慢速拖到目標
"""

import time
import pyautogui


def drag_block(region, from_xy_rel, to_xy_rel, config, duration=None):
    """
    將方塊從 from_xy_rel 拖曳到 to_xy_rel（真實拖曳：先移到方塊上，再 dragTo 到目標）。
    - region: (left, top, width, height) 視窗螢幕座標
    - from_xy_rel, to_xy_rel: 相對視窗的 (x, y)
    - duration: 若給定則覆寫 config 的拖曳時長（例如第二段「慢速移上去」用較大值）
    """
    left, top = region[0], region[1]
    fx = left + from_xy_rel[0]
    fy = top + from_xy_rel[1]
    tx = left + to_xy_rel[0]
    ty = top + to_xy_rel[1]
    if duration is None:
        duration = config.get("DRAG_DURATION", 0.35)
    pause = config.get("CLICK_PAUSE", 0.08)
    hold_before_drag = config.get("HOLD_AFTER_DOWN", 0.12)
    # 先移到方塊上，稍停讓遊戲辨識
    pyautogui.moveTo(fx, fy, duration=0.1)
    time.sleep(hold_before_drag)
    # 用 dragTo 做完整拖曳（左鍵按下 → 移動到目標 → 放開）
    pyautogui.dragTo(tx, ty, duration=duration, button="left")
    time.sleep(pause)


def drag_block_down(region, from_xy_rel, push_down_px, config):
    """
    把方塊往下拖一段後放開，讓方塊落在空白區以便掃描放大後的比例/位置。
    - from_xy_rel: 方塊中心（相對視窗）
    - push_down_px: 往下移動的像素數（相對座標）
    """
    left, top = region[0], region[1]
    fx = left + from_xy_rel[0]
    fy = top + from_xy_rel[1]
    tx = fx
    ty = fy + push_down_px
    duration = config.get("PUSH_DOWN_DURATION", 0.2)
    pause = config.get("CLICK_PAUSE", 0.08)
    hold_before_drag = config.get("HOLD_AFTER_DOWN", 0.12)
    pyautogui.moveTo(fx, fy, duration=0.1)
    time.sleep(hold_before_drag)
    pyautogui.dragTo(tx, ty, duration=duration, button="left")
    time.sleep(pause)


def _search_region_around_cursor(cursor_rel, img, margin):
    """依游標與畫面尺寸建出搜尋區 (sx, sy, sw, sh)。"""
    if hasattr(img, "size"):
        iw, ih = img.size
    else:
        ih, iw = img.shape[0], img.shape[1]
    cx, cy = cursor_rel[0], cursor_rel[1]
    sx = max(0, int(cx) - margin)
    sy = max(0, int(cy) - margin)
    sw = min(iw - sx, 2 * margin)
    sh = min(ih - sy, 2 * margin)
    if sw <= 0 or sh <= 0:
        return None
    return (sx, sy, sw, sh)


def drag_block_hold_push_then_place(region, from_xy_rel, push_down_px, config, capture_region_fn, get_desired_cursor_callback, confirm_before_release_callback=None):
    """
    全程按住，依「正在移動的方塊」做閉迴路控制：下推 → 偵測鎖定 → 反覆偵測方塊位置 → 微調滑鼠對齊目標格 → 確認格子對了再放開。
    - capture_region_fn(region) 回傳目前畫面
    - get_desired_cursor_callback(img, cursor_rel) 回傳讓方塊在目標時滑鼠應在的相對座標
    - confirm_before_release_callback(img) 可選，回傳 True 表示可放開（方塊已對齊目標格）
    """
    from detect_blocks import detect_zoomed_block_in_region

    left, top = region[0], region[1]
    fx = left + from_xy_rel[0]
    fy = top + from_xy_rel[1]
    hold_before_drag = config.get("HOLD_AFTER_DOWN", 0.12)
    margin = config.get("ZOOMED_SEARCH_MARGIN", 80)

    pyautogui.moveTo(fx, fy, duration=0.1)
    time.sleep(hold_before_drag)
    pyautogui.mouseDown(button="left")
    # 下推，不放開
    pyautogui.moveTo(fx, fy + push_down_px, duration=config.get("PUSH_DOWN_DURATION", 0.2))
    time.sleep(config.get("AFTER_PUSH_SLEEP", 0.1))

    # 偵測鎖定（放大方塊）：下推後截圖，在游標附近找方塊；若無則再等一次重試
    img = capture_region_fn(region)
    pos = pyautogui.position()
    cursor_rel = (pos[0] - left, pos[1] - top)
    sr = _search_region_around_cursor(cursor_rel, img, margin)
    zoomed = detect_zoomed_block_in_region(img, sr, config) if sr else None
    if zoomed is None:
        time.sleep(0.1)
        img = capture_region_fn(region)
        pos = pyautogui.position()
        cursor_rel = (pos[0] - left, pos[1] - top)
        sr = _search_region_around_cursor(cursor_rel, img, margin)
        zoomed = detect_zoomed_block_in_region(img, sr, config) if sr else None
        if zoomed is None:
            pass  # 仍進入迴圈，由 get_desired_cursor 用 fallback 處理

    step_duration = config.get("TRACK_STEP_DURATION", 0.10)
    max_steps = config.get("TRACK_MAX_STEPS", 45)
    threshold = config.get("TRACK_STOP_THRESHOLD", 5)

    for _ in range(max_steps):
        img = capture_region_fn(region)
        pos = pyautogui.position()
        cursor_rel = (pos[0] - left, pos[1] - top)
        desired = get_desired_cursor_callback(img, cursor_rel)
        if desired is None:
            break
        dx = desired[0] - cursor_rel[0]
        dy = desired[1] - cursor_rel[1]
        dist = (dx * dx + dy * dy) ** 0.5
        if dist < threshold:
            break
        pyautogui.moveTo(left + desired[0], top + desired[1], duration=step_duration)
        time.sleep(config.get("TRACK_STEP_PAUSE", 0.03))

    # 放開前確認格子對了：若提供 callback 且未對齊，最多再微調 2 次後仍放開
    if confirm_before_release_callback is not None:
        for _ in range(3):
            img = capture_region_fn(region)
            if confirm_before_release_callback(img):
                break
            # 再做一次微調
            pos = pyautogui.position()
            cursor_rel = (pos[0] - left, pos[1] - top)
            desired = get_desired_cursor_callback(img, cursor_rel)
            if desired is not None:
                dx = desired[0] - cursor_rel[0]
                dy = desired[1] - cursor_rel[1]
                if (dx * dx + dy * dy) ** 0.5 >= threshold:
                    pyautogui.moveTo(left + desired[0], top + desired[1], duration=step_duration)
                    time.sleep(config.get("TRACK_STEP_PAUSE", 0.03))

    time.sleep(0.05)
    pyautogui.mouseUp(button="left")
    time.sleep(config.get("CLICK_PAUSE", 0.08))
