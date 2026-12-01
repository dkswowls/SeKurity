#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""
puzzle_animation.py — client.rs(A*) 결과가 만드는 퍼즐 풀림 과정을 애니메이션으로 보여줍니다.

퍼즐 모델 (src/server.rs 그대로):
  * 3x3 그리드, state = 9개 값, state[i] = i번째(row-major) 셀에 있는 타일
  * 값 0 = 빈칸(blank) 타일. 인접 셀과 스왑해서 이동 (위/아래/좌/우, 벽 없음)
  * 타일 값 v → assets/<v>번.jpg
  * 휴리스틱 = 목표와 안 맞는 셀의 개수 (misplaced tiles)

사용법:
  python3 puzzle_animation.py                     # 자동: /tmp/client.log 등 client 결과 탐색
  python3 puzzle_animation.py <client.log 경로>    # 특정 로그에서 경로 파싱
  cat client.log | python3 puzzle_animation.py --stdin
  옵션: --out FILE --speed 2 --loop --no-open
  ※ client 결과는 `bash run_and_animate.sh` 로 server→client 를 먼저 실행해 얻습니다.

출력:
  puzzle_animation.html (셀프컨테이닝 — 타일 이미지가 base64로 내장됨)
  브라우저에서 자동으로 슬라이드 애니메이션이 재생됩니다.
"""

import argparse
import base64
import re
import sys
import webbrowser
from pathlib import Path

# ---------------------------------------------------------------------------
# 문제 정의 — src/client.rs 로부터 자동 파싱 (하드코딩 없음)
# client.rs 가 바뀌면 재실행 시 자동으로 반영됩니다.
# ---------------------------------------------------------------------------
BLANK = 0  # server.rs: is_zero = state[i].eq(zero) → 0이 blank

PROJECT_ROOT = Path(__file__).resolve().parent
ASSETS_DIR = PROJECT_ROOT / "assets"
CLIENT_RS = PROJECT_ROOT / "src" / "client.rs"

# 자동 탐색할 client 로그 후보 (run_test.sh 가 쓰는 위치 포함)
CANDIDATE_LOGS = [
    "/tmp/client.log",
    str(PROJECT_ROOT / "run_client.log"),
    str(PROJECT_ROOT / "client.log"),
]

PATH_LINE_RE = re.compile(r"^\s*(\d+)\s*,\s*\[([^\]]+)\]\s*$")

# client.rs 의 `let start_point: Vec<i8> = vec![...]` / `desti_point` 파싱
POINT_RE = re.compile(
    r"let\s+(start_point|desti_point)\s*:\s*Vec<i8>\s*=\s*vec!\[([^\]]*)\]")


def parse_start_goal_from_client_rs():
    """src/client.rs 에서 start/goal 을 직접 읽음. (값이 바뀌어도 수동 동기화 불필요)

    (start, goal) 반환 — 파싱 실패 시 각각 None.
    """
    try:
        text = CLIENT_RS.read_text(encoding="utf-8", errors="replace")
    except OSError:
        return None, None
    start = goal = None
    for m in POINT_RE.finditer(text):
        try:
            vals = [int(x) for x in m.group(2).split(",") if x.strip() != ""]
        except ValueError:
            continue
        if len(vals) == 9:
            if m.group(1) == "start_point":
                start = vals
            else:
                goal = vals
    return start, goal


# ---------------------------------------------------------------------------
# 1) client.rs 결과 파싱
# ---------------------------------------------------------------------------
def parse_path(text: str):
    """client.rs 출력에서 `N, [v0, ..., v8]` 라인들을 뽑아서 정렬된 경로로 반환."""
    found = []
    for line in text.splitlines():
        m = PATH_LINE_RE.match(line)
        if not m:
            continue
        idx = int(m.group(1))
        try:
            vals = [int(x) for x in m.group(2).split(",") if x.strip() != ""]
        except ValueError:
            continue
        if len(vals) == 9:
            found.append((idx, vals))
    if not found:
        return None
    found.sort(key=lambda p: p[0])
    return [vals for _, vals in found]


def load_path_from_log(path_str: str):
    try:
        text = Path(path_str).read_text(encoding="utf-8", errors="replace")
    except OSError as e:
        print(f"  ✗ 로그 읽기 실패: {path_str} ({e})")
        return None
    path = parse_path(text)
    if path is None:
        print(f"  ✗ 로그에 경로(N, [...]) 라인이 없습니다: {path_str}")
    return path


# client 로그의 `⏱ Total running time : 333.37s`
RUNTIME_RE = re.compile(r"Total running time\s*:\s*([0-9]+(?:\.[0-9]+)?)\s*s")


def parse_client_runtime(text: str):
    """client 실행 소요시간(초) — client 로그에서. 없으면 None."""
    m = RUNTIME_RE.search(text)
    return float(m.group(1)) if m else None


def runtime_from_file(path_str: str):
    try:
        return parse_client_runtime(Path(path_str).read_text(encoding="utf-8", errors="replace"))
    except OSError:
        return None


# ---------------------------------------------------------------------------
# 2) 경로 검증 (연속 상태가 모두 합법적인 blank 스왑인지)
# ---------------------------------------------------------------------------
def is_valid_step(prev, cur):
    diffs = [i for i in range(9) if prev[i] != cur[i]]
    if len(diffs) != 2:
        return False
    a, b = diffs
    if abs(a - b) == 1:          # 좌/우: 행 끝(우측) 감돌기 금지
        if min(a, b) % 3 == 2:
            return False
    elif abs(a - b) != 3:        # 위/아래
        return False
    # blank(0)가 두 셀 중 하나에 있어야 함
    return prev[a] == BLANK or prev[b] == BLANK


def validate_path(path, start, goal):
    problems = []
    if path[0] != start:
        problems.append(f"첫 상태가 start 가 아닙니다: {path[0]} (기대: {start})")
    if path[-1] != goal:
        problems.append(f"마지막 상태가 goal 이 아닙니다: {path[-1]} (기대: {goal})")
    for k in range(len(path) - 1):
        if not is_valid_step(path[k], path[k + 1]):
            problems.append(f"step {k} → {k+1}: 무효한 이동 {path[k]} → {path[k+1]}")
    return problems


# ---------------------------------------------------------------------------
# 4) assets 로드 (base64)
# ---------------------------------------------------------------------------
def load_tile_uris(path_states):
    """타일 값 v → assets/<v>번.jpg 의 base64 data URI. (값 → URI) 맵 반환."""
    values = sorted({v for state in path_states for v in state})
    by_value = {}
    for v in values:
        f = ASSETS_DIR / f"{v}번.jpg"
        if not f.is_file():
            raise SystemExit(
                f"  ✗ assets/{v}번.jpg 를 찾을 수 없습니다 — state 값 {v}에 해당하는 이미지가 없습니다.")
        b64 = base64.b64encode(f.read_bytes()).decode("ascii")
        by_value[v] = f"data:image/jpeg;base64,{b64}"
    return by_value


# ---------------------------------------------------------------------------
# 5) 터미널 미리보기
# ---------------------------------------------------------------------------
def print_board(state, title):
    print(f"  {title}")
    for r in range(3):
        print("     " + "   ".join(f"{v:2d}" for v in state[r * 3:(r + 1) * 3]))



# ---------------------------------------------------------------------------
# 6) HTML 애니메이션 템플릿 (JS 포함, self-contained)
# ---------------------------------------------------------------------------
HTML_TEMPLATE_PART1 = r"""<!DOCTYPE html>
<html lang="ko">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>TFHE A* 8-Puzzle — client.rs 결과 애니메이션</title>
<style>
  html, body { margin:0; padding:0; background:#0b0f16; color:#dfe7f3;
    font-family:"Segoe UI","Malgun Gothic","Apple SD Gothic Neo",sans-serif; }
  #wrap { display:flex; flex-direction:column; align-items:center; padding-top:16px; }
  h1 { font-size:17px; font-weight:600; margin:0 0 12px; color:#9fd0ff; letter-spacing:.4px; }
  #btnrow { margin-bottom: 14px; }
  #btn { font-size:16px; font-weight:700; letter-spacing:.5px;
         padding:10px 36px; border-radius:10px; border:1px solid #3b82f6;
         background:#1d4ed8; color:#eaf2ff; cursor:pointer; }
  #btn:hover { background:#2563eb; }
  canvas { border-radius:14px; cursor:pointer; }
  #main { display:flex; gap:16px; align-items:flex-start; }
  #left { display:flex; flex-direction:column; align-items:center; }
  #summary { width:216px; }
  .panel { background:#151b28; border:1px solid #263149; border-radius:14px; padding:14px 16px; }
  .ptitle { font-size:13px; font-weight:700; letter-spacing:1px; color:#9fd0ff; margin-bottom:10px; }
  .plabel { font-size:12px; color:#8fa3c2; margin:10px 0 4px; }
  .grid { display:grid; grid-template-columns:repeat(3, 56px); gap:4px; }
  .grid img { width:56px; height:56px; border-radius:8px; display:block; border:1px solid #263149; }
  .stats { margin-top:12px; border-top:1px solid #263149; padding-top:10px; }
  .stats div { display:flex; justify-content:space-between; font-size:12.5px; color:#8fa3c2; margin:5px 0; }
  .stats b { color:#dbe8ff; font-weight:600; }
  #hint { margin-top:10px; font-size:12.5px; color:#7f8ea6; }
  kbd { background:#1d2534; border:1px solid #35415a; border-radius:4px;
        padding:1px 6px; font-size:11px; color:#aebad0; }
</style>
</head>
<body>
<div id="wrap">
  <h1>🔐 TFHE A* 8-Puzzle — client.rs 결과 애니메이션</h1>
  <div id="main">
    <div id="left">
      <div id="btnrow"><button id="btn" type="button">▶ START</button></div>
      <canvas id="cv"></canvas>
    </div>
    <div id="summary">__SUMMARY__</div>
  </div>
  <div id="hint">
    <kbd>START 버튼 / Space</kbd> 재생·일정 &nbsp; <kbd>R</kbd> 처음부터 &nbsp;
    <kbd>→</kbd> 한 칸 &nbsp; <kbd>+/−</kbd> 속도 &nbsp; <kbd>L</kbd> 루프
  </div>
</div>
<script>
"use strict";
// ====== puzzle_animation.py 이 주입한 데이터 ======
const PATH  = __PATH__;                 // start → goal, 9개 값 상태 목록
const TILES = __TILES__;                // TILES[v] = 값 v 의 타일 이미지 (data URI)
let   LOOP  = __LOOP__;
let   SPEED = __SPEED__;

// ====== canvas (HiDPI 대응) ======
const N = 3, CELL = 132, PAD = 14;
const BOARD = N * CELL + 2 * PAD;
const MX = 26, TOP = 92, BOT = 88;
const W = BOARD + 2 * MX, H = TOP + BOARD + BOT;
const TILE = CELL - 24;
const DPR = Math.max(1, window.devicePixelRatio || 1);
const cv = document.getElementById("cv");
cv.width = W * DPR; cv.height = H * DPR;
cv.style.width = W + "px"; cv.style.height = H + "px";
const ctx = cv.getContext("2d");
ctx.scale(DPR, DPR);

const IMG = new Array(TILES.length);
function loadImages(){
  return Promise.all(TILES.map((src, i) => new Promise(res => {
    const im = new Image();
    im.onload  = () => { IMG[i] = im; res(); };
    im.onerror = () => { IMG[i] = null; res(); };
    im.src = src;
  })));
}

// ====== helpers ======
const cx = i => MX + PAD + (i % 3) * CELL + CELL / 2;
const cy = i => TOP + PAD + Math.floor(i / 3) * CELL + CELL / 2;
const lerp = (a, b, t) => a + (b - a) * t;
const ease = t => (t < 0.5 ? 4 * t * t * t : 1 - Math.pow(-2 * t + 2, 3) / 2);

function rr(x, y, w, h, r){
  ctx.beginPath();
  ctx.moveTo(x + r, y);
  ctx.arcTo(x + w, y, x + w, y + h, r);
  ctx.arcTo(x + w, y + h, x, y + h, r);
  ctx.arcTo(x, y + h, x, y, r);
  ctx.arcTo(x, y, x + w, y, r);
  ctx.closePath();
}

const TOTAL = PATH.length - 1;
let si = 0, t = 0, playing = false, finished = (TOTAL === 0), finishAt = 0;
const BASE_MS = 520;   // 한 이동당 기본 ms — 조금 더 천천히
let last = performance.now();

// 연속 상태 사이의 이동 셀 2개 (blank + 인접)
function stepCells(k){
  const a = PATH[k], b = PATH[k + 1], d = [];
  for (let i = 0; i < 9; i++) if (a[i] !== b[i]) d.push(i);
  return d.length === 2 ? d : null;
}

function drawTile(x, y, v){
  const im = IMG[v];
  ctx.save();
  ctx.shadowColor = "rgba(0,0,0,0.5)";
  ctx.shadowBlur = 9; ctx.shadowOffsetY = 3;
  rr(x - TILE / 2, y - TILE / 2, TILE, TILE, 12);
  if (im){
    ctx.clip();
    ctx.drawImage(im, x - TILE / 2, y - TILE / 2, TILE, TILE);
  } else {
    ctx.fillStyle = "#3a4a6b"; ctx.fill();
    ctx.shadowBlur = 0; ctx.shadowOffsetY = 0;
    ctx.fillStyle = "#dfe9ff";
    ctx.font = "600 34px sans-serif";
    ctx.textAlign = "center"; ctx.textBaseline = "middle";
    ctx.fillText(String(v), x, y + 2);
  }
  ctx.restore();
}
"""




HTML_TEMPLATE_PART2 = r"""
function draw(now){
  ctx.clearRect(0, 0, W, H);
  ctx.fillStyle = "#151b28";
  rr(5, 5, W - 10, H - 10, 18); ctx.fill();

  const from = PATH[Math.min(si, TOTAL)];
  const cells = (si < TOTAL) ? stepCells(si) : null;
  const e = cells ? ease(Math.max(0, Math.min(t, 1))) : 0;

  // ---- 헤더 ----
  ctx.textBaseline = "alphabetic";
  ctx.textAlign = "left";
  ctx.fillStyle = "#8fa3c2"; ctx.font = "13px sans-serif";
  ctx.fillText("path length : " + TOTAL + " moves", MX + 4, 34);
  ctx.textAlign = "right";
  ctx.fillText("speed " + SPEED.toFixed(2) + "x" + (LOOP ? "  ·  loop" : ""), W - MX - 4, 34);
  ctx.textAlign = "center";
  ctx.fillStyle = finished ? "#ffd75e" : "#dbe8ff";
  ctx.font = "600 17px sans-serif";
  ctx.fillText(finished ? "SOLVED" : ("step " + si + " / " + TOTAL), W / 2, 36);

  // ---- 진행 바 ----
  const pw = BOARD, px = MX + PAD, py = 56;
  const prog = TOTAL === 0 ? 1 : Math.min(1, (si + Math.min(t, 1)) / TOTAL);
  ctx.fillStyle = "#232d44"; rr(px, py, pw, 7, 3.5); ctx.fill();
  if (prog > 0.001){
    ctx.fillStyle = finished ? "#ffd75e" : "#5aa2ff";
    rr(px, py, Math.max(7, pw * prog), 7, 3.5); ctx.fill();
  }

  // ---- 보드 ----
  ctx.fillStyle = "#0d1220";
  rr(MX, TOP, BOARD, BOARD, 14); ctx.fill();
  if (finished){
    ctx.strokeStyle = "rgba(255,215,94," + (0.45 + 0.35 * Math.sin(now / 220)).toFixed(3) + ")";
    ctx.lineWidth = 2.5;
  } else {
    ctx.strokeStyle = "#2c3a5c";
    ctx.lineWidth = 1.5;
  }
  rr(MX, TOP, BOARD, BOARD, 14); ctx.stroke();

  for (let i = 0; i < 9; i++){
    const x = MX + PAD + (i % 3) * CELL, y = TOP + PAD + Math.floor(i / 3) * CELL;
    ctx.fillStyle = "#111827";
    rr(x + 6, y + 6, CELL - 12, CELL - 12, 10); ctx.fill();
    ctx.strokeStyle = "#243050"; ctx.lineWidth = 1;
    rr(x + 6, y + 6, CELL - 12, CELL - 12, 10); ctx.stroke();
  }

  // ---- 타일 위치 (이동 중인 2개는 보간) ----
  const pos = [];
  for (let i = 0; i < 9; i++) pos.push({ x: cx(i), y: cy(i) });
  let mover = -1;
  if (cells){
    const a = cells[0], b = cells[1];
    const blank = from.indexOf(0);
    const fromCell = (blank === a) ? a : b;
    const toCell   = (blank === a) ? b : a;
    mover = fromCell;
    pos[fromCell] = { x: lerp(cx(fromCell), cx(toCell), e), y: lerp(cy(fromCell), cy(toCell), e) };
    pos[toCell]   = { x: lerp(cx(toCell),   cx(fromCell), e), y: lerp(cy(toCell),   cy(fromCell), e) };
  }

  // 이동 중인 타일은 맨 위에 그리기
  const order = [0, 1, 2, 3, 4, 5, 6, 7, 8];
  if (mover >= 0){ order.splice(order.indexOf(mover), 1); order.push(mover); }
  for (const i of order) drawTile(pos[i].x, pos[i].y, from[i]);

  // ---- blank(0) 타일 표시 (점선 링) ----
  const blankIdx = from.indexOf(0);
  if (blankIdx >= 0){
    const bp = pos[blankIdx];
    ctx.save();
    ctx.strokeStyle = "rgba(255,255,255,0.55)";
    ctx.lineWidth = 2;
    ctx.setLineDash([7, 6]);
    ctx.beginPath();
    ctx.arc(bp.x, bp.y, TILE / 2 + 5, 0, Math.PI * 2);
    ctx.stroke();
    ctx.restore();
  }

  // ---- 푸터 ----
  ctx.textAlign = "center";
  if (finished){
    ctx.fillStyle = "#ffd75e";
    ctx.font = "700 24px sans-serif";
    ctx.fillText("🎉 SOLVED!   (R : 처음부터 다시 보기)", W / 2, TOP + BOARD + 52);
  } else if (!playing){
    ctx.fillStyle = "#9fb2d4"; ctx.font = "600 15px sans-serif";
    ctx.fillText("▶ START 를 누르면 퍼즐이 풀리기 시작합니다", W / 2, TOP + BOARD + 52);
  } else {
    ctx.fillStyle = "#6d7d99"; ctx.font = "12.5px sans-serif";
    ctx.fillText("0번 타일(점선 링)이 매 단계 한 칸씩 움직입니다 — client.rs 의 A* 결과", W / 2, TOP + BOARD + 52);
  }
  syncBtn();
}

function frame(now){
  const dt = Math.min(64, now - last); last = now;
  if (playing && !finished){
    t += dt * SPEED / BASE_MS;
    while (t >= 1 && si < TOTAL){ t -= 1; si += 1; }
    if (si >= TOTAL){ t = 0; finished = true; finishAt = now; }
  } else if (finished && LOOP && playing && now - finishAt > 1500){
    finished = false; si = 0; t = 0;
  }
  draw(now);
  requestAnimationFrame(frame);
}

function restart(){ finished = (TOTAL === 0); si = 0; t = 0; playing = true; }

// ---- START / 일시정지 버튼 ----
const btn = document.getElementById("btn");
function press(){
  if (finished){ restart(); }
  else { playing = !playing; }
}
function syncBtn(){
  btn.textContent = finished ? "▶ 다시 보기" : (playing ? "⏸ 일시정지" : "▶ START");
}
btn.addEventListener("click", press);
cv.addEventListener("click", press);
window.addEventListener("keydown", ev => {
  switch (ev.key){
    case " ": press(); ev.preventDefault(); break;
    case "r": case "R": restart(); break;
    case "l": case "L": LOOP = !LOOP; break;
    case "ArrowRight":
      playing = false;
      if (!finished){
        si = Math.min(TOTAL, si + 1);
        if (si >= TOTAL){ finished = true; finishAt = performance.now(); }
      }
      t = 0;
      break;
    case "+": case "=": SPEED = Math.min(8, Math.round(SPEED * 1.25 * 1000) / 1000); break;
    case "-": case "_": SPEED = Math.max(0.15, Math.round(SPEED / 1.25 * 1000) / 1000); break;
    case "Escape": playing = false; break;
  }
});

loadImages().then(() => { last = performance.now(); requestAnimationFrame(frame); });
</script>
</body>
</html>
"""


# ---------------------------------------------------------------------------
# 8) HTML 생성
# ---------------------------------------------------------------------------
def fmt_runtime(s):
    """333.37 -> '5m 33.4s'"""
    if s is None:
        return "—"
    m = int(s // 60)
    sec = s - m * 60
    return f"{m}m {sec:04.1f}s" if m else f"{sec:.1f}s"


def build_summary_html(path, runtime_s):
    """오른쪽 SUMMARY 패널 — start/goal 미니 보드 + moves + client 소요시간."""
    by_value = load_tile_uris(path)

    def mini_board(state):
        cells = "".join(f'<img src="{by_value[v]}" alt="{v}">' for v in state)
        return f'<div class="grid">{cells}</div>'

    moves = len(path) - 1
    return f'''
    <div class="panel">
      <div class="ptitle">📋 SUMMARY</div>
      <div class="plabel">start</div>
      {mini_board(path[0])}
      <div class="plabel">goal (desti)</div>
      {mini_board(path[-1])}
      <div class="stats">
        <div><span>moves</span><b>{moves}</b></div>
        <div><span>client time</span><b>{fmt_runtime(runtime_s)}</b></div>
      </div>
    </div>
    '''


def build_html(path, loop, speed, runtime_s=None):
    by_value = load_tile_uris(path)
    # TILES[v] 인덱스 방식으로 채우기 (없는 값은 빈 slot → JS 가 숫자 타일로 fallback)
    max_v = max(v for state in path for v in state)
    tiles = [by_value.get(v, "") for v in range(max_v + 1)]
    template = HTML_TEMPLATE_PART1 + HTML_TEMPLATE_PART2
    html = (
        template
        .replace("__PATH__", repr(path))
        .replace("__TILES__", repr(tiles))
        .replace("__LOOP__", "true" if loop else "false")
        .replace("__SPEED__", repr(speed))
        .replace("__SUMMARY__", build_summary_html(path, runtime_s))
    )
    return html


# ---------------------------------------------------------------------------
# 8b) 브라우저로 열기 (WSL 인터옵 포함)
# ---------------------------------------------------------------------------
def is_wsl():
    try:
        data = Path("/proc/sys/kernel/osrelease").read_text(errors="replace").lower()
    except OSError:
        return False
    return "microsoft" in data or "wsl" in data


def _wsl_windows_path(file_path: Path):
    import shutil
    import subprocess
    if not shutil.which("wslpath"):
        return None
    r = subprocess.run(
        ["wslpath", "-w", str(file_path)], capture_output=True, text=True, timeout=10)
    p = r.stdout.strip()
    return p if r.returncode == 0 and p else None


def open_html(file_path: Path):
    """기본 브라우저로 HTML 열기. (성공 여부, 참고 메시지) 반환.

    순서: WSL 인터옵(explorer.exe → cmd.exe start) → webbrowser(일반 환경)
    """
    file_path = file_path.resolve()
    if is_wsl():
        win_path = _wsl_windows_path(file_path)
        if win_path:
            import shutil
            import subprocess
            # explorer.exe : 기본 앱(브라우저)으로 파일을 여는 가장 안정적 방법
            if shutil.which("explorer.exe"):
                try:
                    subprocess.run([shutil.which("explorer.exe"), win_path], timeout=20)
                    return True, f"Windows 경로: {win_path}"
                except (OSError, subprocess.SubprocessError):
                    pass
            # cmd.exe start : 보조 수단
            if shutil.which("cmd.exe"):
                try:
                    subprocess.run([shutil.which("cmd.exe"), "/c", "start", "", win_path],
                                   timeout=20)
                    return True, f"Windows 경로: {win_path}"
                except (OSError, subprocess.SubprocessError):
                    pass
    # 일반 환경 (X11 / 네이티브 Windows 등)
    if webbrowser.open(file_path.as_uri()):
        return True, None
    return False, None


# ---------------------------------------------------------------------------
# 9) 메인
# ---------------------------------------------------------------------------
def main():
    ap = argparse.ArgumentParser(
        description="client.rs 의 A* 결과를 3x3 퍼즐 슬라이딩 애니메이션(HTML)으로 생성합니다.")
    ap.add_argument("log", nargs="?", help="client 로그 파일 (경로 라인이 있는 로그)")
    ap.add_argument("--stdin", action="store_true", help="client 출력을 stdin 으로 읽기")
    ap.add_argument("--out", default=str(PROJECT_ROOT / "puzzle_animation.html"),
                    help="생성할 HTML 파일 경로 (기본: ./puzzle_animation.html)")
    ap.add_argument("--speed", type=float, default=1.0, help="재생 속도 배율 (기본 1.0, 최대 8.0)")
    ap.add_argument("--loop", action="store_true", help="마지막까지 가면 처음부터 반복")
    ap.add_argument("--no-open", action="store_true", help="브라우저 자동 열기 끄기")
    args = ap.parse_args()

    # ---------- start/goal: src/client.rs 에서 자동 판독 ----------
    start, goal = parse_start_goal_from_client_rs()
    if start is None or goal is None:
        print("  ⚠ src/client.rs 에서 start/goal 을 파싱하지 못했습니다 "
              "(경로의 첫/마지막 상태로 대체)")
    else:
        print(f"  · start/goal: src/client.rs 자동 판독  "
              f"start={start} goal={goal}")

    # ---------- 경로 확보 ----------
    path, source, runtime_s = None, None, None
    if args.stdin:
        stdin_text = sys.stdin.read()
        path = parse_path(stdin_text)
        runtime_s = parse_client_runtime(stdin_text)
        source = "stdin"
        if path is None:
            print("  ✗ stdin 에서 경로(N, [...]) 라인을 찾지 못했습니다.")
    elif args.log:
        path = load_path_from_log(args.log)
        runtime_s = runtime_from_file(args.log)
        source = args.log
    else:
        for cand in CANDIDATE_LOGS:
            path = load_path_from_log(cand)
            if path:
                source = cand
                runtime_s = runtime_from_file(cand)
                break

    if path is None:
        raise SystemExit(
            "  ✗ client 결과(경로 라인) 를 찾지 못했습니다.\n"
            "      · 먼저 실행:  bash run_and_animate.sh          (server → client → 애니메이션)\n"
            "      · 또는 결과 로그 지정:  python3 puzzle_animation.py <client.log>")

    # client.rs 파싱에 실패했다면 경로에서 start/goal 유도
    if start is None or goal is None:
        start, goal = path[0], list(path[-1])

    # ---------- 검증 ----------
    problems = validate_path(path, start, goal)
    if problems:
        for p in problems[:8]:
            print(f"  ⚠ {p}")
        raise SystemExit("  ✗ 경로 검증에 실패했습니다 (client 로그가 불완전할 수 있습니다).")

    n = len(path) - 1
    print(f"  √ 경로 검증 OK — {n} moves, {len(path)} states")
    print(f"  · source: {source}")
    if runtime_s is not None:
        print(f"  · client 소요시간: {fmt_runtime(runtime_s)}  (client 로그)")
    else:
        print("  · client 소요시간: 정보 없음 (client 로그에 총 소요시간이 없음)")
    print_board(path[0], "start")
    print_board(path[-1], "goal")
    print("  · path:")
    for k, st in enumerate(path):
        print(f"      {k:3d}, {st}")

    # ---------- HTML 생성 ----------
    html = build_html(path, args.loop, args.speed, runtime_s)
    out = Path(args.out)
    out.write_text(html, encoding="utf-8")
    print(f"\n  ✔ 애니메이션 생성: {out}  ({out.stat().st_size / 1024:.0f} KB)")

    if not args.no_open:
        ok, detail = open_html(out)
        if ok:
            extra = f"  [{detail}]" if detail else ""
            print(f"  ✔ 기본 브라우저에서 열었습니다 (자동 재생).{extra}")
        else:
            print("  → 브라우저를 자동으로 열 수 없었습니다. 수동으로 여세요:")
            print(f"      {out.resolve().as_uri()}")
            if is_wsl():
                wp = _wsl_windows_path(out)
                if wp:
                    print(f"      Windows 경로: {wp}")


if __name__ == "__main__":
    main()

