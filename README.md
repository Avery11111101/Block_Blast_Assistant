# Block Blast Assistant（8×8 方塊消除即時視覺指引助手）

[![License: GPL v3](https://img.shields.io/badge/License-GPLv3-blue.svg)](https://www.gnu.org/licenses/gpl-3.0)
![Platform: Windows](https://img.shields.io/badge/Platform-Windows-0078D6.svg)
![Built with Rust](https://img.shields.io/badge/Built%20with-Rust-orange.svg)
[![GitHub Pages](https://img.shields.io/badge/Web%20App-GitHub%20Pages-228B22.svg)](https://avery11111101.github.io/Block_Blast_Assistant/)

專為 8×8 方塊消除遊戲（Block Blast 類型）打造的**純 Rust 獨立輔助指引視窗**（零 Python／OpenCV 外部依賴，可編譯為單一 Windows 執行檔）。針對手機螢幕鏡像（`scrcpy`、投影軟體、模擬器）可能出現的低畫質、模糊或花紋背景畫面進行視覺抗干擾設計，並以「極限高分／維持 Combo 連消」為核心策略，即時計算下方三塊待放方塊的最佳放置順序與位置。

## ✨ 核心功能

- **純 Rust 零外部依賴架構**：原生 Win32 GDI 高速擷取、原生分層半透明多螢幕框選、純 Rust CIE LAB／形態學／連通分量影像引擎與 `eframe`/`egui` 置頂深色輔助介面。
- **跨主題與低對比抗模糊辨識**：不依賴固定背景色，每幀動態追蹤遊戲風格切換（深色、木頭暖棕、淺色、粉紅格紋等），結合 CIE LAB 色彩聚類、Sobel 邊緣梯度特徵、紋理平滑度、多幀中位數融合、立體接縫對齊與標準形狀庫 IoU 模板匹配。
- **高分 / Combo 優先求解器**：64-bit `u64` Bitboard 引擎，完整模擬 3 塊全排列（含「放完一塊 → 橫直同步消除 → 再放下一塊」），優先維持 Combo 連消與多排同消，同時保護盤面整潔度與空間利用率。
- **獨立輔助視窗（不遮擋遊戲）**：
  - 支援**總覽模式（`1→2→3` 彩色編號）**與**分步消除預覽（步驟 1 / 2 / 3）**。
  - 支援**自動追蹤（`0.10 ~ 2.00 秒`）**與**定期重算（`0.0 ~ 15.0 秒`，預設 `3.0 秒`）**雙滑桿控制，並提供全域快捷鍵（`F8` 立即計算、`F9` 切換自動追蹤）。
  - 支援**一鍵手動修正**：直接點擊棋盤格翻轉狀態，或點擊下方方塊開啟 `5×5` 編輯器即刻重算。
- **綁定視窗追蹤**：可選擇綁定鏡像視窗，移動視窗時自動跟隨座標；校準設定自動儲存於 `profiles/default.json`。

## 📥 取得與安裝

### 方式一：直接下載執行檔／安裝包（推薦）

1. 前往本專案的 [GitHub Releases](../../releases) 頁面。
2. 依系統下載對應版本：
   - **Windows (x64)**：`block-blast-assistant.exe`（免安裝，雙擊即可執行）。
   - **macOS (Apple Silicon & Intel Universal)**：`block-blast-assistant-macos-universal.dmg`（開啟後將 `Block Blast Assistant` 拖曳至 `Applications` 資料夾即可）。

#### 🍎 macOS 安裝常見問題：「macOS 無法驗證開發者」怎麼辦？

由於本開源專案未使用付費 Apple Developer ID 公證憑證（採用 Ad-hoc 簽章），首次開啟時 macOS Gatekeeper 可能會跳出 **「無法打開 "Block Blast Assistant"，因為無法驗證開發者」** 或 **「Apple 無法檢查其是否包含惡意軟體」**，請任選以下一種方式放行：

- **方法 A：透過「系統設定」圖形介面放行（推薦）**
  1. 先雙擊開啟一次 `Block Blast Assistant.app`，當跳出警告視窗時點擊 **「好」** 或 **「完成」**。
  2. 開啟 **「系統設定」** → **「隱私權與安全性」**。
  3. 往下捲動至「安全性」區塊，會看到 *「已阻擋使用 "Block Blast Assistant"，因為無法驗證開發者」*，點擊右側的 **「強制打開」**（或 **「仍要打開」**）並輸入密碼確認即可。
- **方法 B：透過「終端機」指令一次移除隔離屬性**
  將應用程式拖曳進 `應用程式 (Applications)` 資料夾後，開啟「終端機 (Terminal)」執行以下指令：
  ```bash
  xattr -cr "/Applications/Block Blast Assistant.app"
  ```
  執行完成後即可正常雙擊開啟。

> **macOS 權限提示**：
> - 若框選辨識區時看不到其他視窗畫面，請至 **「系統設定」→「隱私權與安全性」→「螢幕錄製」** 勾選 `Block Blast Assistant`。
> - 若要使用「iPhone 鏡像自動拖曳」，請同時於 **「輔助使用」** 中勾選授權。

### 方式二：從原始碼建置

需安裝 Rust 工具鏈（建議 Windows 搭配 `x86_64-pc-windows-msvc` 或 `x86_64-pc-windows-gnu`）：

```bash
# 複製專案
git clone <repository-url>
cd block-blast-assistant

# 執行單元與整合測試
cargo test

# 編譯最佳化正式版單一執行檔（輸出於 target/release/block-blast-assistant.exe）
cargo build --release

# 或直接啟動
cargo run --release
```

### 方式三：線上網頁版（GitHub Pages，免安裝）

👉 **立即開啟線上網頁版：<https://avery11111101.github.io/Block_Blast_Assistant/>**

若不需即時螢幕擷取、僅需透過截圖辨識計算最佳步數，可直接使用純前端網頁版（所有影像辨識與求解運算皆在瀏覽器本機完成，不上傳圖片）：

- 支援拖放截圖、檔案選擇與 `Ctrl+V`／剪貼簿直接貼上截圖。
- 支援在圖片上拖曳框選「8×8 棋盤」與「下方三個待放方塊區」，並保留點擊棋盤／5×5 編輯器手動修正功能。
- 若自行 Fork 本倉庫，啟用 GitHub Pages（來源選擇 `GitHub Actions` 或 `main` 分支的 `/docs` 目錄）即可部署自己的版本。

#### 📸 網頁版畫面預覽

| 1. 截圖上傳與區域框選 | 2. 最佳放置指引與 Combo 評分 | 3. 5×5 手動編輯與形狀快選 |
| :---: | :---: | :---: |
| <img src="assets/screenshots/web-upload-calibration.png" alt="截圖上傳與區域框選" width="240"> | <img src="assets/screenshots/web-solver-result.png" alt="最佳放置指引與 Combo 評分" width="240"> | <img src="assets/screenshots/web-slot-editor.png" alt="5×5 手動編輯與形狀快選" width="240"> |
| 上傳或貼上截圖後框選棋盤與三槽位 | 顯示 `1→2→3` 放置順序、預計消除與耗時 | 點擊槽位即可繪製或快選標準形狀重算 |

## 🚀 快速上手

1. 開啟手機鏡像視窗（如 `scrcpy` 或模擬器）並執行 `block-blast-assistant.exe`。
2. 在輔助視窗頂部可選擇要綁定的鏡像視窗（或維持固定螢幕座標）。
3. 點擊 **📐 框選校準**，依提示拖曳框選「8×8 棋盤範圍」與「下方三個待放方塊區」，程式會自動完成色彩校準並儲存設定。
4. 按 **`F8`** 手動觸發辨識與計算，或開啟 **`自動追蹤 (F9)`** 讓程式於畫面靜止後自動更新指引，並可依需要調整「自動追蹤」與「定期重算」秒數。

## 📁 專案架構

```text
├── .github/workflows/          # GitHub Actions 自動建置與發佈流程
├── assets/screenshots/         # README 畫面預覽截圖
├── docs/                       # GitHub Pages 純前端網頁版（HTML/CSS/ES Modules）
├── Cargo.toml                  # Rust 專案與相依設定
├── src/
│   ├── main.rs                 # Windows GUI 進入點（啟用 Per-Monitor DPI Awareness）
│   ├── lib.rs                  # 核心函式庫匯出
│   ├── models.rs               # 核心資料模型與設定檔結構
│   ├── shapes.rs               # 35+ 標準方塊形狀庫、IoU 與內部接縫梯度比對
│   ├── capture/                # Win32 GDI 螢幕擷取、視窗追蹤、畫面穩定狀態機
│   ├── vision/                 # 純 Rust 影像運算、CIE LAB 跨主題校準、棋盤與方塊辨識
│   ├── solver/                 # 64-bit Bitboard、Combo 評分與全排列 Beam/完整搜尋
│   ├── config/                 # JSON 校準設定持久化
│   └── ui/                     # egui 輔助視窗、Win32 原生框選層、互動畫布與全域熱鍵
└── tests/                      # Bitboard、形狀庫、求解器與高模糊/跨主題整合測試
```

## 📜 更新日誌 (Changelog)

### v3.4.1
- **全色系相近色辨識強化**：新增棋盤格內部紋理與立體倒角對比雙特徵判定，同步升級空格聚類與下方槽位低對比邊緣融合（含桌面版與網頁版），改善同色系／低色差主題的辨識準確度。

### v3.4.0
- **修正 macOS 編譯錯誤**：修正 `visual_servo.rs` 呼叫 `detect_tray` 時 `board_cell_px` 參數型別不匹配（`E0308`），正確以 `Some(...)` 包裝傳入。
- **修復視覺追蹤偏移並新增「移動速度」與「按住不放校正」**：
  - 收緊視覺追蹤縮放容許區間，避免消行預覽黏合造成中心左偏並一路往右拖出棋盤。
  - 新增 UI「移動速度（`120~1200ms`）」滑桿，同步放慢並延長視覺閉迴路等待時間以配合鏡像串流延遲。
  - 新增「⚓ 按住不放校正（右下 → 上移 → 左上）」模式：全程不放開方塊，以最右下角突出格為追蹤基準量測逐格間距與倍率，完成後自動切換為絕對位置直達模式（`FastOpenLoop`）。

### v3.3.0
- **macOS 權限先行引導與體驗修正**：新增「螢幕錄製」與「輔助使用」啟動檢查與引導畫面，授權完成前暫停最上層置頂以免遮擋系統對話框。
- **macOS 框選黑畫面與視覺修正**：改以主螢幕擷取底圖渲染框選覆蓋層、補齊 Dock 應用程式圖示、提升 DMG 安裝背景檔名對比度，並將主視窗改為可自由縮放與捲動。
- **自動拖曳訓練 Debug 模式**：新增單步測試、結果標記、自動參數建議與 Debug Log 匯出功能，協助調校不同裝置的拖曳參數。
- **文件補充**：於 `README.md` 補齊 macOS Gatekeeper 安全性提示解除步驟。

### v3.2.0
- **新增完整 macOS 原生支援**：實作 CoreGraphics 螢幕擷取與 Retina 縮放對齊、視窗清單追蹤、全域熱鍵監聽（`F8` / `F9` / `Esc`），以及透明覆蓋層兩步驟框選校準。
- **iPhone 鏡像自動拖曳與偏移補償**：支援在 macOS「iPhone 鏡像」視窗自動執行長壓等待放大、依棋盤比例與游標偏移補償的平滑拖曳放置，並可透過 `Esc` 或按鈕即時中斷。
- **macOS Universal DMG 與跨平台 CI**：新增 `arm64` + `x64` Universal Binary `.dmg` 安裝包打包流程（含 SVG 自訂背景與應用程式圖示）。

### v3.1.0
- **新增 GitHub Pages 線上網頁版**：將 Bitboard 求解器與 CIE LAB 視覺引擎完整移植為純前端 ES Modules（`docs/`），支援瀏覽器本機截圖辨識、拖放／貼上圖片與手動修正，無需安裝即可使用。

### v3.0.0
- **全專案純 Rust 重寫**：移除 Python 與 OpenCV 相依，改採 `eframe`/`egui` + `windows-sys` + 純 Rust 影像與 Bitboard 引擎，可編譯為單一高速 Windows 執行檔。
- **視覺辨識與自動追蹤強化**：新增同色系低對比槽位（LAB 色差 + Sobel 邊緣）雙特徵辨識、內部孔洞填補，以及「自動追蹤 / 定期重算」雙秒數滑桿控制。
- **自動化建置發佈**：整合 GitHub Actions 雲端編譯測試與自動預發佈／正式發佈流程。

### v2.2.0
- 強化下方方塊辨識精度：新增**內部立體接縫梯度對齊**與**三槽位聯合縮放微調**，大幅降低長條方塊誤判或框選含外框時的誤差。
- 新增 **UI 內辨識頻率調整**，支援即時顯示間隔秒數並自動儲存設定。

### v2.1.0
- 升級為**跨主題動態自適應色彩校準**：遊戲自動變換背景／盤面風格時即時無縫適應，支援淺色主題與高佔用率盤面。

### v2.0.0
- 全新模組化架構重寫，專注於即時視覺指引。
- 新增抗模糊 CIE LAB 視覺引擎、標準形狀庫 IoU 比對與多幀時間融合。
- 新增 64-bit Bitboard 求解器（支援橫直同步消除、三塊連鎖順序與 Combo 優先策略）。
- 新增獨立深色高對比輔助視窗，支援總覽/分步切換、視窗綁定與點擊即修。

## ⚖️ 授權條款 (License)

本專案採用 **[GNU General Public License v3.0 (GNU GPLv3)](https://www.gnu.org/licenses/gpl-3.0.html)** 開源授權。

您可以自由使用、修改與散佈本專案程式碼，但任何衍生作品亦須採用相同的 GNU GPLv3 條款開源，並保留原始版權與授權聲明。詳細條款請參閱 [GNU GPLv3 官方全文](https://www.gnu.org/licenses/gpl-3.0.html)（或專案根目錄之 `LICENSE` 檔案）。
