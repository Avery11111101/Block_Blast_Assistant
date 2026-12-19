# -*- coding: utf-8 -*-
"""
遊戲設定檔（由程式自動校準寫入，也可手動調整）

遊戲畫面結構：
┌─────────────────────────────┐
│         淺色背景             │ ← COLOR_BACKGROUND
│  ┌───────────────────────┐  │
│  │  ┌──┬──┬──┬──┬──┐     │  │
│  │  │  │  │  │  │  │     │  │ ← 棋盤 8x8 網格
│  │  ├──┼──┼──┼──┼──┤     │  │   COLOR_BOARD = (38, 43, 81)  # 棋盤空格（自動取樣）
│  │  │  │  │  │  │  │     │  │   COLOR_GRIDLINE = (32, 36, 68)  # 格線（自動估算）
│  │  └──┴──┴──┴──┴──┘     │  │
│  └───────────────────────┘  │
│                             │
│   ■■  ■■■■  ■■■            │ ← 待放置方塊（各種顏色）
│                             │
└─────────────────────────────┘

校準時需要三步：
  步驟 1: 游標放在「淺色背景」上 → 取樣 COLOR_BACKGROUND
  步驟 2: 游標放在棋盤的「深色空格」上 → 取樣 COLOR_BOARD
  步驟 3: 沿棋盤「最左上角格子」邊緣慢慢繞一圈 → 校準格子大小與位置
"""

# ====== 遊戲區域（由校準自動寫入，None = 需重新校準）======
GAME_REGION = (1087, 213, 338, 472)
GRID_REGION = (23, 23, 292, 294)
BLOCK_REGION = (35, 361, 279, 88)

# ====== 比例推算（僅在上面三項為 None 時備用）======
GRID_TOP_RATIO = 0.0
GRID_HEIGHT_RATIO = 0.65
BLOCKS_TOP_RATIO = 0.68

# ====== 顏色（由校準自動取樣寫入）======
# 淺色背景：棋盤外面、方塊外面的大面積淺色區域
COLOR_BACKGROUND = (66, 83, 144)  # 遊戲背景（自動取樣）
# 深色空格：棋盤 8x8 格子內部的深色
COLOR_BOARD      = (37, 43, 85)     # #252b55  棋盤空格
# 格線：格子之間的線（由棋盤色自動估算）
COLOR_GRIDLINE   = (31, 37, 72)     # #1f2548  格線
# 顏色比對容許值（歐氏距離）
COLOR_TOLERANCE  = 45

# ====== 操作參數 ======
# 優先放對位置：用較慢拖曳，寧可慢一點也要放進去
DRAG_DURATION = 0.5    # 一般拖曳持續時間（秒）
SLOW_DRAG_PLACEMENT = False   # True = 用慢速拖到目標，較易放準
SLOW_DRAG_DURATION = 1.0    # 慢速拖曳時長（秒），越長越慢、越穩
CLICK_PAUSE = 0.08     # 點擊間隔（秒）
HOLD_AFTER_DOWN = 0.15 # 按下後停留時間，讓遊戲辨識「抓住」方塊
# 碰方塊的哪一點，游標就在該點「下方」此固定距離（像素）。我們移到方塊中心 (cx,cy) 再拖，錨點=中心，故釋放點 = 目標中心 + (0, 此值)
CURSOR_BELOW_BLOCK_PX = 100
# 若仍偏：手動微調
RELEASE_OFFSET_X = 56.6
RELEASE_OFFSET_Y = 149.5

# 放置流程：False = 單次 dragTo（多數遊戲／macOS 才認拖曳）；True = 按住+下推+方塊偵測微調（需遊戲支援長按拖曳）
USE_TWO_PHASE_PLACEMENT = False
PUSH_DOWN_PX = 80      # 下推像素（讓放大方塊進入可偵測區）
AFTER_PUSH_SLEEP = 0.1
ZOOMED_SEARCH_MARGIN = 80   # 搜尋「放大方塊」時以游標為中心的範圍（像素）
TRACK_STEP_DURATION = 0.10   # 每步移動時長（秒），越大越慢
TRACK_MAX_STEPS = 45   # 最多微調步數
TRACK_STEP_PAUSE = 0.03
TRACK_STOP_THRESHOLD = 5     # 與目標距離小於此像素即放開

# 學習模式：累積幾筆「釋放點-目標中心」偏移後寫入 config
LEARN_SAMPLES_BEFORE_SAVE = 5
