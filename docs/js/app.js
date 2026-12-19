import { gridToBitboard } from './solver/bitboard.js';
import { BlockBlastSolver } from './solver/search.js';
import { BlockDetector } from './vision/block_detector.js';
import { BoardDetector } from './vision/board_detector.js';
import { autoCalibrateColors } from './vision/color_model.js';
import { RgbImage } from './vision/img.js';
import {
  createBlockShape,
  findShapeByCells,
  normalizeCells,
  quickPickShapes,
} from './vision/shapes.js';

const STORAGE_KEY = 'block_blast_region_profile_v1';

const solver = new BlockBlastSolver();
const boardDetector = new BoardDetector();
const blockDetector = new BlockDetector();

const state = {
  image: null,
  imageWidth: 0,
  imageHeight: 0,
  offscreenCanvas: document.createElement('canvas'),
  boardRatio: null,
  trayRatio: null,
  activeCalibMode: null, // 'board' | 'tray' | null
  dragStart: null,
  dragCurrent: null,
  boardGrid: Array.from({ length: 8 }, () => Array(8).fill(false)),
  trayShapes: [null, null, null],
  solutionPlan: null,
  viewMode: 'overview', // 'overview' | 0 | 1 | 2
  editingSlotIndex: 0,
  editorGrid: Array.from({ length: 5 }, () => Array(5).fill(false)),
};

const els = {
  fileInput: document.getElementById('image-file-input'),
  selectImageBtn: document.getElementById('select-image-btn'),
  stageUploadBtn: document.getElementById('stage-upload-btn'),
  pasteHintBtn: document.getElementById('paste-hint-btn'),
  autoDetectBtn: document.getElementById('auto-detect-btn'),
  modeBoardBtn: document.getElementById('mode-board-btn'),
  modeTrayBtn: document.getElementById('mode-tray-btn'),
  resetRegionsBtn: document.getElementById('reset-regions-btn'),
  dropZone: document.getElementById('drop-zone'),
  sourceCanvas: document.getElementById('source-canvas'),
  emptyHint: document.getElementById('empty-stage-hint'),
  calibStatus: document.getElementById('calibration-status'),
  regionCoords: document.getElementById('region-coords'),
  liveStatus: document.getElementById('live-status'),
  boardGrid: document.getElementById('board-grid'),
  traySlots: document.getElementById('tray-slots'),
  metricScore: document.getElementById('metric-score'),
  metricLines: document.getElementById('metric-lines'),
  metricTime: document.getElementById('metric-time'),
  metricOrder: document.getElementById('metric-order'),
  solveNowBtn: document.getElementById('solve-now-btn'),
  clearBoardBtn: document.getElementById('clear-board-btn'),
  clearTrayBtn: document.getElementById('clear-tray-btn'),
  viewOverviewBtn: document.getElementById('view-overview-btn'),
  viewStepBtns: [
    document.getElementById('view-step-0-btn'),
    document.getElementById('view-step-1-btn'),
    document.getElementById('view-step-2-btn'),
  ],
  dialog: document.getElementById('piece-editor-dialog'),
  dialogTitle: document.getElementById('piece-editor-title'),
  dialogCloseTop: document.getElementById('dialog-close-top'),
  editorGridEl: document.getElementById('editor-5x5-grid'),
  editorClearBtn: document.getElementById('editor-clear-btn'),
  editorRotateBtn: document.getElementById('editor-rotate-btn'),
  quickPickList: document.getElementById('quick-pick-list'),
};

function defaultRatiosForImage(imgW, imgH) {
  const w = 0.86;
  const squareH = imgH > 0 ? Math.min(0.65, (w * imgW) / imgH) : 0.45;
  const boardY = Math.max(0.05, Math.min(0.32, 0.23));
  const trayY = Math.min(0.82, boardY + squareH + 0.04);
  const trayH = Math.max(0.08, Math.min(0.22, 0.94 - trayY));
  return {
    boardRatio: { x: (1 - w) / 2, y: boardY, w, h: squareH },
    trayRatio: { x: 0.04, y: trayY, w: 0.92, h: trayH },
  };
}

function loadSavedRatios(imgW, imgH) {
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    if (raw) {
      const parsed = JSON.parse(raw);
      if (parsed.boardRatio && parsed.trayRatio) {
        state.boardRatio = parsed.boardRatio;
        state.trayRatio = parsed.trayRatio;
        return;
      }
    }
  } catch {
    // 忽略儲存區讀取失敗
  }
  const defaults = defaultRatiosForImage(imgW, imgH);
  state.boardRatio = defaults.boardRatio;
  state.trayRatio = defaults.trayRatio;
}

function saveRatios() {
  try {
    localStorage.setItem(
      STORAGE_KEY,
      JSON.stringify({
        boardRatio: state.boardRatio,
        trayRatio: state.trayRatio,
      })
    );
  } catch {
    // 忽略儲存區寫入失敗
  }
}

function ratioToPixels(ratio) {
  const x = Math.round(ratio.x * state.imageWidth);
  const y = Math.round(ratio.y * state.imageHeight);
  const w = Math.max(8, Math.round(ratio.w * state.imageWidth));
  const h = Math.max(8, Math.round(ratio.h * state.imageHeight));
  return { x, y, w, h };
}

function setStatus(msg) {
  els.liveStatus.textContent = msg;
}

function setCalibMode(mode) {
  state.activeCalibMode = state.activeCalibMode === mode ? null : mode;
  els.modeBoardBtn.setAttribute('aria-pressed', String(state.activeCalibMode === 'board'));
  els.modeTrayBtn.setAttribute('aria-pressed', String(state.activeCalibMode === 'tray'));
  els.sourceCanvas.classList.toggle('calibrating', Boolean(state.activeCalibMode));
  if (state.activeCalibMode === 'board') {
    els.calibStatus.textContent = '請在圖片上拖曳框選 8×8 棋盤範圍';
  } else if (state.activeCalibMode === 'tray') {
    els.calibStatus.textContent = '請在圖片上拖曳框選下方三個待放方塊區';
  } else if (state.image) {
    els.calibStatus.textContent = `已載入 ${state.imageWidth}×${state.imageHeight}`;
  }
}

function updateRegionCoordsText() {
  if (!state.image || !state.boardRatio || !state.trayRatio) {
    els.regionCoords.textContent = '棋盤: -- | 槽位: --';
    return;
  }
  const b = ratioToPixels(state.boardRatio);
  const t = ratioToPixels(state.trayRatio);
  els.regionCoords.textContent = `棋盤: ${b.w}×${b.h} | 槽位: ${t.w}×${t.h}`;
}

function renderSourceCanvas() {
  if (!state.image) {
    els.sourceCanvas.hidden = true;
    els.emptyHint.hidden = false;
    return;
  }
  els.sourceCanvas.hidden = false;
  els.emptyHint.hidden = true;

  const canvas = els.sourceCanvas;
  canvas.width = state.imageWidth;
  canvas.height = state.imageHeight;
  const ctx = canvas.getContext('2d');
  ctx.clearRect(0, 0, canvas.width, canvas.height);
  ctx.drawImage(state.image, 0, 0);

  const lineUnit = Math.max(2, Math.round(Math.min(canvas.width, canvas.height) / 320));
  const fontSize = Math.max(14, Math.round(canvas.width / 36));
  ctx.font = `700 ${fontSize}px ui-monospace, Consolas, monospace`;

  const drawBox = (ratio, color, label, showGrid) => {
    if (!ratio) return;
    const { x, y, w, h } = ratioToPixels(ratio);
    ctx.strokeStyle = color;
    ctx.lineWidth = lineUnit;
    ctx.strokeRect(x, y, w, h);

    if (showGrid) {
      ctx.save();
      ctx.strokeStyle = color;
      ctx.globalAlpha = 0.4;
      ctx.lineWidth = Math.max(1, Math.floor(lineUnit / 2));
      for (let i = 1; i < 8; i++) {
        const gx = x + (w * i) / 8;
        const gy = y + (h * i) / 8;
        ctx.beginPath();
        ctx.moveTo(gx, y);
        ctx.lineTo(gx, y + h);
        ctx.moveTo(x, gy);
        ctx.lineTo(x + w, gy);
        ctx.stroke();
      }
      ctx.restore();
    }

    const padX = 6;
    const padY = 4;
    const textW = ctx.measureText(label).width;
    const tagH = fontSize + padY * 2;
    const tagY = y - tagH >= 0 ? y - tagH : y;
    ctx.fillStyle = color;
    ctx.fillRect(x, tagY, textW + padX * 2, tagH);
    ctx.fillStyle = '#ffffff';
    ctx.fillText(label, x + padX, tagY + fontSize);
  };

  drawBox(state.boardRatio, '#d94e1f', '8×8 棋盤', true);
  drawBox(state.trayRatio, '#0f766e', '3 槽位', false);

  if (state.dragStart && state.dragCurrent && state.activeCalibMode) {
    const rx = Math.min(state.dragStart.x, state.dragCurrent.x);
    const ry = Math.min(state.dragStart.y, state.dragCurrent.y);
    const rw = Math.abs(state.dragCurrent.x - state.dragStart.x);
    const rh = Math.abs(state.dragCurrent.y - state.dragStart.y);
    ctx.strokeStyle = '#eab308';
    ctx.lineWidth = lineUnit + 1;
    ctx.setLineDash([8, 4]);
    ctx.strokeRect(rx, ry, rw, rh);
    ctx.setLineDash([]);
  }

  updateRegionCoordsText();
}

function runVisionAndSolve() {
  if (!state.image || !state.boardRatio || !state.trayRatio) return;

  const offCtx = state.offscreenCanvas.getContext('2d', { willReadFrequently: true });
  const imgData = offCtx.getImageData(0, 0, state.imageWidth, state.imageHeight);
  const rgba = imgData.data;

  const b = ratioToPixels(state.boardRatio);
  const t = ratioToPixels(state.trayRatio);

  const boardRgb = RgbImage.fromRgbaCrop(
    rgba,
    state.imageWidth,
    state.imageHeight,
    b.x,
    b.y,
    b.x + b.w,
    b.y + b.h
  );
  const trayRgb = RgbImage.fromRgbaCrop(
    rgba,
    state.imageWidth,
    state.imageHeight,
    t.x,
    t.y,
    t.x + t.w,
    t.y + t.h
  );

  const colors = autoCalibrateColors(boardRgb, trayRgb, 0.48);
  const boardRes = boardDetector.detect(boardRgb, colors);
  const boardCellPx = b.w / 8.0;
  const trayRes = blockDetector.detectTray(trayRgb, colors, boardCellPx);

  state.boardGrid = boardRes.grid;
  state.trayShapes = trayRes;
  runSolver();
  renderTraySlots();
}

function runSolver() {
  const boardBits = gridToBitboard(state.boardGrid);
  const activeCount = state.trayShapes.filter((s) => s && s.size > 0).length;

  if (activeCount === 0) {
    state.solutionPlan = null;
    updateMetrics(null);
    renderBoardGrid();
    setStatus('目前無待放方塊，請點擊下方槽位手動指定或重新辨識。');
    return;
  }

  const plan = solver.solve(boardBits, state.trayShapes);
  state.solutionPlan = plan;
  if (typeof state.viewMode === 'number' && (!plan || state.viewMode >= plan.steps.length)) {
    state.viewMode = 'overview';
  }
  updateViewButtons();
  updateMetrics(plan);
  renderBoardGrid();

  if (plan) {
    const clearText =
      plan.totalLinesCleared > 0 ? `預計消除 ${plan.totalLinesCleared} 行` : '本輪維持佈局（無消除）';
    setStatus(`求解完成：${clearText}，耗時 ${plan.elapsedMs.toFixed(1)} ms。`);
  } else {
    setStatus('無可行放置方案：請確認棋盤或方塊辨識是否需要手動微調。');
  }
}

function updateMetrics(plan) {
  if (!plan) {
    els.metricScore.textContent = '--';
    els.metricLines.textContent = '--';
    els.metricTime.textContent = '--';
    els.metricOrder.textContent = '--';
    return;
  }
  const comboText = plan.comboSteps > 0 ? ` / ${plan.comboSteps} Combo` : '';
  els.metricScore.textContent = `${plan.score.toFixed(1)}${comboText}`;
  els.metricLines.textContent = plan.isAllClear
    ? `${plan.totalLinesCleared} 行（全清！）`
    : `${plan.totalLinesCleared} 行`;
  els.metricTime.textContent = `${plan.elapsedMs.toFixed(1)} ms`;
  els.metricOrder.textContent = plan.steps
    .map((s, idx) => `#${idx + 1} 槽${s.slotIndex >= 0 ? s.slotIndex + 1 : '?'}(${s.shape.name})`)
    .join(' → ');
}

function updateViewButtons() {
  els.viewOverviewBtn.setAttribute('aria-pressed', String(state.viewMode === 'overview'));
  const stepCount = state.solutionPlan ? state.solutionPlan.steps.length : 0;
  els.viewStepBtns.forEach((btn, idx) => {
    btn.disabled = idx >= stepCount;
    btn.setAttribute('aria-pressed', String(state.viewMode === idx));
  });
}

function buildBoardGridDom() {
  els.boardGrid.innerHTML = '';
  for (let r = 0; r < 8; r++) {
    for (let c = 0; c < 8; c++) {
      const btn = document.createElement('button');
      btn.type = 'button';
      btn.className = 'board-cell';
      btn.dataset.row = String(r);
      btn.dataset.col = String(c);
      btn.setAttribute('aria-label', `第 ${r + 1} 列第 ${c + 1} 行`);
      btn.addEventListener('click', () => {
        state.boardGrid[r][c] = !state.boardGrid[r][c];
        runSolver();
      });
      els.boardGrid.appendChild(btn);
    }
  }
}

function renderBoardGrid() {
  const cells = els.boardGrid.children;
  const plan = state.solutionPlan;

  let baseGrid = state.boardGrid;
  const overlayMap = new Map();
  const clearRows = new Set();
  const clearCols = new Set();

  if (plan) {
    if (state.viewMode === 'overview') {
      plan.steps.forEach((step, idx) => {
        for (const [dr, dc] of step.shape.cells) {
          const key = `${step.row + dr},${step.col + dc}`;
          if (!overlayMap.has(key)) {
            overlayMap.set(key, idx + 1);
          }
        }
      });
    } else if (typeof state.viewMode === 'number' && plan.steps[state.viewMode]) {
      const step = plan.steps[state.viewMode];
      baseGrid = Array.from({ length: 8 }, (_, r) =>
        Array.from({ length: 8 }, (_, c) => ((step.boardBefore >> BigInt(r * 8 + c)) & 1n) !== 0n)
      );
      for (const [dr, dc] of step.shape.cells) {
        overlayMap.set(`${step.row + dr},${step.col + dc}`, state.viewMode + 1);
      }
      step.clearedRows.forEach((r) => clearRows.add(r));
      step.clearedCols.forEach((c) => clearCols.add(c));
    }
  }

  for (let i = 0; i < cells.length; i++) {
    const btn = cells[i];
    const r = Number(btn.dataset.row);
    const c = Number(btn.dataset.col);
    const stepNum = overlayMap.get(`${r},${c}`);
    const isOccupied = baseGrid[r][c];
    const willClear = clearRows.has(r) || clearCols.has(c);

    btn.className = 'board-cell';
    btn.textContent = '';
    if (stepNum) {
      btn.classList.add(`step-${stepNum}`);
      btn.textContent = String(stepNum);
      btn.setAttribute('aria-pressed', 'true');
    } else if (isOccupied) {
      btn.classList.add('occupied');
      btn.setAttribute('aria-pressed', 'true');
    } else {
      btn.setAttribute('aria-pressed', 'false');
    }

    if (willClear) {
      btn.classList.add('will-clear');
    }
  }
}

function createMiniPreviewGrid(shape) {
  const wrap = document.createElement('div');
  wrap.className = 'slot-preview-grid';
  if (!shape || shape.size === 0) {
    wrap.textContent = '（空）';
    return wrap;
  }
  const cols = Math.max(1, shape.width);
  const rows = Math.max(1, shape.height);
  wrap.style.gridTemplateColumns = `repeat(${cols}, 12px)`;
  const filledSet = new Set(shape.cells.map(([r, c]) => `${r},${c}`));
  for (let r = 0; r < rows; r++) {
    for (let c = 0; c < cols; c++) {
      const cell = document.createElement('span');
      cell.className = filledSet.has(`${r},${c}`) ? 'mini-cell filled' : 'mini-cell';
      wrap.appendChild(cell);
    }
  }
  return wrap;
}

function renderTraySlots() {
  els.traySlots.innerHTML = '';
  for (let i = 0; i < 3; i++) {
    const shape = state.trayShapes[i];
    const btn = document.createElement('button');
    btn.type = 'button';
    btn.className = 'slot-btn';
    btn.setAttribute(
      'aria-label',
      `編輯槽位 ${i + 1}，目前為 ${shape ? shape.name : '空'}`
    );

    const label = document.createElement('span');
    label.className = 'slot-label';
    label.textContent = `槽位 ${i + 1}`;

    const preview = createMiniPreviewGrid(shape);

    const meta = document.createElement('span');
    meta.className = 'slot-meta';
    meta.textContent = shape
      ? `${shape.name} (${Math.round(shape.confidence * 100)}%)`
      : '點擊新增';

    btn.append(label, preview, meta);
    btn.addEventListener('click', () => openPieceEditor(i));
    els.traySlots.appendChild(btn);
  }
}

function renderEditor5x5() {
  els.editorGridEl.innerHTML = '';
  for (let r = 0; r < 5; r++) {
    for (let c = 0; c < 5; c++) {
      const cellBtn = document.createElement('button');
      cellBtn.type = 'button';
      cellBtn.className = state.editorGrid[r][c] ? 'editor-cell filled' : 'editor-cell';
      cellBtn.setAttribute('aria-label', `編輯格 ${r + 1},${c + 1}`);
      cellBtn.setAttribute('aria-pressed', String(state.editorGrid[r][c]));
      cellBtn.addEventListener('click', () => {
        state.editorGrid[r][c] = !state.editorGrid[r][c];
        renderEditor5x5();
      });
      els.editorGridEl.appendChild(cellBtn);
    }
  }
}

function loadShapeIntoEditor(shape) {
  state.editorGrid = Array.from({ length: 5 }, () => Array(5).fill(false));
  if (shape && shape.cells) {
    for (const [r, c] of shape.cells) {
      if (r >= 0 && r < 5 && c >= 0 && c < 5) {
        state.editorGrid[r][c] = true;
      }
    }
  }
  renderEditor5x5();
}

function buildQuickPickButtons() {
  els.quickPickList.innerHTML = '';
  for (const shape of quickPickShapes()) {
    const btn = document.createElement('button');
    btn.type = 'button';
    btn.className = 'quick-btn';
    btn.append(createMiniPreviewGrid(shape));
    const nameEl = document.createElement('span');
    nameEl.textContent = shape.name;
    btn.appendChild(nameEl);
    btn.addEventListener('click', () => loadShapeIntoEditor(shape));
    els.quickPickList.appendChild(btn);
  }
}

function openPieceEditor(slotIdx) {
  state.editingSlotIndex = slotIdx;
  els.dialogTitle.textContent = `編輯槽位 ${slotIdx + 1} 方塊`;
  loadShapeIntoEditor(state.trayShapes[slotIdx]);
  els.dialog.showModal();
}

function loadImageFile(file) {
  if (!file || !file.type.startsWith('image/')) {
    setStatus('請選擇有效的圖片檔案（PNG / JPG / WebP）。');
    return;
  }
  const url = URL.createObjectURL(file);
  const img = new Image();
  img.onload = () => {
    URL.revokeObjectURL(url);
    state.image = img;
    state.imageWidth = img.naturalWidth;
    state.imageHeight = img.naturalHeight;
    state.offscreenCanvas.width = state.imageWidth;
    state.offscreenCanvas.height = state.imageHeight;
    const offCtx = state.offscreenCanvas.getContext('2d', { willReadFrequently: true });
    offCtx.drawImage(img, 0, 0);

    loadSavedRatios(state.imageWidth, state.imageHeight);
    els.autoDetectBtn.disabled = false;
    els.calibStatus.textContent = `已載入 ${state.imageWidth}×${state.imageHeight}`;
    renderSourceCanvas();
    runVisionAndSolve();
  };
  img.onerror = () => {
    URL.revokeObjectURL(url);
    setStatus('圖片讀取失敗，請更換圖片再試。');
  };
  img.src = url;
}

function getCanvasPoint(evt) {
  const rect = els.sourceCanvas.getBoundingClientRect();
  const scaleX = els.sourceCanvas.width / Math.max(1, rect.width);
  const scaleY = els.sourceCanvas.height / Math.max(1, rect.height);
  return {
    x: Math.max(0, Math.min(state.imageWidth, (evt.clientX - rect.left) * scaleX)),
    y: Math.max(0, Math.min(state.imageHeight, (evt.clientY - rect.top) * scaleY)),
  };
}

async function pasteFromClipboard() {
  if (navigator.clipboard && typeof navigator.clipboard.read === 'function') {
    try {
      const items = await navigator.clipboard.read();
      for (const item of items) {
        const imageType = item.types.find((t) => t.startsWith('image/'));
        if (imageType) {
          const blob = await item.getType(imageType);
          loadImageFile(blob);
          return;
        }
      }
      setStatus('剪貼簿中沒有圖片，請先截圖後再按貼上或直接 Ctrl+V。');
      return;
    } catch {
      // 權限被拒或瀏覽器限制時，回退提示快捷鍵貼上
    }
  }
  setStatus('請直接按 Ctrl+V（或 Cmd+V）貼上剪貼簿中的遊戲截圖。');
}

function wireEvents() {
  const triggerFilePicker = () => {
    els.fileInput.click();
  };

  els.selectImageBtn?.addEventListener('click', triggerFilePicker);
  els.stageUploadBtn?.addEventListener('click', (e) => {
    e.stopPropagation();
    triggerFilePicker();
  });

  els.emptyHint.addEventListener('click', triggerFilePicker);
  els.dropZone.addEventListener('keydown', (e) => {
    if (!state.image && (e.key === 'Enter' || e.key === ' ')) {
      e.preventDefault();
      triggerFilePicker();
    }
  });

  els.fileInput.addEventListener('change', (e) => {
    const file = e.target.files?.[0];
    if (file) loadImageFile(file);
    e.target.value = '';
  });

  els.pasteHintBtn.addEventListener('click', () => {
    void pasteFromClipboard();
  });

  window.addEventListener('paste', (e) => {
    const items = e.clipboardData?.items;
    if (!items) return;
    for (const item of items) {
      if (item.type.startsWith('image/')) {
        const file = item.getAsFile();
        if (file) {
          loadImageFile(file);
          break;
        }
      }
    }
  });

  els.dropZone.addEventListener('dragover', (e) => {
    e.preventDefault();
    els.dropZone.classList.add('drag-over');
  });
  els.dropZone.addEventListener('dragleave', () => {
    els.dropZone.classList.remove('drag-over');
  });
  els.dropZone.addEventListener('drop', (e) => {
    e.preventDefault();
    els.dropZone.classList.remove('drag-over');
    const file = e.dataTransfer?.files?.[0];
    if (file) loadImageFile(file);
  });

  els.modeBoardBtn.addEventListener('click', () => setCalibMode('board'));
  els.modeTrayBtn.addEventListener('click', () => setCalibMode('tray'));
  els.resetRegionsBtn.addEventListener('click', () => {
    if (!state.image) return;
    const defaults = defaultRatiosForImage(state.imageWidth, state.imageHeight);
    state.boardRatio = defaults.boardRatio;
    state.trayRatio = defaults.trayRatio;
    saveRatios();
    renderSourceCanvas();
    runVisionAndSolve();
  });

  els.autoDetectBtn.addEventListener('click', runVisionAndSolve);

  els.sourceCanvas.addEventListener('pointerdown', (e) => {
    if (!state.image || !state.activeCalibMode) return;
    els.sourceCanvas.setPointerCapture(e.pointerId);
    const pt = getCanvasPoint(e);
    state.dragStart = pt;
    state.dragCurrent = pt;
    renderSourceCanvas();
  });

  els.sourceCanvas.addEventListener('pointermove', (e) => {
    if (!state.dragStart) return;
    state.dragCurrent = getCanvasPoint(e);
    renderSourceCanvas();
  });

  els.sourceCanvas.addEventListener('pointerup', (e) => {
    if (!state.dragStart || !state.dragCurrent) return;
    const p0 = state.dragStart;
    const p1 = getCanvasPoint(e);
    state.dragStart = null;
    state.dragCurrent = null;

    const x = Math.min(p0.x, p1.x);
    const y = Math.min(p0.y, p1.y);
    const w = Math.abs(p1.x - p0.x);
    const h = Math.abs(p1.y - p0.y);

    if (w >= 16 && h >= 16) {
      const ratio = {
        x: x / state.imageWidth,
        y: y / state.imageHeight,
        w: w / state.imageWidth,
        h: h / state.imageHeight,
      };
      if (state.activeCalibMode === 'board') {
        state.boardRatio = ratio;
      } else if (state.activeCalibMode === 'tray') {
        state.trayRatio = ratio;
      }
      saveRatios();
      setCalibMode(null);
      renderSourceCanvas();
      runVisionAndSolve();
    } else {
      renderSourceCanvas();
    }
  });

  els.viewOverviewBtn.addEventListener('click', () => {
    state.viewMode = 'overview';
    updateViewButtons();
    renderBoardGrid();
  });
  els.viewStepBtns.forEach((btn, idx) => {
    btn.addEventListener('click', () => {
      state.viewMode = idx;
      updateViewButtons();
      renderBoardGrid();
    });
  });

  els.solveNowBtn.addEventListener('click', runSolver);
  els.clearBoardBtn.addEventListener('click', () => {
    state.boardGrid = Array.from({ length: 8 }, () => Array(8).fill(false));
    runSolver();
  });
  els.clearTrayBtn.addEventListener('click', () => {
    state.trayShapes = [null, null, null];
    renderTraySlots();
    runSolver();
  });

  els.dialogCloseTop.addEventListener('click', () => els.dialog.close('cancel'));

  els.editorClearBtn.addEventListener('click', () => {
    state.editorGrid = Array.from({ length: 5 }, () => Array(5).fill(false));
    renderEditor5x5();
  });

  els.editorRotateBtn.addEventListener('click', () => {
    const cells = [];
    for (let r = 0; r < 5; r++) {
      for (let c = 0; c < 5; c++) {
        if (state.editorGrid[r][c]) cells.push([c, -r]);
      }
    }
    const norm = normalizeCells(cells);
    loadShapeIntoEditor({ cells: norm });
  });

  els.dialog.addEventListener('close', () => {
    const action = els.dialog.returnValue;
    els.dialog.returnValue = '';
    if (action !== 'apply') return;

    const cells = [];
    for (let r = 0; r < 5; r++) {
      for (let c = 0; c < 5; c++) {
        if (state.editorGrid[r][c]) cells.push([r, c]);
      }
    }
    if (cells.length === 0) {
      state.trayShapes[state.editingSlotIndex] = null;
    } else {
      const matched = findShapeByCells(cells);
      state.trayShapes[state.editingSlotIndex] = createBlockShape(
        matched.name,
        matched.cells,
        1.0,
        state.editingSlotIndex
      );
    }
    renderTraySlots();
    runSolver();
  });

  // Safari fallback for <dialog closedby="any">
  if (!('closedBy' in HTMLDialogElement.prototype)) {
    const outside = (e, dlg) => {
      const r = dlg.getBoundingClientRect();
      return e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom;
    };
    let pressedOutside = false;
    els.dialog.addEventListener('pointerdown', (e) => {
      pressedOutside = outside(e, els.dialog);
    });
    els.dialog.addEventListener('pointerup', (e) => {
      if (pressedOutside && outside(e, els.dialog)) {
        els.dialog.close('cancel');
      }
    });
  }
}

buildBoardGridDom();
buildQuickPickButtons();
renderBoardGrid();
renderTraySlots();
updateViewButtons();
wireEvents();
