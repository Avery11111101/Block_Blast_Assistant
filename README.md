# 8×8 俄羅斯方塊托拉自動放置

流程：**偵測棋盤 → 偵測下方三塊 → 計算如何放過去 → 操作**。

## 安裝

```bash
pip install -r requirements.txt
```

## 執行

```bash
python main.py
```

- **macOS**：若尚未校準，會先倒數 3 秒請你點選遊戲視窗，再依格線自動偵測並寫入 `config.py`。
- 每次執行前會再倒數 **3 秒**，擷取目前視窗並存成 `vision_check.png`（畫面上會標出當時滑鼠位置紅十字），方便你確認程式「看到」的畫面是否正確。
- 接著迴圈：擷圖 → 偵測棋盤 → 偵測三個方塊 → 計算放置 → 滑鼠拖曳，直到按 **Ctrl+C**。

## 專案結構

| 檔案 | 說明 |
|------|------|
| **main.py** | 入口：取得視窗 → 迴圈執行 1～4 步驟 |
| **detect_board.py** | 步驟一：偵測 8×8 棋盤（網格範圍、棋盤狀態、格子中心） |
| **detect_blocks.py** | 步驟二：偵測下方三個待放置方塊（位置、形狀） |
| **placement.py** | 步驟三：依棋盤與方塊計算要放哪一格 |
| **operate.py** | 步驟四：滑鼠拖曳到目標格子 |
| **util.py** | 共用：載入 config、擷取螢幕、寫入校準結果 |
| **window_macos.py** | macOS：取得最前視窗邊界 |
| **config.py** | 設定：GAME_REGION、GRID_REGION、BLOCK_REGION、BLOCK_COLORS 等 |

## 設定（config.py）

- **GAME_REGION**：遊戲視窗 (left, top, width, height)；macOS 自動校準會寫入。
- **GRID_REGION / BLOCK_REGION**：棋盤與方塊區範圍（相對視窗）；自動校準會寫入。
- **BLOCK_COLORS**：三種方塊的 RGB 範圍，辨識不到時可依畫面微調。
- **EMPTY_CELL_BRIGHTNESS**：空格亮度範圍，用來判斷格子是否已有方塊。

## 注意事項

- 執行時勿把滑鼠移到螢幕四角（pyautogui 會中斷）。
- 遊戲視窗不要被其他視窗遮住。
