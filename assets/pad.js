/* 电子相框/时钟/随机播放前端（ES5，兼容老浏览器；不依赖 app.js） */
(function () {
  'use strict';

  function pad2(n) {
    n = String(n);
    return n.length < 2 ? '0' + n : n;
  }
  function dateLabel(d) {
    return (d.getMonth() + 1) + '月' + d.getDate() + '日 周' + '日一二三四五六'.charAt(d.getDay());
  }
  function timeLabel(d) {
    return pad2(d.getHours()) + ':' + pad2(d.getMinutes());
  }
  function secLabel(d) {
    return pad2(d.getSeconds());
  }
  function wmoEmoji(code) {
    code = Number(code);
    if (code === 0) return '☀️';
    if (code <= 2) return '🌤';
    if (code === 3) return '☁️';
    if (code === 45 || code === 48) return '🌫';
    if (code >= 51 && code <= 57) return '🌦';
    if ((code >= 61 && code <= 67) || (code >= 80 && code <= 82)) return '🌧';
    if (code >= 71 && code <= 77) return '❄️';
    if (code === 85 || code === 86) return '🌨';
    if (code >= 95) return '⛈';
    return '🌡';
  }
  function weatherText(w) {
    try {
      if (!w || !w.current_weather) return '';
      var cur = w.current_weather;
      var d = w.daily || {};
      var tmin = d.temperature_2m_min || [];
      var tmax = d.temperature_2m_max || [];
      var s = wmoEmoji(cur.weathercode) + ' ' + Math.round(cur.temperature) + '°';
      if (tmin.length && tmax.length) s += ' · 今天 ' + Math.round(tmin[0]) + '~' + Math.round(tmax[0]) + '°';
      if (tmin.length > 1 && tmax.length > 1) s += ' · 明天 ' + Math.round(tmin[1]) + '~' + Math.round(tmax[1]) + '°';
      return s;
    } catch (e) {
      return '';
    }
  }
  function pickShard(shards, rnd) {
    if (!shards || !shards.length) return null;
    var total = 0, i;
    for (i = 0; i < shards.length; i++) total += (Number(shards[i].n) || 0) || 1;
    var r = (typeof rnd === 'function' ? rnd() : Math.random()) * total;
    for (i = 0; i < shards.length; i++) {
      r -= (Number(shards[i].n) || 0) || 1;
      if (r < 0) return shards[i];
    }
    return shards[shards.length - 1];
  }
  function shuffleIdx(n, rnd) {
    var r = typeof rnd === 'function' ? rnd : Math.random;
    var a = [], i, j, t;
    for (i = 0; i < n; i++) a.push(i);
    for (i = n - 1; i > 0; i--) {
      j = Math.floor(r() * (i + 1));
      t = a[i]; a[i] = a[j]; a[j] = t;
    }
    return a;
  }

  var Core = {
    pad2: pad2,
    dateLabel: dateLabel,
    timeLabel: timeLabel,
    secLabel: secLabel,
    wmoEmoji: wmoEmoji,
    weatherText: weatherText,
    pickShard: pickShard,
    shuffleIdx: shuffleIdx
  };
  if (typeof module !== 'undefined' && module.exports) module.exports = Core;
  if (typeof window === 'undefined' || typeof document === 'undefined') return;

  var SITE = window.SITE || '';
  function byId(id) { return document.getElementById(id); }
  function setText(id, txt) { var el = byId(id); if (el) el.textContent = txt; }
  function parseJson(txt) { try { return JSON.parse(txt); } catch (e) { return null; } }
  function xhrGet(url, cb) {
    var x = new XMLHttpRequest();
    x.open('GET', url, true);
    x.onreadystatechange = function () {
      if (x.readyState !== 4) return;
      if (x.status >= 200 && x.status < 300) cb(null, x.responseText);
      else cb('HTTP ' + x.status);
    };
    x.onerror = function () { cb('net'); };
    try { x.timeout = 20000; x.ontimeout = function () { cb('timeout'); }; } catch (e) {}
    x.send();
  }

  /* ---- 时钟 ---- */
  function tickClock() {
    var d = new Date();
    setText('padtime', timeLabel(d));
    setText('paddate', dateLabel(d));
    setText('clocktime', timeLabel(d));
    setText('clocksec', ':' + secLabel(d));
    setText('clockdate', dateLabel(d));
    if (byId('calgrid')) {
      var k = d.getFullYear() + '-' + d.getMonth() + '-' + d.getDate();
      if (k !== lastCalDay) buildCalendar();
    }
  }
  if (byId('padtime') || byId('clocktime')) {
    tickClock();
    setInterval(tickClock, 1000);
  }
  /* ---- 全屏（带 webkit 等前缀，老浏览器） ---- */
  var de = document.documentElement;
  var fsEnter = de.requestFullscreen || de.webkitRequestFullscreen || de.webkitRequestFullScreen || de.mozRequestFullScreen || de.msRequestFullscreen;
  var fsExit = document.exitFullscreen || document.webkitExitFullscreen || document.webkitCancelFullScreen || document.mozCancelFullScreen || document.msExitFullscreen;
  function isFullscreen() {
    return !!(document.fullscreenElement || document.webkitFullscreenElement || document.mozFullScreenElement || document.msFullscreenElement);
  }
  function bindFsIn(id) {
    var btn = byId(id);
    if (!btn) return;
    if (!fsEnter) { btn.style.display = 'none'; return; }
    btn.onclick = function () { try { fsEnter.call(de); } catch (e) {} };
  }
  function bindFsOut(id) {
    var btn = byId(id);
    if (!btn) return;
    if (!fsEnter) { btn.style.display = 'none'; return; }
    btn.onclick = function () { try { if (fsExit) fsExit.call(document); } catch (e) {} };
  }
  function bindFsToggle(id) {
    var btn = byId(id);
    if (!btn) return;
    if (!fsEnter) { btn.style.display = 'none'; return; }
    btn.onclick = function () {
      try {
        if (isFullscreen()) { if (fsExit) fsExit.call(document); }
        else { fsEnter.call(de); }
      } catch (e) {}
    };
  }
  bindFsIn('clockin');
  bindFsOut('clockout');
  bindFsIn('ffullin');
  bindFsOut('ffullout');
  bindFsToggle('padfull');

  /* ---- 时钟页：时钟 / 日历 两种模式 ---- */
  var clockModeBtn = byId('clockmode');
  var lastCalDay = '';
  function buildCalendar() {
    var d = new Date();
    var y = d.getFullYear(), m = d.getMonth();
    var first = new Date(y, m, 1).getDay();
    var days = new Date(y, m + 1, 0).getDate();
    var wk = ['日', '一', '二', '三', '四', '五', '六'];
    var html = '', i;
    for (i = 0; i < 7; i++) html += '<div class="calw">' + wk[i] + '</div>';
    for (i = 0; i < first; i++) html += '<div class="cald empty"></div>';
    for (i = 1; i <= days; i++) {
      html += '<div class="cald' + (i === d.getDate() ? ' today' : '') + '">' + i + '</div>';
    }
    setText('calhead', y + '年' + (m + 1) + '月');
    var g = byId('calgrid');
    if (g) g.innerHTML = html;
    lastCalDay = d.getFullYear() + '-' + d.getMonth() + '-' + d.getDate();
  }
  if (clockModeBtn) {
    buildCalendar();
    clockModeBtn.onclick = function () {
      var body = document.body;
      if (body.className.indexOf('calmode') >= 0) {
        body.className = body.className.replace(' calmode', '');
        clockModeBtn.textContent = '📅 日历';
      } else {
        body.className = body.className + ' calmode';
        clockModeBtn.textContent = '🕐 时钟';
        lastCalDay = '';
        buildCalendar();
      }
    };
  }

  /* ---- 天气（定位 -> IP 兜底 -> open-meteo） ---- */
  var weatherEls = [];
  if (byId('padw')) weatherEls.push(byId('padw'));
  if (byId('clockw')) weatherEls.push(byId('clockw'));
  function setWeather(txt) {
    var i;
    for (i = 0; i < weatherEls.length; i++) weatherEls[i].textContent = txt;
  }
  function fetchWeather(lat, lon) {
    var url = 'https://api.open-meteo.com/v1/forecast?latitude=' + lat + '&longitude=' + lon +
      '&current_weather=true&daily=weather_code,temperature_2m_max,temperature_2m_min&timezone=auto&forecast_days=2';
    xhrGet(url, function (err, txt) {
      if (err) { setWeather('天气不可用'); return; }
      var s = weatherText(parseJson(txt));
      setWeather(s || '天气不可用');
    });
  }
  function loadWeather() {
    var done = false;
    function got(lat, lon) {
      if (done) return;
      done = true;
      if (lat === null || lat === undefined || lon === null || lon === undefined) { setWeather('天气不可用'); return; }
      fetchWeather(lat, lon);
    }
    function fallbackIp() {
      xhrGet('https://ipapi.co/json/', function (err, txt) {
        if (err) { got(null, null); return; }
        var o = parseJson(txt) || {};
        got(o.latitude, o.longitude);
      });
    }
    if (navigator.geolocation && navigator.geolocation.getCurrentPosition) {
      try {
        navigator.geolocation.getCurrentPosition(
          function (p) { got(p.coords.latitude, p.coords.longitude); },
          function () { fallbackIp(); },
          { timeout: 8000, maximumAge: 600000, enableHighAccuracy: false }
        );
        return;
      } catch (e) {}
    }
    fallbackIp();
  }
  if (weatherEls.length) {
    var padwEl = byId('padw');
    if (padwEl) padwEl.onclick = function () { setWeather('天气加载中…'); loadWeather(); };
    loadWeather();
    setInterval(loadWeather, 1800000);
  }

  /* ---- 全屏随机播放 /frame/ ---- */
  function initFrame() {
    var img = byId('frameimg');
    var vidBox = byId('framevid');
    var info = byId('finfo');
    var btnPause = byId('fpause');
    var btnPrev = byId('fprev');
    var btnNext = byId('fnext');
    var btnRot = byId('frot');
    var mask = byId('framemask');
    var btnSound = byId('fsound');
    var shards = [];
    var items = [];
    var order = [];
    var pos = 0;
    var timer = null;
    var paused = false;
    var sound = false;
    var curVideo = null;
    var rot = 0;

    function clearTimer() { if (timer) { clearTimeout(timer); timer = null; } }
    function showMask() { if (mask) mask.className = 'framemask on'; }
    function hideMask() { if (mask) mask.className = 'framemask'; }
    function tryPlayVideo(v) {
      if (!v) return;
      try {
        var pr = v.play();
        if (pr && pr.catch) pr.catch(function () {});
      } catch (e) {}
    }
    function kickVideo(v) {
      if (!v) return;
      setTimeout(function () {
        if (v.paused && !paused && curVideo === v) showMask();
      }, 700);
    }
    function applyRot() {
      var r = ((rot % 360) + 360) % 360;
      var t = 'translate(-50%,-50%) rotate(' + r + 'deg)';
      img.style.webkitTransform = t;
      img.style.transform = t;
      if (r === 90 || r === 270) {
        img.style.maxWidth = '100vh';
        img.style.maxHeight = '100vw';
      } else {
        img.style.maxWidth = '100vw';
        img.style.maxHeight = '100vh';
      }
    }
    function nextShard() {
      clearTimer();
      if (shards.length) { pickAndLoad(); return; }
      xhrGet(SITE + '/random/index.json', function (err, txt) {
        var arr = err ? null : parseJson(txt);
        if (!arr || !arr.length) { info.textContent = '加载失败，重试中…'; setTimeout(nextShard, 5000); return; }
        shards = arr;
        pickAndLoad();
      });
    }
    function pickAndLoad() {
      var sh = pickShard(shards);
      if (!sh) { info.textContent = '没有可播放的内容'; return; }
      info.textContent = '加载中…';
      xhrGet(SITE + '/' + sh.s + '/list.json', function (err, txt) {
        var d = err ? null : parseJson(txt);
        var arr = d && d.items;
        if (!arr || !arr.length) { setTimeout(nextShard, 1500); return; }
        items = arr;
        order = shuffleIdx(items.length);
        pos = 0;
        show();
      });
    }
    function next() {
      if (!items.length) { nextShard(); return; }
      pos++;
      if (pos >= order.length) { pickAndLoad(); return; }
      show();
    }
    function prev() {
      if (!items.length) { nextShard(); return; }
      pos--;
      if (pos < 0) pos = order.length - 1;
      show();
    }
    function show() {
      clearTimer();
      curVideo = null;
      if (!items.length) return;
      var it = items[order[pos]];
      info.textContent = (it.d || '') + (it.c ? ' · ' + it.c : '');
      hideMask();
      if (it.k === 'v') {
        img.style.display = 'none';
        img.removeAttribute('src');
        vidBox.innerHTML = '';
        var v = document.createElement('video');
        v.autoplay = true;
        v.setAttribute('autoplay', 'autoplay');
        v.setAttribute('preload', 'auto');
        if (!sound) { v.muted = true; v.setAttribute('muted', 'muted'); } else { v.muted = false; }
        v.setAttribute('playsinline', 'playsinline');
        v.setAttribute('webkit-playsinline', 'webkit-playsinline');
        v.src = it.w || it.o;
        v.onended = function () { if (!paused) next(); };
        v.onerror = function () { setTimeout(next, 800); };
        v.onplaying = function () { hideMask(); };
        v.onloadeddata = function () { if (!paused && v.paused) tryPlayVideo(v); };
        v.oncanplay = function () { if (!paused && v.paused) tryPlayVideo(v); };
        vidBox.appendChild(v);
        curVideo = v;
        if (paused) { try { v.pause(); } catch (e) {} }
        else { tryPlayVideo(v); kickVideo(v); }
        // 看门狗：老浏览器解码失败可能不触发 error 事件（只显示“出错了”），5 秒还没元数据就跳过
        setTimeout(function () {
          if (curVideo !== v) return;
          try {
            if (v.readyState < 1) next();
          } catch (e) {}
        }, 5000);
      } else {
        vidBox.innerHTML = '';
        rot = 0;
        applyRot();
        img.onload = function () { img.style.display = 'block'; };
        img.onerror = function () {
          var cur = img.getAttribute('src') || '';
          if (it.o && cur !== it.o) { img.src = it.o; return; }
          setTimeout(next, 300);
        };
        img.style.display = 'none';
        img.src = SITE + '/thumbs/' + String(it.t).slice(0, 2) + '/' + it.t + '_1280.jpg';
        if (!paused) timer = setTimeout(next, 5000);
      }
      var nxt = items[order[(pos + 1) % order.length]];
      if (nxt && nxt.k !== 'v') {
        var pre = new Image();
        pre.src = SITE + '/thumbs/' + String(nxt.t).slice(0, 2) + '/' + nxt.t + '_1280.jpg';
      }
    }
    if (btnPause) btnPause.onclick = function () {
      paused = !paused;
      btnPause.textContent = paused ? '▶' : '⏸';
      if (paused) {
        clearTimer();
        hideMask();
        if (curVideo) { try { curVideo.pause(); } catch (e) {} }
      } else {
        if (curVideo) { tryPlayVideo(curVideo); kickVideo(curVideo); }
        else if (items.length) timer = setTimeout(next, 5000);
      }
    };
    if (btnPrev) btnPrev.onclick = function () { prev(); };
    if (btnNext) btnNext.onclick = function () { next(); };
    if (btnRot) btnRot.onclick = function () { rot = (rot + 90) % 360; applyRot(); };
    if (mask) mask.onclick = function () {
      hideMask();
      if (curVideo) tryPlayVideo(curVideo);
    };
    function onGesture() {
      if (!paused && curVideo && curVideo.paused) tryPlayVideo(curVideo);
    }
    document.addEventListener('touchstart', onGesture, false);
    document.addEventListener('click', onGesture, false);
    function inBar(el) {
      while (el && el !== document.body) {
        var cls = el.className ? String(el.className) : '';
        if (cls.indexOf('framebar') >= 0 || el.id === 'framemask') return true;
        el = el.parentNode;
      }
      return false;
    }
    var tbox = byId('framebox');
    if (tbox) tbox.onclick = function (e) {
      e = e || window.event;
      var t = e.target || e.srcElement;
      if (inBar(t)) return;
      var bc = document.body.className || '';
      if (bc.indexOf('hidebar') >= 0) document.body.className = bc.replace(/hidebar/g, '').replace(/\s+/g, ' ').replace(/^ | $/g, '');
      else document.body.className = bc + ' hidebar';
    };
    if (btnSound) btnSound.onclick = function () {
      sound = !sound;
      btnSound.textContent = sound ? '🔊' : '🔇';
      if (curVideo) {
        curVideo.muted = !sound;
        if (!paused && curVideo.paused) tryPlayVideo(curVideo);
      }
    };
    nextShard();
  }
  if (byId('framebox')) initFrame();
})();
