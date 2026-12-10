use percent_encoding::percent_decode_str;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncSeekExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};

use crate::state::AppState;
use crate::storage::resolve_wallpaper_path;

const MAX_RANGE_CHUNK: u64 = 2 * 1024 * 1024;

pub const PAPYRUS_BRIDGE_JS: &str = r#"(function(){
  if (window.__papyrusBridgeInstalled) return;
  window.__papyrusBridgeInstalled = true;

  var state = {
    cursor: { x: 0, y: 0, normX: 0.5, normY: 0.5, buttons: 0, down: false, justPressed: false },
    weather: null,
    location: null,
    time: makeTimeSnapshot(new Date()),
    performance: { paused: false, targetFps: 60, qualityScale: 1.0 },
    display: { width: window.innerWidth || 1920, height: window.innerHeight || 1080, scaleFactor: window.devicePixelRatio || 1, monitorId: 'primary' }
  };

  var listeners = { cursor: [], weather: [], location: [], time: [], performance: [], display: [] };
  var prevButtons = 0;
  var lastElement = null;
  var framing = { zoom: 1, offsetX: 0, offsetY: 0 };

  function clamp01(v) {
    return v < 0 ? 0 : (v > 1 ? 1 : v);
  }

  function makeTimeSnapshot(d) {
    var h = d.getHours();
    var m = d.getMinutes();
    var s = d.getSeconds();
    return {
      iso: d.toISOString(),
      timestamp: d.getTime(),
      year: d.getFullYear(),
      month: d.getMonth() + 1,
      day: d.getDate(),
      hour: h,
      minute: m,
      second: s,
      weekday: d.toLocaleDateString(undefined, { weekday: 'long' }),
      formattedTime: String(h).padStart(2, '0') + ':' + String(m).padStart(2, '0'),
      formattedDate: d.toLocaleDateString(undefined, { month: 'short', day: 'numeric' }),
      isDaytime: h >= 6 && h < 19
    };
  }

  function emit(kind, payload) {
    var list = listeners[kind];
    if (!list) return;
    for (var i = 0; i < list.length; i++) {
      try { list[i](payload); } catch (_) {}
    }
  }

  function subscribe(kind, fn) {
    if (typeof fn !== 'function') return function() {};
    listeners[kind].push(fn);
    return function() {
      var idx = listeners[kind].indexOf(fn);
      if (idx >= 0) listeners[kind].splice(idx, 1);
    };
  }

  // Pause & FPS-aware requestAnimationFrame wrapper
  var nativeRAF = window.requestAnimationFrame.bind(window);
  var nativeCAF = window.cancelAnimationFrame.bind(window);
  var pendingRafQueue = [];
  var rafPumpScheduled = false;
  var nextSeqId = 1;
  var activeHandleMap = new Map();
  var lastFrameAt = 0;
  var lastNativeRafAt = 0;
  var nativeDelta = 16.67;
  var hasPaintedInitial = false;
  var allowOnePausedFrame = false;

  function pumpRaf(ts) {
    rafPumpScheduled = false;
    if (lastNativeRafAt > 0) {
      var rawDt = ts - lastNativeRafAt;
      if (rawDt > 0 && rawDt < 40) {
        var clampedDt = rawDt < 4 ? 4 : (rawDt > 34 ? 34 : rawDt);
        nativeDelta = nativeDelta * 0.8 + clampedDt * 0.2;
      }
    }
    lastNativeRafAt = ts;

    var forcedPausedFrame = state.performance.paused && allowOnePausedFrame;
    if (state.performance.paused && hasPaintedInitial && !forcedPausedFrame) return;

    var fps = state.performance.targetFps || 0;
    if (fps > 0 && hasPaintedInitial && !forcedPausedFrame) {
      var minDelta = 1000 / fps;
      if (minDelta > nativeDelta * 1.18) {
        if (lastFrameAt > 0 && (ts - lastFrameAt) < (minDelta - nativeDelta * 0.45)) {
          if (pendingRafQueue.length > 0 && !rafPumpScheduled) {
            rafPumpScheduled = true;
            nativeRAF(pumpRaf);
          }
          return;
        }
        lastFrameAt = (lastFrameAt > 0 && (ts - lastFrameAt) < minDelta * 2) ? (lastFrameAt + minDelta) : ts;
      } else {
        lastFrameAt = ts;
      }
    } else {
      lastFrameAt = ts;
    }
    hasPaintedInitial = true;
    allowOnePausedFrame = false;

    var batch = pendingRafQueue;
    pendingRafQueue = [];
    for (var i = 0; i < batch.length; i++) {
      var entry = batch[i];
      if (!activeHandleMap.has(entry.id)) continue;
      activeHandleMap.delete(entry.id);
      try { entry.cb(ts); } catch (_) {}
    }
  }

  function schedulePumpIfNeeded() {
    if ((!state.performance.paused || !hasPaintedInitial || allowOnePausedFrame) && pendingRafQueue.length > 0 && !rafPumpScheduled) {
      rafPumpScheduled = true;
      nativeRAF(pumpRaf);
    }
  }

  function requestOnePausedFrame() {
    if (!state.performance.paused || pendingRafQueue.length === 0) return;
    allowOnePausedFrame = true;
    schedulePumpIfNeeded();
  }

  window.addEventListener('resize', function() {
    if (state.performance.paused) requestOnePausedFrame();
  });

  window.requestAnimationFrame = function(cb) {
    var id = nextSeqId++;
    activeHandleMap.set(id, true);
    pendingRafQueue.push({ id: id, cb: cb });
    schedulePumpIfNeeded();
    return id;
  };

  window.cancelAnimationFrame = function(id) {
    activeHandleMap.delete(id);
  };

  // Pause HTML5 media elements when wallpaper is paused
  function syncMediaPlayback(paused) {
    try {
      var media = document.querySelectorAll('video, audio');
      for (var i = 0; i < media.length; i++) {
        var el = media[i];
        if (paused) {
          if (!el.paused) {
            el.dataset.papyrusWasPlaying = '1';
            el.pause();
          }
        } else if (el.dataset.papyrusWasPlaying === '1') {
          delete el.dataset.papyrusWasPlaying;
          el.play().catch(function(){});
        }
      }
    } catch (_) {}
  }

  // 1Hz aligned time ticker — cleared completely while paused to avoid renderer wakeups
  var timeTickerId = null;
  function startTimeTicker() {
    if (timeTickerId !== null) return;
    timeTickerId = setInterval(function() {
      if (state.performance.paused) return;
      state.time = makeTimeSnapshot(new Date());
      emit('time', state.time);
    }, 1000);
  }
  function stopTimeTicker() {
    if (timeTickerId !== null) {
      clearInterval(timeTickerId);
      timeTickerId = null;
    }
  }
  startTimeTicker();

  function dispatchSyntheticMouse(x, y, buttons) {
    try {
      var target = document.elementFromPoint(x, y) || document.documentElement || document.body;
      if (!target) return;

      if (lastElement && lastElement !== target) {
        try {
          lastElement.dispatchEvent(new PointerEvent('pointerout', { bubbles: true, clientX: x, clientY: y, pointerId: 1, pointerType: 'mouse' }));
          lastElement.dispatchEvent(new MouseEvent('mouseout', { bubbles: true, clientX: x, clientY: y }));
        } catch (_) {}
      }
      lastElement = target;

      var init = {
        bubbles: true,
        cancelable: true,
        view: window,
        clientX: x,
        clientY: y,
        screenX: x,
        screenY: y,
        buttons: buttons,
        pointerId: 1,
        pointerType: 'mouse',
        isPrimary: true
      };

      target.dispatchEvent(new PointerEvent('pointermove', init));
      target.dispatchEvent(new MouseEvent('mousemove', init));

      var pressedNow = (buttons & 1) !== 0;
      var pressedBefore = (prevButtons & 1) !== 0;

      if (pressedNow && !pressedBefore) {
        target.dispatchEvent(new PointerEvent('pointerdown', Object.assign({}, init, { button: 0 })));
        target.dispatchEvent(new MouseEvent('mousedown', Object.assign({}, init, { button: 0 })));
      } else if (!pressedNow && pressedBefore) {
        target.dispatchEvent(new PointerEvent('pointerup', Object.assign({}, init, { button: 0 })));
        target.dispatchEvent(new MouseEvent('mouseup', Object.assign({}, init, { button: 0 })));
        target.dispatchEvent(new MouseEvent('click', Object.assign({}, init, { button: 0 })));
      }
    } catch (_) {}
  }

  var pendingMouseMove = null;
  var mouseMoveRafScheduled = false;

  function flushMouseMove() {
    mouseMoveRafScheduled = false;
    if (!pendingMouseMove) return;
    var next = pendingMouseMove;
    pendingMouseMove = null;
    dispatchSyntheticMouse(next.x, next.y, next.buttons);
  }

  function applyCursor(c) {
    if (!c) return;
    var buttons = c.buttons || 0;
    var down = (buttons & 1) !== 0;
    var justPressed = down && ((prevButtons & 1) === 0);

    var rawNormX = typeof c.normX === 'number' ? c.normX : 0.5;
    var rawNormY = typeof c.normY === 'number' ? c.normY : 0.5;
    var normX = clamp01((rawNormX - 0.5 - framing.offsetX / 100) / framing.zoom + 0.5);
    var normY = clamp01((rawNormY - 0.5 - framing.offsetY / 100) / framing.zoom + 0.5);

    var vw = window.innerWidth || 0;
    var vh = window.innerHeight || 0;
    var x = (typeof c.normX === 'number' && vw > 0) ? Math.round(normX * vw) : (c.x || 0);
    var y = (typeof c.normY === 'number' && vh > 0) ? Math.round(normY * vh) : (c.y || 0);

    state.cursor = {
      x: x,
      y: y,
      normX: normX,
      normY: normY,
      buttons: buttons,
      down: down,
      justPressed: justPressed
    };
    if (buttons !== prevButtons) {
      pendingMouseMove = null;
      dispatchSyntheticMouse(state.cursor.x, state.cursor.y, buttons);
    } else {
      pendingMouseMove = { x: state.cursor.x, y: state.cursor.y, buttons: buttons };
      if (!mouseMoveRafScheduled) {
        mouseMoveRafScheduled = true;
        nativeRAF(flushMouseMove);
      }
    }
    prevButtons = buttons;
    emit('cursor', state.cursor);
  }

  function applyPush(payload) {
    if (!payload) return;
    if (payload.weather !== undefined) {
      state.weather = payload.weather;
      emit('weather', state.weather);
    }
    if (payload.location !== undefined) {
      state.location = payload.location;
      emit('location', state.location);
    }
    if (payload.display !== undefined) {
      state.display = Object.assign({}, state.display, payload.display);
      emit('display', state.display);
    }
    if (payload.performance !== undefined) {
      var prevPaused = state.performance.paused;
      var prevQuality = state.performance.qualityScale;
      state.performance = Object.assign({}, state.performance, payload.performance);
      if (prevPaused !== state.performance.paused) {
        syncMediaPlayback(state.performance.paused);
        if (state.performance.paused) {
          stopTimeTicker();
        } else {
          allowOnePausedFrame = false;
          lastFrameAt = 0;
          lastNativeRafAt = 0;
          state.time = makeTimeSnapshot(new Date());
          emit('time', state.time);
          startTimeTicker();
          schedulePumpIfNeeded();
        }
      }
      emit('performance', state.performance);
      if (state.performance.paused && (!prevPaused || state.performance.qualityScale !== prevQuality)) {
        requestOnePausedFrame();
      }
    }
    if (payload.wallpaperSettings !== undefined) {
      try {
        var ws = payload.wallpaperSettings;
        var root = document.documentElement;
        var z = ws && typeof ws.zoom === 'number' && ws.zoom >= 1 ? ws.zoom : 1;
        var ox = ws && typeof ws.offsetX === 'number' ? ws.offsetX : 0;
        var oy = ws && typeof ws.offsetY === 'number' ? ws.offsetY : 0;
        framing = { zoom: z, offsetX: ox, offsetY: oy };
        if (z !== 1 || ox !== 0 || oy !== 0) {
          root.style.transformOrigin = 'center center';
          root.style.transform = 'translate(' + ox + '%, ' + oy + '%) scale(' + z + ')';
        } else {
          root.style.transform = '';
        }
      } catch (_) {}
    }
  }

  window.__papyrusCursor = applyCursor;
  window.__papyrusPush = applyPush;

  window.addEventListener('message', function(ev) {
    var msg = ev && ev.data;
    if (!msg || msg.__papyrus !== true) return;
    if (msg.type === 'cursor') applyCursor(msg.payload);
    else if (msg.type === 'state') applyPush(msg.payload);
  });

  window.papyrus = {
    get cursor() { return state.cursor; },
    get weather() { return state.weather; },
    get location() { return state.location; },
    get time() { return state.time; },
    get performance() { return state.performance; },
    get display() { return state.display; },
    getEffectiveDpr: function() {
      var dpr = window.devicePixelRatio || 1;
      var q = state.performance && typeof state.performance.qualityScale === 'number' ? state.performance.qualityScale : 1;
      return Math.max(0.5, Math.min(2, dpr) * q);
    },
    onCursor: function(fn) { return subscribe('cursor', fn); },
    onWeather: function(fn) { return subscribe('weather', fn); },
    onLocation: function(fn) { return subscribe('location', fn); },
    onTime: function(fn) { return subscribe('time', fn); },
    onPerformance: function(fn) { return subscribe('performance', fn); },
    onDisplay: function(fn) { return subscribe('display', fn); }
  };
})();
"#;

#[derive(Debug, PartialEq, Eq)]
pub enum ByteRange {
    Exact { start: u64, end: u64 },
    Unsatisfiable,
}

pub fn parse_http_range(header: &str, total_len: u64) -> Option<ByteRange> {
    if total_len == 0 {
        return Some(ByteRange::Unsatisfiable);
    }
    let val = header.trim();
    let spec = val.strip_prefix("bytes=")?;
    let first = spec.split(',').next()?.trim();
    let (start_s, end_s) = first.split_once('-')?;

    if start_s.is_empty() {
        let suffix_len: u64 = end_s.parse().ok()?;
        if suffix_len == 0 {
            return Some(ByteRange::Unsatisfiable);
        }
        let start = total_len.saturating_sub(suffix_len);
        return Some(ByteRange::Exact {
            start,
            end: total_len - 1,
        });
    }

    let start: u64 = start_s.parse().ok()?;
    if start >= total_len {
        return Some(ByteRange::Unsatisfiable);
    }

    let mut end = if end_s.is_empty() {
        total_len - 1
    } else {
        let parsed: u64 = end_s.parse().ok()?;
        if parsed < start {
            return Some(ByteRange::Unsatisfiable);
        }
        parsed.min(total_len - 1)
    };

    // Cap single chunk read for video streaming memory efficiency
    if end - start + 1 > MAX_RANGE_CHUNK {
        end = start + MAX_RANGE_CHUNK - 1;
    }

    Some(ByteRange::Exact { start, end })
}

pub fn inject_papyrus_bridge(html: &str, token: &str) -> String {
    let script_tag = format!("<script src=\"/s/{token}/sdk/papyrus-bridge.js\"></script>");
    if html.contains(&script_tag) {
        return html.to_string();
    }
    let lower = html.to_ascii_lowercase();
    if let Some(head_idx) = lower.find("<head") {
        if let Some(close_rel) = lower[head_idx..].find('>') {
            let insert_pos = head_idx + close_rel + 1;
            let mut out = String::with_capacity(html.len() + script_tag.len() + 2);
            out.push_str(&html[..insert_pos]);
            out.push('\n');
            out.push_str(&script_tag);
            out.push_str(&html[insert_pos..]);
            return out;
        }
    }
    format!("{script_tag}\n{html}")
}

pub async fn start_server(state: Arc<AppState>) -> Result<u16, String> {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| format!("Failed binding local media server: {e}"))?;
    let port = listener
        .local_addr()
        .map_err(|e| format!("Failed reading local server port: {e}"))?
        .port();

    if let Ok(mut p) = state.server_port.write() {
        *p = port;
    }

    tokio::spawn(async move {
        loop {
            match listener.accept().await {
                Ok((stream, _)) => {
                    let st = Arc::clone(&state);
                    tokio::spawn(async move {
                        let _ = handle_connection(stream, st).await;
                    });
                }
                Err(_) => break,
            }
        }
    });

    Ok(port)
}

async fn handle_connection(mut stream: TcpStream, state: Arc<AppState>) -> std::io::Result<()> {
    let mut reader = BufReader::new(&mut stream);
    let mut request_line = String::new();
    if reader.read_line(&mut request_line).await? == 0 {
        return Ok(());
    }

    let parts: Vec<&str> = request_line.split_whitespace().collect();
    if parts.len() < 2 {
        return write_status(reader.into_inner(), 400, "Bad Request", b"").await;
    }
    let method = parts[0];
    let raw_target = parts[1];

    let mut range_header: Option<String> = None;
    loop {
        let mut line = String::new();
        let n = reader.read_line(&mut line).await?;
        if n == 0 || line == "\r\n" || line == "\n" {
            break;
        }
        if let Some((k, v)) = line.split_once(':') {
            if k.trim().eq_ignore_ascii_case("range") {
                range_header = Some(v.trim().to_string());
            }
        }
    }

    let stream = reader.into_inner();
    if method != "GET" && method != "HEAD" {
        return write_status(stream, 405, "Method Not Allowed", b"").await;
    }
    let is_head = method == "HEAD";

    let path_only = raw_target.split('?').next().unwrap_or(raw_target);
    let expected_prefix = format!("/s/{}/", state.session_token);
    let Some(rest) = path_only.strip_prefix(&expected_prefix) else {
        return write_status(stream, 403, "Forbidden", b"Forbidden").await;
    };

    if rest == "sdk/papyrus-bridge.js" {
        return write_bytes(
            stream,
            200,
            "OK",
            "application/javascript; charset=utf-8",
            PAPYRUS_BRIDGE_JS.as_bytes(),
            is_head,
            "no-cache",
        )
        .await;
    }

    if let Some(id) = rest.strip_prefix("media/") {
        let id = percent_decode_str(id).decode_utf8_lossy().to_string();
        let path_opt = resolve_media_file(&state, &id);
        let Some(file_path) = path_opt else {
            return write_status(stream, 404, "Not Found", b"Not Found").await;
        };
        return serve_file_with_ranges(stream, &file_path, range_header.as_deref(), is_head).await;
    }

    if let Some(id) = rest.strip_prefix("thumb/") {
        let id = percent_decode_str(id).decode_utf8_lossy().to_string();
        let thumb_opt = resolve_thumb_file(&state, &id);
        let Some(file_path) = thumb_opt else {
            return write_status(stream, 404, "Not Found", b"Not Found").await;
        };
        return serve_file_with_ranges(stream, &file_path, range_header.as_deref(), is_head).await;
    }

    if let Some(bundle_rest) = rest.strip_prefix("bundle/") {
        let (id_raw, rel_raw) = match bundle_rest.split_once('/') {
            Some((a, b)) => (a, b),
            None => (bundle_rest, ""),
        };
        let id = percent_decode_str(id_raw).decode_utf8_lossy().to_string();
        let rel = percent_decode_str(rel_raw).decode_utf8_lossy().to_string();
        return serve_bundle_asset(stream, &state, &id, &rel, is_head).await;
    }

    write_status(stream, 404, "Not Found", b"Not Found").await
}

fn resolve_media_file(state: &AppState, id: &str) -> Option<PathBuf> {
    let guard = state.wallpapers.read().ok()?;
    let item = guard.iter().find(|w| w.id == id)?;
    let abs = resolve_wallpaper_path(&state.data_dir, &item.entry_path);
    abs.is_file().then_some(abs)
}

fn resolve_thumb_file(state: &AppState, id: &str) -> Option<PathBuf> {
    let guard = state.wallpapers.read().ok()?;
    let item = guard.iter().find(|w| w.id == id)?;
    let rel = item.thumbnail_path.as_deref()?;
    let abs = resolve_wallpaper_path(&state.data_dir, rel);
    abs.is_file().then_some(abs)
}

async fn serve_bundle_asset(
    stream: &mut TcpStream,
    state: &AppState,
    id: &str,
    rel: &str,
    is_head: bool,
) -> std::io::Result<()> {
    let entry_path_opt = {
        let Ok(guard) = state.wallpapers.read() else {
            return write_status(stream, 500, "Internal Server Error", b"").await;
        };
        guard
            .iter()
            .find(|w| w.id == id)
            .map(|item| resolve_wallpaper_path(&state.data_dir, &item.entry_path))
    };
    let Some(entry_path) = entry_path_opt else {
        return write_status(stream, 404, "Not Found", b"").await;
    };

    let Some(bundle_dir_raw) = entry_path.parent() else {
        return write_status(stream, 404, "Not Found", b"").await;
    };
    let Ok(bundle_root) = bundle_dir_raw.canonicalize() else {
        return write_status(stream, 404, "Not Found", b"").await;
    };

    let candidate_rel = if rel.is_empty() || rel == "/" {
        entry_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("index.html")
    } else {
        rel.trim_start_matches('/')
    };

    if candidate_rel.contains("..") {
        return write_status(stream, 403, "Forbidden", b"Forbidden").await;
    }

    let candidate = bundle_root.join(candidate_rel);
    let Ok(canon) = candidate.canonicalize() else {
        return write_status(stream, 404, "Not Found", b"Not Found").await;
    };
    if !canon.starts_with(&bundle_root) || !canon.is_file() {
        return write_status(stream, 403, "Forbidden", b"Forbidden").await;
    }

    let ext = canon
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    if ext == "html" || ext == "htm" {
        if let Ok(raw) = tokio::fs::read_to_string(&canon).await {
            let injected = inject_papyrus_bridge(&raw, &state.session_token);
            return write_bytes(
                stream,
                200,
                "OK",
                "text/html; charset=utf-8",
                injected.as_bytes(),
                is_head,
                "no-cache",
            )
            .await;
        }
    }

    serve_file_with_ranges(stream, &canon, None, is_head).await
}

async fn serve_file_with_ranges(
    stream: &mut TcpStream,
    path: &Path,
    range_header: Option<&str>,
    is_head: bool,
) -> std::io::Result<()> {
    let mut file = match tokio::fs::File::open(path).await {
        Ok(f) => f,
        Err(_) => return write_status(stream, 404, "Not Found", b"Not Found").await,
    };
    let meta = file.metadata().await?;
    let total_len = meta.len();
    let mime = guess_mime(path);

    if let Some(range_str) = range_header {
        match parse_http_range(range_str, total_len) {
            Some(ByteRange::Exact { start, end }) => {
                let len = end - start + 1;
                let headers = format!(
                    "HTTP/1.1 206 Partial Content\r\nContent-Type: {mime}\r\nAccept-Ranges: bytes\r\nContent-Range: bytes {start}-{end}/{total_len}\r\nContent-Length: {len}\r\nAccess-Control-Allow-Origin: *\r\nConnection: close\r\n\r\n"
                );
                stream.write_all(headers.as_bytes()).await?;
                if !is_head {
                    let mut buf = vec![0u8; len as usize];
                    file.seek(std::io::SeekFrom::Start(start)).await?;
                    file.read_exact(&mut buf).await?;
                    stream.write_all(&buf).await?;
                }
                return stream.flush().await;
            }
            Some(ByteRange::Unsatisfiable) => {
                let resp = format!(
                    "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{total_len}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                );
                stream.write_all(resp.as_bytes()).await?;
                return stream.flush().await;
            }
            None => {}
        }
    }

    let headers = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\nAccept-Ranges: bytes\r\nContent-Length: {total_len}\r\nAccess-Control-Allow-Origin: *\r\nCache-Control: no-cache\r\nConnection: close\r\n\r\n"
    );
    stream.write_all(headers.as_bytes()).await?;
    if !is_head {
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            let n = file.read(&mut buf).await?;
            if n == 0 {
                break;
            }
            stream.write_all(&buf[..n]).await?;
        }
    }
    stream.flush().await
}

async fn write_bytes(
    stream: &mut TcpStream,
    code: u16,
    reason: &str,
    content_type: &str,
    body: &[u8],
    is_head: bool,
    cache_control: &str,
) -> std::io::Result<()> {
    let headers = format!(
        "HTTP/1.1 {code} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nCache-Control: {cache_control}\r\nAccess-Control-Allow-Origin: *\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(headers.as_bytes()).await?;
    if !is_head {
        stream.write_all(body).await?;
    }
    stream.flush().await
}

async fn write_status(
    stream: &mut TcpStream,
    code: u16,
    reason: &str,
    body: &[u8],
) -> std::io::Result<()> {
    write_bytes(
        stream,
        code,
        reason,
        "text/plain; charset=utf-8",
        body,
        false,
        "no-store",
    )
    .await
}

fn guess_mime(path: &Path) -> String {
    match path
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("mp4") | Some("m4v") => "video/mp4".to_string(),
        Some("webm") => "video/webm".to_string(),
        Some("mov") => "video/quicktime".to_string(),
        Some("svg") => "image/svg+xml".to_string(),
        Some("webp") => "image/webp".to_string(),
        Some("avif") => "image/avif".to_string(),
        Some("js") | Some("mjs") => "application/javascript; charset=utf-8".to_string(),
        Some("css") => "text/css; charset=utf-8".to_string(),
        _ => mime_guess::from_path(path)
            .first_or_octet_stream()
            .to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{AppSettings, SensorSnapshot, WallpaperItem, WallpaperSettings, WallpaperType};
    use std::fs;
    use uuid::Uuid;

    #[test]
    fn range_parsing_works_for_standard_and_invalid_ranges() {
        assert_eq!(
            parse_http_range("bytes=0-99", 1000),
            Some(ByteRange::Exact { start: 0, end: 99 })
        );
        assert_eq!(
            parse_http_range("bytes=50-", 120),
            Some(ByteRange::Exact { start: 50, end: 119 })
        );
        assert_eq!(
            parse_http_range("bytes=-20", 120),
            Some(ByteRange::Exact { start: 100, end: 119 })
        );
        assert_eq!(
            parse_http_range("bytes=500-600", 100),
            Some(ByteRange::Unsatisfiable)
        );
        assert_eq!(
            parse_http_range("bytes=0-", 10 * 1024 * 1024),
            Some(ByteRange::Exact {
                start: 0,
                end: MAX_RANGE_CHUNK - 1
            })
        );
    }

    #[test]
    fn injects_bridge_script_into_head() {
        let html = "<!doctype html><html><head><title>Hi</title></head><body></body></html>";
        let out = inject_papyrus_bridge(html, "abc123");
        assert!(out.contains("<script src=\"/s/abc123/sdk/papyrus-bridge.js\"></script>"));
        assert!(out.find("papyrus-bridge.js").unwrap() < out.find("<title>").unwrap());
    }

    #[tokio::test]
    async fn live_server_enforces_token_ranges_traversal_and_injection() {
        let dir = std::env::temp_dir().join(format!("papyrus_srv_{}", Uuid::new_v4()));
        let bundle_dir = dir.join("wallpapers").join("b1");
        fs::create_dir_all(&bundle_dir).unwrap();
        let vid_path = dir.join("wallpapers").join("sample.mp4");
        fs::write(&vid_path, b"0123456789ABCDEF").unwrap();
        fs::write(
            bundle_dir.join("index.html"),
            "<html><head></head><body>ok</body></html>",
        )
        .unwrap();

        let items = vec![
            WallpaperItem {
                id: "v1".into(),
                name: "Vid".into(),
                author: None,
                source_url: None,
                description: None,
                wallpaper_type: WallpaperType::Video,
                entry_path: "wallpapers/sample.mp4".into(),
                thumbnail_path: None,
                capabilities: vec![],
                favorite: false,
                builtin: false,
                copied_to_library: true,
                created_at: 0,
                last_used_at: None,
                settings: WallpaperSettings::default(),
            },
            WallpaperItem {
                id: "b1".into(),
                name: "Bundle".into(),
                author: None,
                source_url: None,
                description: None,
                wallpaper_type: WallpaperType::HtmlBundle,
                entry_path: "wallpapers/b1/index.html".into(),
                thumbnail_path: None,
                capabilities: vec![],
                favorite: false,
                builtin: false,
                copied_to_library: true,
                created_at: 0,
                last_used_at: None,
                settings: WallpaperSettings::default(),
            },
        ];

        let state = Arc::new(AppState::new(
            dir.clone(),
            items,
            AppSettings::default(),
            SensorSnapshot::default(),
            vec![],
            "tok999".to_string(),
        ));
        let port = start_server(state).await.expect("start server");
        let client = reqwest::Client::new();

        // Wrong token -> 403
        let r_forbid = client
            .get(format!("http://127.0.0.1:{port}/s/bad/media/v1"))
            .send()
            .await
            .unwrap();
        assert_eq!(r_forbid.status(), 403);

        // Range 206 Partial Content
        let r_range = client
            .get(format!("http://127.0.0.1:{port}/s/tok999/media/v1"))
            .header("Range", "bytes=4-9")
            .send()
            .await
            .unwrap();
        assert_eq!(r_range.status(), 206);
        assert_eq!(
            r_range.headers().get("content-range").unwrap(),
            "bytes 4-9/16"
        );
        assert_eq!(r_range.text().await.unwrap(), "456789");

        // Bundle injection
        let r_html = client
            .get(format!("http://127.0.0.1:{port}/s/tok999/bundle/b1/index.html"))
            .send()
            .await
            .unwrap();
        assert_eq!(r_html.status(), 200);
        let body = r_html.text().await.unwrap();
        assert!(body.contains("/s/tok999/sdk/papyrus-bridge.js"));

        // Path traversal rejected
        let r_trav = client
            .get(format!(
                "http://127.0.0.1:{port}/s/tok999/bundle/b1/..%2Fsample.mp4"
            ))
            .send()
            .await
            .unwrap();
        assert_eq!(r_trav.status(), 403);

        let _ = fs::remove_dir_all(dir);
    }
}
