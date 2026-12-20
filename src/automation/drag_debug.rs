//! 自動拖曳訓練 Debug 紀錄、視覺驗證分析與匯出報告工具。

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::automation::mouse_drag::AutoDragConfig;
use crate::models::{BlockShape, BoardDetection, DragMode, Region};
use crate::vision::img::BgrImage;

/// 預設拖曳訓練 Debug Log 路徑（JSONL 格式，每行一筆執行紀錄）。
pub fn default_drag_log_path() -> PathBuf {
    crate::config::profile_store::app_profiles_dir().join("drag_debug_log.jsonl")
}

/// 預設可讀 Debug 報告輸出路徑（方便直接傳給開發者分析）。
pub fn default_drag_report_path() -> PathBuf {
    crate::config::profile_store::writable_export_dir().join("drag_debug_report.txt")
}

/// 使用者手動回饋標記（供後續自動訓練與參數收斂使用）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum DragOutcomeTag {
    #[default]
    Untagged,
    Success,
    MissedGrab,
    DroppedEarly,
    OffsetTooHigh,
    OffsetTooLow,
    OffsetHorizontal,
}

impl DragOutcomeTag {
    pub fn label(self) -> &'static str {
        match self {
            Self::Untagged => "未標記",
            Self::Success => "✅ 成功放入",
            Self::MissedGrab => "❌ 沒抓到方塊",
            Self::DroppedEarly => "⚠️ 半路掉落",
            Self::OffsetTooHigh => "⬆️ 放太高",
            Self::OffsetTooLow => "⬇️ 放太低",
            Self::OffsetHorizontal => "↔️ 左右偏移",
        }
    }
}

fn default_snapshot_gain() -> f32 {
    1.0
}

/// `AutoDragConfig` 的可序列化快照。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AutoDragConfigSnapshot {
    pub hold_ms: u64,
    pub duration_ms: u64,
    pub offset_cells_y: f32,
    #[serde(default = "default_snapshot_gain")]
    pub gain_x: f32,
    #[serde(default = "default_snapshot_gain")]
    pub gain_y: f32,
    pub step_pause_ms: u64,
    pub pre_focus_click: bool,
    pub drag_steps: usize,
    pub settle_ms: u64,
    pub single_step_only: bool,
    #[serde(default)]
    pub drag_mode: DragMode,
}

impl AutoDragConfigSnapshot {
    pub fn from_config(cfg: AutoDragConfig, single_step_only: bool) -> Self {
        Self {
            hold_ms: cfg.hold_ms,
            duration_ms: cfg.duration_ms,
            offset_cells_y: cfg.offset_cells_y,
            gain_x: cfg.gain_x,
            gain_y: cfg.gain_y,
            step_pause_ms: cfg.step_pause_ms,
            pre_focus_click: cfg.pre_focus_click,
            drag_steps: cfg.drag_steps,
            settle_ms: cfg.settle_ms,
            single_step_only,
            drag_mode: cfg.mode,
        }
    }
}

/// 單一步驟拖曳與視覺驗證明細。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DragStepDebugRecord {
    pub step_index: usize,
    pub slot_index: usize,
    pub shape_name: String,
    pub target_row: usize,
    pub target_col: usize,
    pub start_x: f64,
    pub start_y: f64,
    pub target_x: f64,
    pub target_y: f64,
    pub pre_focus_clicked: bool,
    pub move_ms: u64,
    pub down_hold_ms: u64,
    pub drag_ms: u64,
    pub settle_ms: u64,
    pub drag_steps: usize,
    pub aborted: bool,
    pub pre_tray_slot_energy: Option<f32>,
    pub post_tray_slot_energy: Option<f32>,
    pub tray_emptied: Option<bool>,
    pub pre_board_occupied: Option<usize>,
    pub post_board_occupied: Option<usize>,
    pub added_board_cells: Vec<(usize, usize)>,
    pub estimated_delta_row: Option<f32>,
    pub estimated_delta_col: Option<f32>,
    #[serde(default)]
    pub failure_reason: Option<String>,
}

/// 單次自動拖曳訓練 Debug 完整紀錄。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DragSessionDebugRecord {
    pub session_id: u64,
    pub os: String,
    pub arch: String,
    pub window_title: Option<String>,
    pub relative_to_window: bool,
    pub board_region: Region,
    pub tray_region: Region,
    pub config: AutoDragConfigSnapshot,
    pub completed_steps: usize,
    pub total_planned_steps: usize,
    pub error: Option<String>,
    pub user_tag: DragOutcomeTag,
    pub user_note: String,
    pub steps: Vec<DragStepDebugRecord>,
}

/// 取得當前毫秒級 Unix 時間戳。
pub fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// 計算指定槽位影像的前景像素能量（0.0~1.0，用於判斷方塊是否離開槽位）。
pub fn compute_tray_slot_energy(tray_img: &BgrImage, slot_index: usize) -> f32 {
    if tray_img.width < 3 || tray_img.height == 0 {
        return 0.0;
    }
    let idx = slot_index.clamp(0, 2);
    let x0 = (tray_img.width * idx) / 3;
    let x1 = (tray_img.width * (idx + 1)) / 3;
    let mut sum = 0.0f64;
    let mut count = 0usize;

    for y in (0..tray_img.height).step_by(2) {
        for x in (x0..x1).step_by(2) {
            let idx = (y * tray_img.width + x) * 3;
            let b = tray_img.data[idx];
            let g = tray_img.data[idx + 1];
            let r = tray_img.data[idx + 2];
            let max_c = r.max(g).max(b) as f64;
            let min_c = r.min(g).min(b) as f64;
            let sat = max_c - min_c;
            let val = max_c;
            if val > 75.0 && sat > 30.0 {
                sum += 1.0;
            }
            count += 1;
        }
    }
    if count == 0 {
        0.0
    } else {
        (sum / count as f64) as f32
    }
}

/// 比對拖曳前後棋盤狀態，估算實際落點與預期落點 `(row, col)` 的格位偏差。
pub fn analyze_board_delta(
    pre: &BoardDetection,
    post: &BoardDetection,
    expected_row: usize,
    expected_col: usize,
    shape: &BlockShape,
) -> (Vec<(usize, usize)>, Option<f32>, Option<f32>) {
    let mut added = Vec::new();
    for r in 0..8 {
        for c in 0..8 {
            if !pre.grid[r][c] && post.grid[r][c] {
                added.push((r, c));
            }
        }
    }

    if added.is_empty() || shape.cells.is_empty() {
        return (added, None, None);
    }

    let exp_r_mean = shape
        .cells
        .iter()
        .map(|&(dr, _)| (expected_row as i32 + dr) as f32)
        .sum::<f32>()
        / shape.cells.len() as f32;
    let exp_c_mean = shape
        .cells
        .iter()
        .map(|&(_, dc)| (expected_col as i32 + dc) as f32)
        .sum::<f32>()
        / shape.cells.len() as f32;

    let act_r_mean = added.iter().map(|&(r, _)| r as f32).sum::<f32>() / added.len() as f32;
    let act_c_mean = added.iter().map(|&(_, c)| c as f32).sum::<f32>() / added.len() as f32;

    (
        added,
        Some(act_r_mean - exp_r_mean),
        Some(act_c_mean - exp_c_mean),
    )
}

/// 附加一筆執行紀錄到 JSONL 檔案。
pub fn append_drag_session(
    record: &DragSessionDebugRecord,
    path: Option<&Path>,
) -> Result<(), String> {
    let target = path.map(PathBuf::from).unwrap_or_else(default_drag_log_path);
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("建立 Debug 目錄失敗：{e}"))?;
    }
    let line = serde_json::to_string(record).map_err(|e| format!("序列化 Debug 紀錄失敗：{e}"))?;
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&target)
        .map_err(|e| format!("開啟 Debug Log 失敗：{e}"))?;
    writeln!(file, "{line}").map_err(|e| format!("寫入 Debug Log 失敗：{e}"))
}

/// 讀取最近 N 筆拖曳 Debug 紀錄（由新到舊排序）。
pub fn load_recent_drag_sessions(
    limit: usize,
    path: Option<&Path>,
) -> Vec<DragSessionDebugRecord> {
    let target = path.map(PathBuf::from).unwrap_or_else(default_drag_log_path);
    let Ok(content) = fs::read_to_string(target) else {
        return Vec::new();
    };
    let mut records: Vec<DragSessionDebugRecord> = content
        .lines()
        .filter(|l| !l.trim().is_empty())
        .filter_map(|l| serde_json::from_str::<DragSessionDebugRecord>(l).ok())
        .collect();
    records.reverse();
    records.truncate(limit);
    records
}

/// 更新指定 `session_id` 的使用者回饋標記與備註。
pub fn update_session_tag(
    session_id: u64,
    tag: DragOutcomeTag,
    note: &str,
    path: Option<&Path>,
) -> Result<(), String> {
    let target = path.map(PathBuf::from).unwrap_or_else(default_drag_log_path);
    let content = fs::read_to_string(&target).map_err(|e| format!("讀取 Debug Log 失敗：{e}"))?;
    let mut updated_lines = Vec::new();
    let mut found = false;

    for line in content.lines() {
        if line.trim().is_empty() {
            continue;
        }
        if let Ok(mut rec) = serde_json::from_str::<DragSessionDebugRecord>(line) {
            if rec.session_id == session_id {
                rec.user_tag = tag;
                rec.user_note = note.to_string();
                found = true;
            }
            updated_lines.push(
                serde_json::to_string(&rec).map_err(|e| format!("序列化失敗：{e}"))?,
            );
        } else {
            updated_lines.push(line.to_string());
        }
    }

    if !found {
        return Err("找不到對應的拖曳訓練紀錄".to_string());
    }

    let body = if updated_lines.is_empty() {
        String::new()
    } else {
        format!("{}\n", updated_lines.join("\n"))
    };
    fs::write(&target, body).map_err(|e| format!("更新 Debug Log 失敗：{e}"))
}

/// 格式化人類可讀 + 完整 JSON 的 Debug 報告內容（亦可用於剪貼簿一鍵複製）。
pub fn format_human_readable_report(sessions: &[DragSessionDebugRecord]) -> String {
    let mut out = String::new();
    out.push_str("=== Block Blast 自動拖曳訓練 Debug 報告 ===\n");
    out.push_str(&format!("匯出時間 (ms)：{}\n", now_millis()));
    out.push_str(&format!("紀錄筆數：{}\n\n", sessions.len()));

    for (idx, s) in sessions.iter().enumerate() {
        out.push_str(&format!(
            "--- [紀錄 #{}] session_id={} | 結果={} | 完成={}/{} ---\n",
            idx + 1,
            s.session_id,
            s.user_tag.label(),
            s.completed_steps,
            s.total_planned_steps
        ));
        out.push_str(&format!(
            "環境：{}/{} | 視窗綁定={} ({:?})\n",
            s.os, s.arch, s.relative_to_window, s.window_title
        ));
        out.push_str(&format!(
            "棋盤區：({},{}) {}x{} | 槽位區：({},{}) {}x{}\n",
            s.board_region.left,
            s.board_region.top,
            s.board_region.width,
            s.board_region.height,
            s.tray_region.left,
            s.tray_region.top,
            s.tray_region.width,
            s.tray_region.height
        ));
        out.push_str(&format!(
            "參數：mode={}, hold={}ms, drag={}ms, offset_y={:.2}格, gain=({:.2},{:.2}), pause={}ms, pre_focus={}, steps={}, settle={}ms, single_step={}\n",
            s.config.drag_mode.label(),
            s.config.hold_ms,
            s.config.duration_ms,
            s.config.offset_cells_y,
            s.config.gain_x,
            s.config.gain_y,
            s.config.step_pause_ms,
            s.config.pre_focus_click,
            s.config.drag_steps,
            s.config.settle_ms,
            s.config.single_step_only
        ));
        if let Some(ref err) = s.error {
            out.push_str(&format!("錯誤：{err}\n"));
        }
        if !s.user_note.is_empty() {
            out.push_str(&format!("備註：{}\n", s.user_note));
        }
        for st in &s.steps {
            out.push_str(&format!(
                "  步驟{}：槽位{} [{}] -> 目標格(r={},c={}) | 游標({:.1},{:.1})->({:.1},{:.1}) | 耗時(move={},hold={},drag={},settle={}ms)\n",
                st.step_index + 1,
                st.slot_index + 1,
                st.shape_name,
                st.target_row,
                st.target_col,
                st.start_x,
                st.start_y,
                st.target_x,
                st.target_y,
                st.move_ms,
                st.down_hold_ms,
                st.drag_ms,
                st.settle_ms
            ));
            out.push_str(&format!(
                "    視覺驗證：槽位能量 {:?}->{:?} (清空={:?}) | 棋盤格數 {:?}->{:?} | 新增={:?} | 偏差(dRow={:?}, dCol={:?})\n",
                st.pre_tray_slot_energy,
                st.post_tray_slot_energy,
                st.tray_emptied,
                st.pre_board_occupied,
                st.post_board_occupied,
                st.added_board_cells,
                st.estimated_delta_row,
                st.estimated_delta_col
            ));
            if let Some(ref reason) = st.failure_reason {
                out.push_str(&format!("    失敗原因：{reason}\n"));
            }
        }
        out.push('\n');
    }

    out.push_str("=== 原始 JSONL 資料 ===\n");
    for s in sessions {
        if let Ok(line) = serde_json::to_string(s) {
            out.push_str(&line);
            out.push('\n');
        }
    }
    out
}

fn write_report_to_path(target: &Path, content: &str) -> Result<PathBuf, String> {
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("建立報告目錄失敗：{e}"))?;
    }
    fs::write(target, content).map_err(|e| format!("寫入 Debug 報告失敗：{e}"))?;
    Ok(target.to_path_buf())
}

/// 匯出人類可讀 + 完整 JSON 的 Debug 報告檔案，方便直接貼給開發者分析。
pub fn export_human_readable_report(
    sessions: &[DragSessionDebugRecord],
    out_path: Option<&Path>,
) -> Result<PathBuf, String> {
    let out = format_human_readable_report(sessions);
    if let Some(explicit) = out_path {
        return write_report_to_path(explicit, &out);
    }

    let candidates = [
        default_drag_report_path(),
        crate::config::profile_store::app_profiles_dir().join("drag_debug_report.txt"),
        std::env::temp_dir().join("block_blast_drag_debug_report.txt"),
    ];
    let mut last_err = String::new();
    for candidate in &candidates {
        match write_report_to_path(candidate, &out) {
            Ok(path) => return Ok(path),
            Err(err) => last_err = err,
        }
    }
    Err(last_err)
}

/// 初步自動訓練建議器：根據歷史拖曳偏差與標記，推算下一組建議參數（未來自動訓練核心）。
pub fn suggest_calibrated_config(
    sessions: &[DragSessionDebugRecord],
    current: AutoDragConfig,
) -> Option<(AutoDragConfig, String)> {
    if sessions.is_empty() {
        return None;
    }

    let mut next = current;
    let mut reasons = Vec::new();

    // 1. 收集有效上下偏差（正 delta_row 表示實際落在預期下方 -> 需增加負偏移量讓游標更往下？不：實際偏下代表游標還不夠高，故 offset_cells_y 要往正方向調或減小負值）
    // 注意 compute_drag_points: target_y = block_center_y - offset_cells_y * cell_h
    // 若實際偏下（delta_row > 0），代表 target_y 太大（太下面），因此應減少 target_y -> 增加 offset_cells_y（往 0 或負值更小）？
    // 實際：offset_cells_y 為 -1.8 時，target_y = block_center_y + 1.8 * cell_h（游標在目標下方 1.8 格）。
    // 若實際方塊還是落在目標下方 (delta_row > 0)，代表方塊還不夠高 -> 游標要更往上移 (target_y 變小) -> offset_cells_y 應「變大」(例如 -1.8 -> -1.3)。
    let deltas: Vec<f32> = sessions
        .iter()
        .flat_map(|s| s.steps.iter())
        .filter_map(|st| st.estimated_delta_row)
        .collect();
    if !deltas.is_empty() {
        let mean_dr = deltas.iter().sum::<f32>() / deltas.len() as f32;
        if mean_dr.abs() >= 0.35 {
            next.offset_cells_y = (next.offset_cells_y + mean_dr * 0.7).clamp(-4.0, 1.5);
            reasons.push(format!(
                "偵測到平均垂直偏差 {:+.2} 格，調整 offset_cells_y 至 {:.2}",
                mean_dr, next.offset_cells_y
            ));
        }
    } else {
        // 若近期未成功落子（estimated_delta_row 為 None），仍依據使用者人工標記微調避免鎖死
        let recent_too_low = sessions
            .iter()
            .take(5)
            .filter(|s| s.user_tag == DragOutcomeTag::OffsetTooLow)
            .count();
        let recent_too_high = sessions
            .iter()
            .take(5)
            .filter(|s| s.user_tag == DragOutcomeTag::OffsetTooHigh)
            .count();
        if recent_too_low > recent_too_high && recent_too_low >= 1 {
            next.offset_cells_y = (next.offset_cells_y + 0.4).clamp(-4.0, 1.5);
            reasons.push(format!(
                "近期 {recent_too_low} 次標記放太低（無落點偏差資料），將 offset_cells_y 上調至 {:.2}",
                next.offset_cells_y
            ));
        } else if recent_too_high > recent_too_low && recent_too_high >= 1 {
            next.offset_cells_y = (next.offset_cells_y - 0.4).clamp(-4.0, 1.5);
            reasons.push(format!(
                "近期 {recent_too_high} 次標記放太高（無落點偏差資料），將 offset_cells_y 下調至 {:.2}",
                next.offset_cells_y
            ));
        }
    }

    // 2. 若近期多數標記為 MissedGrab，延長長壓放大時間並啟用預點擊喚醒視窗
    let recent_missed = sessions
        .iter()
        .take(5)
        .filter(|s| s.user_tag == DragOutcomeTag::MissedGrab)
        .count();
    if recent_missed >= 2 {
        next.pre_focus_click = true;
        next.hold_ms = (next.hold_ms + 40).clamp(60, 450);
        reasons.push(format!("近期 {recent_missed} 次未抓起，啟用視窗喚醒並延長長壓至 {}ms", next.hold_ms));
    }

    // 3. 若近期標記為 DroppedEarly，放慢拖曳並延長末端停頓
    let recent_dropped = sessions
        .iter()
        .take(5)
        .filter(|s| s.user_tag == DragOutcomeTag::DroppedEarly)
        .count();
    if recent_dropped >= 2 {
        next.duration_ms = (next.duration_ms + 40).clamp(120, 650);
        next.settle_ms = (next.settle_ms + 20).clamp(40, 220);
        reasons.push(format!(
            "近期 {recent_dropped} 次半路掉落，延長拖曳 {}ms 與末端停頓 {}ms",
            next.duration_ms, next.settle_ms
        ));
    }

    if reasons.is_empty() {
        None
    } else {
        Some((next, reasons.join("；")))
    }
}
