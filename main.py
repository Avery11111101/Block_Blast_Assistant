# -*- coding: utf-8 -*-
"""
主程式：依序執行
- 若尚未校準：截圖前倒數 3 秒 → 拖曳框選棋盤與方塊區 → 儲存後進入主迴圈或學習模式
- 若已校準：單步取樣棋盤色 → 偵測方塊、計算放置、執行滑鼠拖曳（或 --learn 學習模式）
- 使用 --recalibrate 強制重新拖曳框選校準
- 使用 --learn 或 --learning 進入學習模式：只提示放置位置，手動放置後記錄釋放點偏移並寫入 config
"""

import sys
import time
import numpy as np
import pyautogui

from util import (
    load_config, capture_region, get_capture_scale,
    write_regions_to_config, write_colors_to_config, save_vision_check,
    reset_regions_in_config, write_release_offset_to_config,
)
from detect_board import (
    run_detect_board, detect_grid_by_color, detect_grid_by_lines,
    get_block_region_from_grid,
)
from detect_blocks import run_detect_blocks, detect_zoomed_block_in_region
from placement import (
    run_placement, plan_all_placements,
    get_drop_target_xy, get_drop_release_xy,
)
from operate import drag_block, drag_block_hold_push_then_place
from calibrate_drag import run_drag_calibrate
from preview_ui import create_preview_window, update_preview, close_preview

COUNTDOWN = 3


def _sample_pixel(arr, mx, my, radius=3):
    """取樣 (mx, my) 周圍像素的平均 RGB，回傳 tuple 或 None。"""
    y1, y2 = max(0, my - radius), min(arr.shape[0], my + radius + 1)
    x1, x2 = max(0, mx - radius), min(arr.shape[1], mx + radius + 1)
    if y2 <= y1 or x2 <= x1:
        return None
    avg = arr[y1:y2, x1:x2].reshape(-1, 3).mean(axis=0)
    return tuple(int(v) for v in avg)


def calibrate(config):
    """
    三步驟校準：
      步驟 1 — 游標放在遊戲的「淺色背景」上 → 取樣背景色
      步驟 2 — 游標放在棋盤的「深色空格」上 → 取樣棋盤色
      步驟 3 — 沿棋盤最左上角格子邊緣繞一圈 → 校準格子大小與位置
    自動偵測遊戲區域與網格，寫入 config.py。
    回傳 (game_region, updated_config) 或 (None, None)。
    """
    import pyautogui
    import numpy as np

    screen_w, screen_h = pyautogui.size()
    full_region = (0, 0, screen_w, screen_h)

    # ================================================================
    # 步驟 1：取樣背景色
    # ================================================================
    print("【步驟 1/3】請將游標放在遊戲的「淺色背景」上")
    print("           （棋盤外面、方塊外面的淺藍色區域）")
    for s in range(COUNTDOWN, 0, -1):
        print(s, end=" ... ", flush=True)
        time.sleep(1)
    print("取樣！")

    bg_xy = pyautogui.position()
    img = capture_region(full_region)
    arr = np.array(img)
    if arr.ndim == 3 and arr.shape[2] == 4:
        arr = arr[:, :, :3]

    bg_color = _sample_pixel(arr, bg_xy[0], bg_xy[1])
    if bg_color is None:
        print("取樣失敗：游標位置無效。")
        return None, None
    print(f"  背景色: RGB{bg_color}")

    # ================================================================
    # 步驟 2：取樣棋盤空格色
    # ================================================================
    print("\n【步驟 2/3】請將游標放在棋盤裡面的「深色空格」上")
    print("           （8x8 格子裡面深色的部分，不是外面的淺色邊框）")
    for s in range(COUNTDOWN, 0, -1):
        print(s, end=" ... ", flush=True)
        time.sleep(1)
    print("取樣！")

    board_xy = pyautogui.position()
    img2 = capture_region(full_region)
    arr2 = np.array(img2)
    if arr2.ndim == 3 and arr2.shape[2] == 4:
        arr2 = arr2[:, :, :3]

    board_color = _sample_pixel(arr2, board_xy[0], board_xy[1])
    if board_color is None:
        print("取樣失敗：游標位置無效。")
        return None, None
    gridline_color = tuple(max(0, int(v * 0.85)) for v in board_color)
    print(f"  棋盤空格色: RGB{board_color}")
    print(f"  估算格線色: RGB{gridline_color}")

    # ---- 驗證兩次取樣是否合理 ----
    bg_bright = sum(bg_color) / 3
    board_bright = sum(board_color) / 3
    color_dist = sum((a - b) ** 2 for a, b in zip(bg_color, board_color)) ** 0.5

    if color_dist < 15:
        print("\n⚠ 兩次取樣顏色太接近！可能都指到了同一個區域。")
        print("  第一次應指「淺色背景」，第二次應指「深色空格」。")
        return None, None

    if board_bright >= bg_bright:
        print("\n⚠ 棋盤色竟然比背景色還亮？可能兩次指反了。")
        print("  第一次應指「淺色背景」，第二次應指「深色空格」。")
        return None, None

    print(f"\n  顏色差距: {color_dist:.1f}（越大越好，>30 佳）")

    # ================================================================
    # 步驟 3：沿最左上角格子邊緣繞一圈，校準格子大小
    # ================================================================
    scale_w, scale_h = get_capture_scale()
    if scale_w != 1.0 or scale_h != 1.0:
        print(f"\n  偵測到螢幕尺度比: {scale_w:.2f} x {scale_h:.2f}（將用於座標換算）")

    print("\n【步驟 3/3】請將游標沿著棋盤「最左上角的格子」邊緣")
    print("           慢慢繞一圈。每 2 秒記錄一次游標位置（共 8 次）。")
    print("           先把游標移到那個格子的任一角...")
    for s in range(COUNTDOWN, 0, -1):
        print(s, end=" ... ", flush=True)
        time.sleep(1)
    print("開始！請慢慢沿邊緣繞一圈")

    num_samples = 8
    points = []
    for i in range(num_samples):
        pos = pyautogui.position()
        # 換算成與擷圖一致的座標（邏輯座標）
        lx = pos[0] / scale_w
        ly = pos[1] / scale_h
        points.append((lx, ly))
        print(f"  記錄 {i + 1}/{num_samples}: ({pos[0]}, {pos[1]}) -> ({lx:.0f}, {ly:.0f})")
        if i < num_samples - 1:
            time.sleep(2)
    print("記錄完成！")

    xs = [p[0] for p in points]
    ys = [p[1] for p in points]
    cell_w = max(xs) - min(xs)
    cell_h = max(ys) - min(ys)

    if cell_w < 5 or cell_h < 5:
        print("\n游標移動範圍太小，無法判斷格子大小。")
        print("請確保沿著格子邊緣完整繞一圈。")
        return None, None

    # 最左上角格子的邊界 → 推算整個 8x8 棋盤
    gx, gy = min(xs), min(ys)
    gw, gh = cell_w * 8, cell_h * 8
    aspect = max(cell_w, cell_h) / max(1, min(cell_w, cell_h))
    print(f"\n  單格大小: {cell_w}x{cell_h} 像素（寬高比 {aspect:.2f}）")
    print(f"  推算棋盤: 位置=({gx},{gy}) 大小={gw}x{gh}")
    if aspect > 1.5:
        print("  ⚠ 格子寬高比偏大，可能繞得不夠方正，但仍嘗試使用。")

    # ---- 計算 GAME_REGION：網格 + 下方方塊區 + 邊距 ----
    pad = max(10, int(max(gw, gh) * 0.08))
    block_extra = max(int(gh * 0.8), 150)

    gl = max(0, gx - pad)
    gt = max(0, gy - pad)
    gr = min(screen_w, gx + gw + pad)
    gb = min(screen_h, gy + gh + block_extra + pad)
    game_region = (int(gl), int(gt), int(gr - gl), int(gb - gt))
    gw_img, gh_img = game_region[2], game_region[3]

    # ---- 計算相對座標；若推算網格超出擷取範圍則裁切至遊戲區內（游標難以完全精準） ----
    rel_gx = max(0, gx - gl)
    rel_gy = max(0, gy - gt)
    gw_use = min(gw, gw_img - rel_gx) if (rel_gx + gw) > gw_img else gw
    gh_use = min(gh, gh_img - rel_gy) if (rel_gy + gh) > gh_img else gh
    if gw_use != gw or gh_use != gh:
        print(f"\n  已將網格裁切至擷取範圍內：{gw}x{gh} -> {gw_use}x{gh_use}")
    rel_grid = (int(rel_gx), int(rel_gy), int(gw_use), int(gh_use))

    game_img = capture_region(game_region)
    game_arr = np.array(game_img)
    if game_arr.ndim == 3 and game_arr.shape[2] == 4:
        game_arr = game_arr[:, :, :3]
    rel_block = get_block_region_from_grid(game_arr.shape, rel_grid)

    # ---- 寫入前驗證：網格與方塊區必須在遊戲區內 ----
    if not (rel_gx >= 0 and rel_gy >= 0):
        print("\n校準錯誤：網格左上角不可為負。")
        return None, None
    if rel_gx + gw_use > gw_img or rel_gy + gh_use > gh_img:
        print(f"\n校準錯誤：網格超出遊戲區。網格 rel=({rel_gx},{rel_gy}) 大小={gw_use}x{gh_use}，遊戲區={gw_img}x{gh_img}")
        return None, None
    if gw_use < 20 or gh_use < 20:
        print(f"\n校準錯誤：網格寬高過小 (w={gw_use}, h={gh_use})。")
        return None, None
    if rel_block is not None:
        bx, by, bw, bh = rel_block
        if by + bh > gh_img:
            print(f"\n校準錯誤：方塊區超出遊戲區 (y+h={by + bh} > {gh_img})。")
            return None, None

    write_colors_to_config(board_color, gridline_color, bg_color=bg_color)
    write_regions_to_config(game_region, rel_grid, rel_block)
    config = load_config()

    print(f"  遊戲區域: {game_region}")
    print(f"  網格區域（相對）: {rel_grid}")
    if rel_block:
        print(f"  方塊區域（相對）: {rel_block}")
    print("  網格是否在遊戲區內: OK")

    path = save_vision_check(game_img, game_region)
    print(f"  Vision check 已儲存: {path}")

    return game_region, config


def _is_config_valid(config):
    """檢查已存的校準值是否合理（含網格必須完全在遊戲區內）。"""
    region = config.get("GAME_REGION")
    grid = config.get("GRID_REGION")
    block = config.get("BLOCK_REGION")

    if region is None or grid is None or block is None:
        return False

    rw, rh = region[2], region[3]
    gx, gy, gw, gh = grid[0], grid[1], grid[2], grid[3]
    if gw < 50 or gh < 50:
        return False
    if gx < 0 or gy < 0 or gx + gw > rw or gy + gh > rh:
        return False
    aspect = max(gw, gh) / max(1, min(gw, gh))
    if aspect > 1.4:
        return False
    if block[3] < 30:
        return False
    if block[1] + block[3] > rh:
        return False
    return True


def _run_learning_loop(region, config, show_preview):
    """學習模式：只提示放置位置，等使用者手動放置後記錄釋放點偏移並寫入 config。"""
    samples = []
    print("\n開始學習模式（依提示手動放置，完成後把滑鼠移到放開位置再按 Enter，Ctrl+C 結束）")
    try:
        while True:
            img = capture_region(region)
            try:
                grid_region, block_region, grid_state, cell_centers = run_detect_board(img, config)
            except RuntimeError as e:
                print(e)
                time.sleep(1)
                continue

            if config.get("GRID_REGION") is None and grid_region is not None:
                write_regions_to_config(region, grid_region, block_region)
                config = load_config()

            print("\n--- 棋盤狀態 (0=空 1=有) ---")
            for r in range(8):
                print("".join(str(grid_state[r, c]) for c in range(8)))

            blocks = run_detect_blocks(img, block_region, config)
            print("--- 偵測到方塊數:", len(blocks), "---")
            for i, (cx, cy, idx, shape) in enumerate(blocks):
                print(f"方塊{i}: 中心=({cx},{cy}) shape_idx={idx} 形狀:\n{shape}")

            if not blocks:
                if show_preview:
                    update_preview(region, img, grid_region, block_region, [], [], cell_centers)
                time.sleep(0.5)
                continue

            plan = plan_all_placements(grid_state, blocks)
            if show_preview:
                update_preview(region, img, grid_region, block_region, blocks, plan, cell_centers)
            choice = plan[0] if plan else None
            if choice is None:
                print("無可放位置")
                time.sleep(0.3)
                continue

            bi, row, col = choice
            shape = blocks[bi][3]
            to_xy_center = get_drop_target_xy(cell_centers, row, col, shape)
            print(f"\n>>> 請把 方塊{bi} 拖到 格子 (row={row}, col={col})，")
            print("    完成後請把滑鼠移到「放開滑鼠時的位置」再按 Enter <<<")
            print("倒數後開始放置 …")
            for s in range(COUNTDOWN, 0, -1):
                print(s, end=" ... ", flush=True)
                time.sleep(1)
            print("放！")
            try:
                input()
            except EOFError:
                break
            screen_x, screen_y = pyautogui.position()
            left, top = region[0], region[1]
            release_rel = (screen_x - left, screen_y - top)
            below = config.get("CURSOR_BELOW_BLOCK_PX", 25)
            offset_x = release_rel[0] - to_xy_center[0]
            offset_y = release_rel[1] - to_xy_center[1] - below
            samples.append((offset_x, offset_y))
            print(f"  記錄: 釋放點相對=({release_rel[0]:.0f},{release_rel[1]:.0f}) 目標中心=({to_xy_center[0]:.0f},{to_xy_center[1]:.0f}) -> 偏移=({offset_x:.1f},{offset_y:.1f}) 樣本數={len(samples)}")

            need_save = config.get("LEARN_SAMPLES_BEFORE_SAVE", 5)
            if len(samples) >= need_save:
                n = len(samples)
                avg_ox = sum(s[0] for s in samples) / n
                avg_oy = sum(s[1] for s in samples) / n
                write_release_offset_to_config(round(avg_ox, 1), round(avg_oy, 1))
                config["RELEASE_OFFSET_X"] = round(avg_ox, 1)
                config["RELEASE_OFFSET_Y"] = round(avg_oy, 1)
                print(f"  已學習 {n} 筆，偏移已寫入 config：RELEASE_OFFSET_X={round(avg_ox, 1)}, RELEASE_OFFSET_Y={round(avg_oy, 1)}")
                samples.clear()
            time.sleep(0.3)
    except KeyboardInterrupt:
        print("\n學習模式已停止")
        if samples:
            n = len(samples)
            avg_ox = sum(s[0] for s in samples) / n
            avg_oy = sum(s[1] for s in samples) / n
            write_release_offset_to_config(round(avg_ox, 1), round(avg_oy, 1))
            print(f"  已將目前 {n} 筆樣本寫入 config：RELEASE_OFFSET_X={round(avg_ox, 1)}, RELEASE_OFFSET_Y={round(avg_oy, 1)}")


def main():
    config = load_config()

    pyautogui.FAILSAFE = True
    pyautogui.PAUSE = 0.05

    need_calibrate = not _is_config_valid(config)
    if "--recalibrate" in sys.argv:
        need_calibrate = True
        reset_regions_in_config()
        config = load_config()
        print("已清除校準值（--recalibrate），將重新校準。\n")

    if not need_calibrate:
        print(f"已載入校準值：網格={config['GRID_REGION']}  方塊區={config['BLOCK_REGION']}")
        print("  網格是否在遊戲區內: OK")
        region = config["GAME_REGION"]
        # 已有有效校準，單步取樣更新棋盤色
        print("請將游標對準棋盤的「深色空格」，倒數後取樣。")
        for s in range(COUNTDOWN, 0, -1):
            print(s, end=" ... ", flush=True)
            time.sleep(1)
        print("取樣！")

        img = capture_region(region)
        mouse_xy = pyautogui.position()
        save_vision_check(img, region, mouse_xy=mouse_xy)

        import numpy as np
        arr = np.array(img)
        if arr.ndim == 3 and arr.shape[2] == 4:
            arr = arr[:, :, :3]
        left, top = region[0], region[1]
        board_color = _sample_pixel(arr, mouse_xy[0] - left, mouse_xy[1] - top)
        if board_color is None:
            print("取樣失敗：游標不在視窗範圍內。")
            return
        gridline_color = tuple(max(0, int(v * 0.85)) for v in board_color)
        print(f"棋盤空格色: RGB{board_color}")
        write_colors_to_config(board_color, gridline_color)
        config = load_config()
    else:
        # 預設校準方式：截圖前 3 秒倒數，再用拖曳框選棋盤與方塊區
        if config.get("GAME_REGION") is not None or config.get("GRID_REGION") is not None:
            print("偵測到先前校準值不合理或已清除，將以拖曳框選重新校準。\n")
        if not ("--recalibrate" in sys.argv):
            reset_regions_in_config()
            config = load_config()
        print("開啟拖曳框選校準（截圖前會倒數 3 秒）。\n")
        game_region, rel_grid, rel_block = run_drag_calibrate(capture_region)
        if game_region is None or rel_grid is None or rel_block is None:
            print("拖曳校準未完成或已取消。")
            return
        write_regions_to_config(game_region, rel_grid, rel_block)
        config = load_config()
        print(f"  遊戲區域: {game_region}")
        print(f"  網格區域: {rel_grid}")
        print(f"  方塊區域: {rel_block}")
        region = config["GAME_REGION"]

    # ------------------------------------------------------------------
    # 主迴圈 或 學習模式
    # ------------------------------------------------------------------
    show_preview = "--no-preview" not in sys.argv
    if show_preview:
        create_preview_window()

    if "--learn" in sys.argv or "--learning" in sys.argv:
        _run_learning_loop(region, config, show_preview)
        if show_preview:
            close_preview()
        return

    print("\n開始自動放置（Ctrl+C 結束）")
    try:
        while True:
            img = capture_region(region)
            try:
                grid_region, block_region, grid_state, cell_centers = run_detect_board(img, config)
            except RuntimeError as e:
                print(e)
                time.sleep(1)
                continue

            if config.get("GRID_REGION") is None and grid_region is not None:
                write_regions_to_config(region, grid_region, block_region)
                config = load_config()

            print("\n--- 棋盤狀態 (0=空 1=有) ---")
            for r in range(8):
                print("".join(str(grid_state[r, c]) for c in range(8)))

            blocks = run_detect_blocks(img, block_region, config)
            print("--- 偵測到方塊數:", len(blocks), "---")
            for i, (cx, cy, idx, shape) in enumerate(blocks):
                print(f"方塊{i}: 中心=({cx},{cy}) shape_idx={idx} 形狀:\n{shape}")

            if not blocks:
                if show_preview:
                    update_preview(region, img, grid_region, block_region, [], [], cell_centers)
                time.sleep(0.5)
                continue

            # 三塊時先規劃完整放入順序（以連消為優），再執行第一步
            plan = plan_all_placements(grid_state, blocks)
            if show_preview:
                update_preview(region, img, grid_region, block_region, blocks, plan, cell_centers)
            choice = plan[0] if plan else None
            if choice is None:
                print("無可放位置")
                time.sleep(0.3)
                continue
            bi, row, col = choice
            shape = blocks[bi][3]
            cx, cy = blocks[bi][0], blocks[bi][1]
            gr = grid_region if grid_region is not None else (0, 0, region[2], region[3])
            cell_w = gr[2] / 8
            cell_h = gr[3] / 8
            to_xy_center = get_drop_target_xy(cell_centers, row, col, shape)
            use_two_phase = config.get("USE_TWO_PHASE_PLACEMENT", False)

            if use_two_phase:
                # 方塊偵測流程：下推 → 偵測鎖定 → 依方塊位置微調滑鼠對齊目標格 → 確認格子對了再放開（需遊戲支援長按拖曳）
                push_down_px = config.get("PUSH_DOWN_PX", 80)
                fallback_release = get_drop_release_xy(cell_centers, row, col, shape, cell_w, cell_h)
                margin = config.get("ZOOMED_SEARCH_MARGIN", 80)
                track_threshold = config.get("TRACK_STOP_THRESHOLD", 5)

                def get_desired_cursor(img_after, cursor_rel):
                    if hasattr(img_after, "size"):
                        iw, ih = img_after.size
                    else:
                        ih, iw = img_after.shape[0], img_after.shape[1]
                    cursor_x, cursor_y = cursor_rel[0], cursor_rel[1]
                    sx = max(0, int(cursor_x) - margin)
                    sy = max(0, int(cursor_y) - margin)
                    sw = min(iw - sx, 2 * margin)
                    sh = min(ih - sy, 2 * margin)
                    if sw <= 0 or sh <= 0:
                        return fallback_release
                    search_region = (sx, sy, sw, sh)
                    zoomed = detect_zoomed_block_in_region(img_after, search_region, config)
                    if zoomed is not None:
                        bcx, bcy, bw, bh = zoomed
                        return (
                            to_xy_center[0] - bcx + cursor_x,
                            to_xy_center[1] - bcy + cursor_y,
                        )
                    return fallback_release

                def confirm_aligned(img_check):
                    pos = pyautogui.position()
                    cursor_rel = (pos[0] - region[0], pos[1] - region[1])
                    sx = max(0, int(cursor_rel[0]) - margin)
                    sy = max(0, int(cursor_rel[1]) - margin)
                    if hasattr(img_check, "size"):
                        iw, ih = img_check.size
                    else:
                        ih, iw = img_check.shape[0], img_check.shape[1]
                    sw = min(iw - sx, 2 * margin)
                    sh = min(ih - sy, 2 * margin)
                    if sw <= 0 or sh <= 0:
                        return True
                    zoomed = detect_zoomed_block_in_region(img_check, (sx, sy, sw, sh), config)
                    if zoomed is None:
                        return True
                    bcx, bcy = zoomed[0], zoomed[1]
                    dist = ((bcx - to_xy_center[0]) ** 2 + (bcy - to_xy_center[1]) ** 2) ** 0.5
                    return dist <= max(track_threshold, 8)

                print(f"放置: 方塊{bi} -> 格子 (row={row}, col={col}) [偵測方塊+對齊後放開]")
                drag_block_hold_push_then_place(
                    region, (cx, cy), push_down_px, config, capture_region,
                    get_desired_cursor, confirm_aligned
                )
            else:
                # 單次 dragTo（拖曳正常）：拖曳前再截圖，用本幀偵測的方塊位置與目標格算起點與終點，不是固定座標
                img_now = capture_region(region)
                try:
                    _, block_region_now, _, cell_centers_now = run_detect_board(img_now, config)
                    to_xy_center_now = get_drop_target_xy(cell_centers_now, row, col, shape)
                    blocks_now = run_detect_blocks(img_now, block_region_now, config)
                    if blocks_now and bi < len(blocks_now):
                        cx_now, cy_now = blocks_now[bi][0], blocks_now[bi][1]
                    else:
                        cx_now, cy_now = cx, cy
                except Exception:
                    to_xy_center_now = to_xy_center
                    cx_now, cy_now = cx, cy
                below = config.get("CURSOR_BELOW_BLOCK_PX", 25)
                ox = config.get("RELEASE_OFFSET_X", 0)
                oy = config.get("RELEASE_OFFSET_Y", 0)
                to_xy = (to_xy_center_now[0] + ox, to_xy_center_now[1] + below + oy)
                use_slow = config.get("SLOW_DRAG_PLACEMENT", True)
                duration = config.get("SLOW_DRAG_DURATION", 1.0) if use_slow else config.get("DRAG_DURATION", 0.5)
                print(f"放置: 方塊{bi} -> 格子 (row={row}, col={col}) [依偵測方塊+目標格拖曳]" + (" [慢速]" if use_slow else ""))
                print(f"  相對遊戲區: 起點=偵測=({cx_now:.0f}, {cy_now:.0f}) 終點=偵測目標格+微調=({to_xy[0]:.0f}, {to_xy[1]:.0f})")
                grid_state_before = grid_state.copy()
                drag_block(region, (cx_now, cy_now), to_xy, config, duration=duration)
                time.sleep(0.4)
                img_after = capture_region(region)
                try:
                    _, _, grid_state_after, cell_centers_after = run_detect_board(img_after, config)
                    newly = (grid_state_after == 1) & (grid_state_before == 0)
                    if np.any(newly):
                        rs, cs = np.where(newly)
                        ax = sum(cell_centers_after[(int(r), int(c))][0] for r, c in zip(rs, cs)) / len(rs)
                        ay = sum(cell_centers_after[(int(r), int(c))][1] for r, c in zip(rs, cs)) / len(rs)
                        measured_ox = to_xy[0] - ax
                        measured_oy = to_xy[1] - ay
                        old_ox = config.get("RELEASE_OFFSET_X", 0)
                        old_oy = config.get("RELEASE_OFFSET_Y", 0)
                        blend = config.get("OFFSET_BLEND", 0.25)
                        new_ox = blend * measured_ox + (1 - blend) * old_ox
                        new_oy = blend * measured_oy + (1 - blend) * old_oy
                        config["RELEASE_OFFSET_X"] = new_ox
                        config["RELEASE_OFFSET_Y"] = new_oy
                        write_release_offset_to_config(round(new_ox, 1), round(new_oy, 1))
                        print(f"  依落點微調: 實際中心=({ax:.0f},{ay:.0f}) -> 釋放偏移=({new_ox:.1f},{new_oy:.1f})")
                except Exception:
                    pass
            time.sleep(0.4)
    except KeyboardInterrupt:
        print("\n已停止")
    finally:
        if show_preview:
            close_preview()


if __name__ == "__main__":
    main()
