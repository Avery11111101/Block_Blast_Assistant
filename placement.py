# -*- coding: utf-8 -*-
"""
步驟三：計算如何放過去
- 輸入：8x8 棋盤狀態、待放方塊列表（形狀矩陣）
- 輸出：選一個方塊與放置位置 (block_index, row, col)，或 None
- 三塊時可先規劃完整三步再執行（plan_all_placements），以連消為優。
"""

import itertools
import numpy as np


def can_place(grid, shape, row, col):
    """shape 左上角放在 (row,col) 是否合法。"""
    H, W = shape.shape
    if row + H > 8 or col + W > 8 or row < 0 or col < 0:
        return False
    for dr in range(H):
        for dc in range(W):
            if shape[dr, dc] and grid[row + dr, col + dc]:
                return False
    return True


def count_lines_cleared(grid, shape, row, col):
    """假設放置後會消幾行。"""
    g = grid.copy()
    for dr in range(shape.shape[0]):
        for dc in range(shape.shape[1]):
            if shape[dr, dc]:
                g[row + dr, col + dc] = 1
    return sum(1 for r in range(8) if np.all(g[r, :] == 1))


def choose_placement(grid, shape):
    """貪心選一個最佳位置：(row, col) 或 None。"""
    H, W = shape.shape
    best, best_score = None, -1
    for row in range(8 - H + 1):
        for col in range(8 - W + 1):
            if not can_place(grid, shape, row, col):
                continue
            lines = count_lines_cleared(grid, shape, row, col)
            score = lines * 10 + row
            if score > best_score:
                best_score = score
                best = (row, col)
    return best


def get_drop_target_xy(cell_centers, row, col, shape):
    """
    方塊放在 (row,col) 時，拖曳的目標點 = 該形狀佔據格子的幾何中心，
    這樣放下去才會對齊格線（不是只對齊左上角一格）。
    """
    H, W = shape.shape
    xs, ys = [], []
    for dr in range(H):
        for dc in range(W):
            if shape[dr, dc]:
                x, y = cell_centers[(row + dr, col + dc)]
                xs.append(x)
                ys.append(y)
    if not xs:
        return cell_centers[(row, col)]
    return (sum(xs) / len(xs), sum(ys) / len(ys))


def get_shape_anchor_offset(shape, cell_w, cell_h):
    """
    形狀從「左上角 (0,0)」到「形狀幾何中心」的像素偏移 (dx, dy)。
    若遊戲用方塊左上角跟隨滑鼠，放開時滑鼠應在 (目標中心 - 此偏移)。
    """
    drs, dcs = [], []
    for dr in range(shape.shape[0]):
        for dc in range(shape.shape[1]):
            if shape[dr, dc]:
                drs.append(dr)
                dcs.append(dc)
    if not drs:
        return (cell_w * 0.5, cell_h * 0.5)
    mean_r = sum(drs) / len(drs)
    mean_c = sum(dcs) / len(dcs)
    dx = (mean_c + 0.5) * cell_w
    dy = (mean_r + 0.5) * cell_h
    return (dx, dy)


def get_drop_release_xy(cell_centers, row, col, shape, cell_w, cell_h):
    """
    回傳「放開滑鼠時」應在的座標（相對遊戲區），使方塊中心對齊目標格子中心。
    若遊戲以方塊左上角跟隨滑鼠，則 release_xy = 目標中心 - 形狀錨點偏移。
    """
    target_x, target_y = get_drop_target_xy(cell_centers, row, col, shape)
    dx, dy = get_shape_anchor_offset(shape, cell_w, cell_h)
    return (target_x - dx, target_y - dy)


def _apply_placement(grid, shape, row, col):
    """模擬放置：將 shape 放到 grid 的 (row,col)，不消行，回傳新 grid。"""
    g = grid.copy()
    for dr in range(shape.shape[0]):
        for dc in range(shape.shape[1]):
            if shape[dr, dc]:
                g[row + dr, col + dc] = 1
    return g


def _simulate_order(grid, blocks, order):
    """
    依 order 的順序模擬放置，每塊用 choose_placement 選位。
    order: (i0, i1, i2) 方塊索引的排列
    回傳 (moves, total_lines)：moves = [(bi, row, col), ...], total_lines = 總消行數
    """
    g = grid.copy()
    moves = []
    total_lines = 0
    for bi in order:
        if bi >= len(blocks):
            return None, -1
        _, _, _, shape = blocks[bi]
        pos = choose_placement(g, shape)
        if pos is None:
            return None, -1
        row, col = pos
        lines = count_lines_cleared(g, shape, row, col)
        total_lines += lines
        g = _apply_placement(g, shape, row, col)
        # 模擬消行：移除所有滿行，上方補空行
        while True:
            full = [r for r in range(8) if np.all(g[r, :] == 1)]
            if not full:
                break
            g = np.delete(g, full, axis=0)
            g = np.vstack([np.zeros((len(full), 8), dtype=g.dtype), g])
        moves.append((bi, row, col))
    return moves, total_lines


def _pick_single_placement(grid_state, blocks):
    """不呼叫 plan_all_placements，只從 blocks 中選一個可放的位置。回傳 (block_index, row, col) 或 None。"""
    grid = grid_state.copy()
    for i, (_, _, _, shape) in enumerate(blocks):
        pos = choose_placement(grid, shape)
        if pos is not None:
            row, col = pos
            return (i, row, col)
    return None


def plan_all_placements(grid_state, blocks):
    """
    三塊都還沒放時，一次規劃三個的放入順序與位置，優先總消行數。
    - grid_state: (8,8) 0/1
    - blocks: list of (cx, cy, shape_idx, shape_matrix)，長度建議為 3
    回傳: [(block_index, row, col), ...] 最多 3 步，若無法全部放下則長度 < 3
    """
    if len(blocks) < 3:
        single = _pick_single_placement(grid_state, blocks)
        return [single] if single is not None else []
    best_moves = None
    best_lines = -1
    for order in itertools.permutations(range(3)):
        moves, total_lines = _simulate_order(grid_state, blocks, order)
        if moves is not None and total_lines > best_lines:
            best_lines = total_lines
            best_moves = moves
    if best_moves is None:
        single = _pick_single_placement(grid_state, blocks)
        return [single] if single is not None else []
    return best_moves


def run_placement(grid_state, blocks):
    """
    從目前棋盤與待放方塊中，選出一個要放的方塊與位置。
    若有 3 塊則先 plan_all_placements 取第一步；否則用 _pick_single_placement。
    - grid_state: (8,8) 0/1
    - blocks: list of (cx, cy, shape_idx, shape_matrix)
    回傳: (block_index, row, col) 或 None
    """
    plan = plan_all_placements(grid_state, blocks)
    if plan:
        return plan[0]
    return None
