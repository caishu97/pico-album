/* 静态相册前端：查看器 + 搜索（无框架） */

/* 纯逻辑（可在 node 单测；浏览器里为本脚本内的 AnnotCore 绑定） */
const AnnotCore = (() => {
  function validateUser(n) { return !!String(n || '').trim(); }
  function plus1Toggle(list, user) {
    list = list || []; user = String(user || '').trim();
    const i = list.indexOf(user);
    if (i >= 0) return { list: list.filter((_, k) => k !== i), active: false };
    return { list: list.concat([user]), active: true };
  }
  function fmtTime(ts) {
    const m = String(ts || '').match(/^(\d{4})-(\d{2})-(\d{2})T(\d{2}):(\d{2})/);
    return m ? `${m[1]}-${m[2]}-${m[3]} ${m[4]}:${m[5]}` : '';
  }
  function relKey(a, b) { a = +a; b = +b; return a < b ? `${a},${b}` : `${b},${a}`; }
  function parseRels(txt) {
    const out = {};
    String(txt || '').split('\n').forEach(l => {
      l = l.trim(); if (!l) return;
      try {
        const o = JSON.parse(l);
        if (o && o.a != null && o.b != null && o.rel) out[relKey(o.a, o.b)] = String(o.rel);
      } catch (e) {}
    });
    return out;
  }
  function segDist(px, py, ax, ay, bx, by) {
    const dx = bx - ax, dy = by - ay;
    const L2 = dx * dx + dy * dy;
    let t = L2 ? ((px - ax) * dx + (py - ay) * dy) / L2 : 0;
    t = Math.max(0, Math.min(1, t));
    return Math.hypot(px - (ax + t * dx), py - (ay + t * dy));
  }
  function pickEdge(edges, pos, x, y, tol) {
    let best = -1, bd = tol;
    for (let i = 0; i < edges.length; i++) {
      const e = edges[i], A = pos[e.a], B = pos[e.b];
      if (!A || !B) continue;
      const d = segDist(x, y, A.x, A.y, B.x, B.y);
      if (d <= bd) { bd = d; best = i; }
    }
    return best;
  }
  function reachable(start, edges, maxDepth) {
    const depth = maxDepth == null ? Infinity : maxDepth;
    const adj = {};
    (edges || []).forEach(e => {
      (adj[e.a] = adj[e.a] || []).push(e.b);
      (adj[e.b] = adj[e.b] || []).push(e.a);
    });
    const seen = new Map(), q = [];
    (start || []).forEach(s => { s = Number(s); if (!seen.has(s)) { seen.set(s, 0); q.push(s); } });
    for (let i = 0; i < q.length; i++) {
      const id = q[i], d = seen.get(id);
      if (d >= depth) continue;
      (adj[id] || []).forEach(n => { if (!seen.has(n)) { seen.set(n, d + 1); q.push(n); } });
    }
    return new Set(seen.keys());
  }
  function playNext(order, cur) {
    if (!order || !order.length) return cur;
    const k = order.indexOf(cur);
    return k < 0 ? order[0] : order[(k + 1) % order.length];
  }
  function shuffleOrder(n, rnd) {
    const r = typeof rnd === 'function' ? rnd : Math.random;
    const a = Array.from({ length: n || 0 }, (_, i) => i);
    for (let i = a.length - 1; i > 0; i--) {
      const j = Math.floor(r() * (i + 1));
      [a[i], a[j]] = [a[j], a[i]];
    }
    return a;
  }
  return { validateUser, plus1Toggle, fmtTime, relKey, parseRels, segDist, pickEdge, reachable, playNext, shuffleOrder };
})();
if (typeof module !== 'undefined' && module.exports) module.exports = AnnotCore;

(function () {
  if (typeof window === 'undefined') return;   // node 测试环境不跑 UI
  const SITE = window.SITE || '';            // 如 /apps/photo
  const params = new URLSearchParams(location.search);
  const store = {
    get(k) { try { return localStorage.getItem(k) || ''; } catch (e) { return ''; } },
    set(k, v) { try { localStorage.setItem(k, v); } catch (e) {} }
  };

  const thumbUrl = (key) => `${SITE}/thumbs/${key.slice(0, 2)}/${key}_320.jpg`;
  const esc = (v) => String(v == null ? '' : v)
    .replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;');

  /* ---------------- 查看器 ---------------- */
  const vw = document.getElementById('viewer');
  if (vw) {
    // 列表来源：?src=t/2014/11 或 p/ab12cd34、f/xxx、s/xxx
    const src = params.get('src') || `t/${params.get('y') || ''}/${params.get('m') || ''}`;
    let i = parseInt(params.get('i') || '0', 10) || 0;
    let items = [];
    let playing = false, shuffle = false, order = null, timer = null;

    fetch(`${SITE}/${src}/list.json`)
      .then(r => r.json())
      .then(d => { items = d.items || []; if (shuffle) order = AnnotCore.shuffleOrder(items.length); buildStrip(); show(); })
      .catch(() => { document.getElementById('vstage').textContent = '加载失败'; });

    const stage = document.getElementById('vstage');
    const info = document.getElementById('vinfo');
    const acts = document.getElementById('vacts');
    const strip = document.getElementById('vstrip');

    // 用户主动标注（NAS annotations.jsonl，经 annot.cgi 读/写）
    let ANN = {};
    function parseAnn(txt) {
      const out = {};
      String(txt || '').split('\n').forEach(l => {
        l = l.trim(); if (!l) return;
        try { const o = JSON.parse(l); out[o.key] = { n: String(o.note || ''), t: Array.isArray(o.tags) ? o.tags.filter(x => typeof x === 'string').map(String) : [], u: String(o.user || ''), ts: String(o.ts || ''), p: Array.isArray(o.plus1) ? o.plus1.filter(x => typeof x === 'string').map(String) : [] }; } catch (e) {}
      });
      return out;
    }
    fetch(`${SITE}/annot.cgi`).then(r => r.text()).then(txt => {
      ANN = parseAnn(txt);
      if (items.length) show();
    }).catch(() => {});

    function url(it) { return it.o || ''; }

    function show() {
      if (timer) { clearTimeout(timer); timer = null; }
      if (!items.length) { stage.textContent = '空'; return; }
      i = (i % items.length + items.length) % items.length;
      const it = items[i];
      const orig = url(it);
      if (it.k === 'v') {
        // 优先用网页版 MP4（浏览器都能播），没有则回退原文件
        const play = it.w || orig;
        stage.innerHTML = `<video src="${play}" controls autoplay playsinline></video>`;
        const v = stage.querySelector('video');
        v.onended = () => { if (playing) advance(); };
        v.onerror = () => {
          stage.innerHTML = `<div style="color:#bbb;text-align:center;padding:20px">浏览器无法播放这个视频格式<br><br>
            <a class="act" target="_blank" href="${orig}">下载原片</a></div>`;
        };
      } else {
        const img = new Image();
        img.src = `${SITE}/thumbs/${it.t.slice(0, 2)}/${it.t}_1280.jpg`;
        img.onerror = () => { img.src = orig; };
        stage.innerHTML = ''; stage.appendChild(img);
      }
      const parts = [`<b>${it.d}</b>`];
      if (it.c) parts.push(`<span>📍 ${it.c}${it.cs === 'nearby' ? '（推断）' : ''}</span>`);
      if (it.meta) parts.push(`<span>${it.meta}</span>`);
      if (it.px) parts.push(`<span>${it.px}</span>`);
      if (it.sz) parts.push(`<span>${(it.sz / 1048576).toFixed(1)} MB</span>`);
      if (it.dur) parts.push(`<span>⏱ ${fmtDur(it.dur)}</span>`);
      parts.push(`<span>📄 ${it.n}</span>`);
      if (it.cap) parts.push(`<span class="cap">💬 ${esc(it.cap)}</span>`);
      const an = ANN[it.t];
      if (an) {
        const ft = an.ts ? AnnotCore.fmtTime(an.ts) : '';
        if (an.n || ft) {
          const who = an.u ? esc(an.u) + ' · ' : '';
          const when = ft ? esc(ft) + '：' : '';
          parts.push(`<span class="note">📝 ${who}${when}${esc(an.n)}</span>`);
        }
        const me = store.get('album_user');
        const voted = me && (an.p || []).indexOf(me) >= 0;
        const names = (an.p || []).map(esc).join('、');
        parts.push(`<span class="plus1">👍 ${(an.p || []).length}${names ? '（' + names + '）' : ''} <a class="act" data-p1="${it.t}" href="javascript:void(0)">${voted ? '已赞同（点取消）' : '+1'}</a></span>`);
      }
      if (an && an.t && an.t.length) parts.push(`<span class="vtags">${an.t.map(t => `<a class="tagchip user" href="${SITE}/tags/${encodeURIComponent(t)}/">👤 ${esc(t)}</a>`).join('')}</span>`);
      if (it.tg && it.tg.length) parts.push(`<span class="vtags">${it.tg.map(t => `<a class="tagchip" href="${SITE}/tags/${encodeURIComponent(t)}/">${esc(t)}</a>`).join('')}</span>`);
      if (it.pp && it.pp.length) parts.push(`<span class="vtags">${it.pp.map(p => `<a class="tagchip user" href="${SITE}/f/${p}/">👤 人物 ${p}</a>`).join('')}</span>`);
      info.innerHTML = parts.join('');
      acts.innerHTML =
        `<a class="act" target="_blank" href="${orig}">🔍 查看原图</a>` +
        `<a class="act" href="${orig}" download="${esc(it.n)}">⬇ 下载原文件</a>` +
        (it.p ? `<a class="act" href="${SITE}/p/${it.p}/">📍 在地点中</a>` : '') +
        `<a class="act" href="javascript:void(0)" id="anotbtn">📝 标注</a>`;
      [...strip.children].forEach((c, k) => c.classList.toggle('on', k === i));
      document.title = it.d + ' · 相册';
      history.replaceState(null, '', `?src=${src}&i=${i}`);
      // 顶栏「往年今日」→ 当前照片所在日期的往年同日（不是系统今天）
      const votd = document.getElementById('votd');
      if (votd) {
        const m = String(it.d || '').match(/^(\d{4})年(\d{1,2})月(\d{1,2})日$/);
        votd.href = m
          ? `${SITE}/onthisday/day/${String(m[2]).padStart(2, '0')}-${String(m[3]).padStart(2, '0')}/`
          : `${SITE}/onthisday/`;
      }
      scheduleAuto(it);
    }

    function scheduleAuto(it) {
      if (!playing) return;
      if (it.k === 'v') return;   // 视频靠 ended 事件推进
      timer = setTimeout(advance, 3000);
    }
    function advance() {
      if (items.length < 2) return;
      i = AnnotCore.playNext(order || items.map((_, k) => k), i);
      show();
    }

    function fmtDur(s) {
      s = Math.round(s);
      return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`;
    }

    strip.innerHTML = '';   // 由 show 之后填充（避免大列表卡顿，最多 300 条）
    function buildStrip() {
      const frag = document.createDocumentFragment();
      items.slice(0, 300).forEach((it, k) => {
        const el = document.createElement('img');
        el.src = thumbUrl(it.t);
        el.onclick = () => { i = k; show(); };
        frag.appendChild(el);
      });
      strip.innerHTML = ''; strip.appendChild(frag);
      [...strip.children].forEach((c, k) => c.classList.toggle('on', k === i));
    }

    document.getElementById('vprev').onclick = () => { i--; show(); };
    document.getElementById('vnext').onclick = () => { i++; show(); };
    const vplay = document.getElementById('vplay'), vshuf = document.getElementById('vshuf');
    if (vplay) vplay.onclick = () => {
      playing = !playing;
      vplay.textContent = playing ? '⏸ 暂停' : '▶ 播放';
      if (!playing) {
        if (timer) { clearTimeout(timer); timer = null; }
        const v = stage.querySelector('video');
        if (v) v.pause();
      } else if (items.length) {
        show();
      }
    };
    if (vshuf) vshuf.onclick = () => {
      shuffle = !shuffle;
      order = shuffle ? AnnotCore.shuffleOrder(items.length) : null;
      vshuf.textContent = shuffle ? '🔀 随机' : '顺序';
    };
    addEventListener('keydown', e => {
      if (ed.style.display !== 'none') { if (e.key === 'Escape') ed.style.display = 'none'; return; }  // 编辑弹窗打开时不切图
      if (e.key === 'ArrowLeft') { i--; show(); }
      if (e.key === 'ArrowRight') { i++; show(); }
      if (e.key === 'Escape') { history.back(); }
    });

    // 标注编辑器：描述 + 标签，存到 NAS（所有设备可见），标签会进标签云/分类
    const ed = document.createElement('div');
    ed.style.cssText = 'display:none;position:fixed;inset:0;background:#000000aa;z-index:70';
    ed.innerHTML = `<div style="max-width:520px;margin:18vh auto;background:#26282b;border-radius:12px;padding:16px">
      <div style="color:#eee;font-size:14px;margin-bottom:8px">📝 标注这张照片（标签用逗号分隔，会进入标签云）</div>
      <input id="auser" placeholder="你的名字（首次填，之后记住）" style="width:100%;box-sizing:border-box;margin-bottom:8px;background:#1b1c1e;color:#eee;border:1px solid #444;border-radius:8px;padding:8px;font-size:14px">
      <textarea id="anet" rows="2" placeholder="描述，如：这个是小明（我儿子）" style="width:100%;box-sizing:border-box;background:#1b1c1e;color:#eee;border:1px solid #444;border-radius:8px;padding:8px;font-size:14px"></textarea>
      <input id="agtag" placeholder="标签，如：示例人, 标签" style="width:100%;box-sizing:border-box;margin-top:8px;background:#1b1c1e;color:#eee;border:1px solid #444;border-radius:8px;padding:8px;font-size:14px">
      <div style="display:flex;gap:8px;justify-content:flex-end;margin-top:10px">
        <button id="anoc" style="padding:6px 14px;border-radius:8px;border:none;background:#444;color:#eee;cursor:pointer">取消</button>
        <button id="anos" style="padding:6px 14px;border-radius:8px;border:none;background:#1a73e8;color:#fff;cursor:pointer">保存</button>
      </div></div>`;
    document.body.appendChild(ed);
    let curKey = '';
    document.addEventListener('click', e => {
      const id = e.target && e.target.id;
      if (id === 'anotbtn') {
        const it = items[i]; if (!it) return;
        curKey = it.t;
        const uEl = ed.querySelector('#auser');
        uEl.value = localStorage.getItem('album_user') || '';
        ed.querySelector('#anet').value = (ANN[curKey] && ANN[curKey].n) || '';
        ed.querySelector('#agtag').value = ((ANN[curKey] && ANN[curKey].t) || []).join(', ');
        ed.style.display = 'block';
        (uEl.value ? ed.querySelector('#anet') : uEl).focus();
      } else if (id === 'anoc') {
        ed.style.display = 'none';
      } else if (id === 'anos') {
        const user = (ed.querySelector('#auser').value || '').trim();
        if (!AnnotCore.validateUser(user)) { alert('请先输入你的名字'); ed.querySelector('#auser').focus(); return; }
        const note = ed.querySelector('#anet').value.trim();
        const tags = ed.querySelector('#agtag').value.split(/[,，、\s]+/).map(s => s.trim()).filter(Boolean);
        store.set('album_user', user);
        ed.style.display = 'none';
        ANN[curKey] = { n: note, t: tags, u: user, ts: '', p: [] };
        fetch(`${SITE}/annot.cgi`, { method: 'POST', body: JSON.stringify({ key: curKey, user, note, tags }) })
          .then(r => { if (!r.ok) throw new Error('http ' + r.status); return r.text(); })
          .then(txt => { ANN = parseAnn(txt); show(); })
          .catch(() => { show(); alert('保存失败，请检查网络后重试'); });
      } else if (e.target && e.target.dataset && e.target.dataset.p1) {
        const k = e.target.dataset.p1;
        let user = store.get('album_user');
        if (!AnnotCore.validateUser(user)) {
          user = (prompt('你的名字（用于 +1）') || '').trim();
          if (!AnnotCore.validateUser(user)) return;
          store.set('album_user', user);
        }
        // 先拉最新标注，避免用过期副本覆盖别人刚改的标注
        fetch(`${SITE}/annot.cgi`).then(r => r.text()).then(txt => {
          ANN = parseAnn(txt);
          const an = ANN[k];
          if (!an) return;
          const r = AnnotCore.plus1Toggle(an.p || [], user);
          an.p = r.list;
          return fetch(`${SITE}/annot.cgi`, { method: 'POST', body: JSON.stringify({ key: k, ts: an.ts || undefined, user: an.u || '', note: an.n, tags: an.t || [], plus1: r.list }) })
            .then(res => { if (!res.ok) throw new Error('http ' + res.status); return res.text(); })
            .then(t2 => { ANN = parseAnn(t2); show(); });
        }).catch(() => { show(); });
      }
    });
  }

  /* ---------------- 搜索 ---------------- */
  const res = document.getElementById('results');
  if (res) {
    const q0 = (params.get('q') || '').trim();
    const input = document.querySelector('.search input');
    if (input && q0) input.value = q0;
    const chips = [...document.querySelectorAll('.chip[data-f]')];
    let data = [];

    fetch(`${SITE}/assets/search.json`)
      .then(r => r.json())
      .then(d => { data = d.items || d; render(); })
      .catch(() => { res.innerHTML = '<div class="empty">索引加载失败</div>'; });

    function render() {
      const qi = document.querySelector('.search input');
      const q = ((qi && qi.value) || q0 || '').trim();
      const active = chips.filter(c => c.classList.contains('on')).map(c => c.dataset.f);
      const out = data.filter(it => {
        if (q) {
          const hay = [it.c, it.n, it.y, it.d].join(' ');
          if (!hay.includes(q)) return false;
        }
        return active.every(a => {
          const [k, v] = a.split(':');
          return String(it[k] || '') === v;
        });
      });
      res.innerHTML = out.slice(0, 500).map(it =>
        `<a class="tile" href="${SITE}/t/${it.y}/${it.m}/">
           <img loading="lazy" src="${thumbUrl(it.t)}" alt="">
           ${it.k === 'v' ? '<span class="badge">▶</span>' : ''}</a>`).join('')
        || '<div class="empty">没有匹配的照片</div>';
      const cnt = document.getElementById('cnt');
      if (cnt) cnt.textContent = out.length + ' 张';
    }

    chips.forEach(c => c.onclick = () => { c.classList.toggle('on'); render(); });
    const sform = document.querySelector('.search');
    if (sform) sform.addEventListener('submit', e => { e.preventDefault(); render(); });
    const sinp = document.querySelector('.search input');
    if (sinp) sinp.addEventListener('input', render);
  }

  /* ---------------- 人物命名（/f/ 页） ---------------- */
  const pgrid = document.querySelector('.pgrid');
  if (pgrid) {
    const applyPNames = (txt) => {
      const map = {};
      String(txt || '').split('\n').forEach(l => {
        l = l.trim(); if (!l) return;
        try { const o = JSON.parse(l); if (o && o.id != null && o.name) map[String(o.id)] = o.name; } catch (e) {}
      });
      pgrid.querySelectorAll('.person').forEach(el => {
        const b = el.querySelector('.pn');
        if (b && map[el.dataset.pid]) b.textContent = map[el.dataset.pid];
      });
    };
    fetch(`${SITE}/pname.cgi`).then(r => r.text()).then(applyPNames).catch(() => {});
    pgrid.addEventListener('click', e => {
      const btn = e.target && e.target.closest ? e.target.closest('.pnbtn') : null;
      if (!btn) return;
      e.preventDefault();
      const pid = btn.dataset.pid;
      const el = btn.closest('.person');
      const b = el ? el.querySelector('.pn') : null;
      const cur = b ? b.textContent.trim() : '';
      const nm = prompt('这个人是谁？（输入名字）', cur.startsWith('人物 ') ? '' : cur);
      if (nm === null) return;
      fetch(`${SITE}/pname.cgi`, { method: 'POST', body: JSON.stringify({ id: Number(pid), name: nm.trim() }) })
        .then(r => r.text()).then(txt => { applyPNames(txt); if (b && nm.trim()) b.textContent = nm.trim(); })
        .catch(() => alert('保存失败，请重试'));
    });
  }

  /* ---------------- 人物关系图（/r/ 页） ---------------- */
  const relc = document.getElementById('relcanvas');
  if (relc) {
    const ctx = relc.getContext('2d');
    const dpr = window.devicePixelRatio || 1;
    const statEl = document.getElementById('relstat');
    const minEl = document.getElementById('relmin');
    const minVEl = document.getElementById('relminv');
    const qEl = document.getElementById('relq');
    const resetEl = document.getElementById('relreset');
    const degEl = document.getElementById('reldeg');
    const S = { nodes: [], edges: [], rels: {}, sel: new Set(), deg: 2, min: 2, scale: 1, tx: 0, ty: 0, q: '', drag: null, W: 800, H: 500 };
    let pos = {};
    if (minEl) S.min = +minEl.value || 2;
    if (degEl) S.deg = +degEl.value;
    const visible = () => S.edges.filter(e => e.c >= S.min);
    function activeSet() {
      if (!S.sel.size) return null;
      return AnnotCore.reachable(Array.from(S.sel), visible(), S.deg || Infinity);
    }
    function activeEdges() {
      const act = activeSet();
      const es = visible();
      return act ? es.filter(e => act.has(e.a) && act.has(e.b)) : es;
    }
    const activeNodes = (act) => act ? S.nodes.filter(n => act.has(n.id)) : S.nodes;

    function size() {
      S.W = (relc.parentElement && relc.parentElement.clientWidth) || 800;
      S.H = Math.max(420, window.innerHeight - 280);
      relc.width = Math.round(S.W * dpr);
      relc.height = Math.round(S.H * dpr);
      relc.style.height = S.H + 'px';
    }
    function initPos() {
      const n = S.nodes.length || 1;
      const R = 0.42 * Math.min(S.W, S.H);
      S.nodes.forEach((nd, i) => {
        const a = 2 * Math.PI * i / n;
        nd.x = S.W / 2 + R * Math.cos(a);
        nd.y = S.H / 2 + R * Math.sin(a);
        nd.vx = 0; nd.vy = 0; nd.fixed = false;
      });
      pos = {};
      S.nodes.forEach(nd => { pos[nd.id] = nd; });
    }
    function simulate(steps) {
      const act = activeSet();
      const nds = activeNodes(act), es = activeEdges();
      const cx = S.W / 2, cy = S.H / 2;
      const rep = 0.10 * Math.min(S.W, S.H), L0 = 70;
      const pad = (a) => a.r + 4;
      for (let s = 0; s < steps; s++) {
        for (let i = 0; i < nds.length; i++) {
          const a = nds[i];
          for (let j = i + 1; j < nds.length; j++) {
            const b = nds[j];
            let dx = a.x - b.x, dy = a.y - b.y;
            let d2 = dx * dx + dy * dy;
            if (d2 < 1) { dx = Math.random() - 0.5; dy = Math.random() - 0.5; d2 = 1; }
            const d = Math.sqrt(d2), f = rep * rep / d2;
            const fx = dx / d * f, fy = dy / d * f;
            a.vx += fx; a.vy += fy; b.vx -= fx; b.vy -= fy;
          }
        }
        for (const e of es) {
          const a = pos[e.a], b = pos[e.b];
          if (!a || !b) continue;
          const dx = b.x - a.x, dy = b.y - a.y;
          const d = Math.sqrt(dx * dx + dy * dy) || 1;
          const f = (d - L0) * 0.02;
          const fx = dx / d * f, fy = dy / d * f;
          a.vx += fx; a.vy += fy; b.vx -= fx; b.vy -= fy;
        }
        for (const a of nds) {
          a.vx += (cx - a.x) * 0.01;
          a.vy += (cy - a.y) * 0.01;
          a.vx *= 0.8; a.vy *= 0.8;
          if (a.fixed) { a.vx = 0; a.vy = 0; continue; }
          const sp = Math.hypot(a.vx, a.vy);
          if (sp > 8) { a.vx = a.vx / sp * 8; a.vy = a.vy / sp * 8; }
          a.x = Math.max(pad(a), Math.min(S.W - pad(a), a.x + a.vx));
          a.y = Math.max(pad(a), Math.min(S.H - pad(a), a.y + a.vy));
        }
      }
    }
    function draw() {
      const g = ctx;
      g.setTransform(dpr, 0, 0, dpr, 0, 0);
      g.clearRect(0, 0, S.W, S.H);
      g.save();
      g.translate(S.tx, S.ty);
      g.scale(S.scale, S.scale);
      const q = S.q.trim();
      const match = (nd) => !q || nd.name.indexOf(q) >= 0;
      const act = activeSet();
      const es = activeEdges();
      const nds = activeNodes(act);
      for (const e of es) {
        const a = pos[e.a], b = pos[e.b];
        if (!a || !b) continue;
        g.globalAlpha = (q && !(match(a) || match(b))) ? 0.1 : 1;
        g.strokeStyle = '#c8cdd2';
        g.lineWidth = 1 + 2 * Math.log10(e.c);
        g.beginPath(); g.moveTo(a.x, a.y); g.lineTo(b.x, b.y); g.stroke();
        const rel = S.rels[AnnotCore.relKey(e.a, e.b)];
        if (rel) {
          const mx = (a.x + b.x) / 2, my = (a.y + b.y) / 2;
          g.font = '12px system-ui,sans-serif';
          g.textAlign = 'center'; g.textBaseline = 'middle';
          g.lineWidth = 3; g.strokeStyle = '#fff';
          g.strokeText(rel, mx, my);
          g.fillStyle = '#202124';
          g.fillText(rel, mx, my);
        }
      }
      const bh = 8 / S.scale;
      for (const nd of nds) {
        const on = match(nd);
        g.globalAlpha = (q && !on) ? 0.12 : 1;
        g.save();
        g.beginPath(); g.arc(nd.x, nd.y, nd.r, 0, Math.PI * 2);
        g.fillStyle = '#e8eaed'; g.fill();
        g.clip();
        if (nd.img && nd.img.complete && nd.img.naturalWidth) {
          g.drawImage(nd.img, nd.x - nd.r, nd.y - nd.r, nd.r * 2, nd.r * 2);
        }
        g.restore();
        g.beginPath(); g.arc(nd.x, nd.y, nd.r, 0, Math.PI * 2);
        g.strokeStyle = (q && on) ? '#1a73e8' : '#fff';
        g.lineWidth = 2; g.stroke();
        g.font = '12px system-ui,sans-serif';
        g.textAlign = 'center'; g.textBaseline = 'top';
        g.lineWidth = 3; g.strokeStyle = 'rgba(255,255,255,.9)';
        g.strokeText(nd.name, nd.x, nd.y + nd.r + 2);
        g.fillStyle = '#202124';
        g.fillText(nd.name, nd.x, nd.y + nd.r + 2);
        // 勾选框（只看 ta 的直接/间接关联）
        const bx = nd.x + nd.r * 0.72, by = nd.y - nd.r * 0.72;
        const checked = S.sel.has(nd.id);
        g.globalAlpha = 1;
        g.fillStyle = checked ? '#1a73e8' : '#fff';
        g.strokeStyle = '#5f6368';
        g.lineWidth = 1.5 / S.scale;
        g.beginPath(); g.rect(bx - bh, by - bh, bh * 2, bh * 2); g.fill(); g.stroke();
        if (checked) {
          g.strokeStyle = '#fff';
          g.lineWidth = 2 / S.scale;
          g.beginPath();
          g.moveTo(bx - bh * 0.5, by + bh * 0.05);
          g.lineTo(bx - bh * 0.1, by + bh * 0.45);
          g.lineTo(bx + bh * 0.55, by - bh * 0.45);
          g.stroke();
        }
      }
      g.restore();
      g.globalAlpha = 1;
      if (statEl) statEl.textContent = `${nds.length} 人 · ${es.length} 条线` + (S.sel.size ? '（已筛选）' : '');
    }
    function fit() {
      if (!S.nodes.length) return;
      const act = activeSet();
      let x1 = 1e9, y1 = 1e9, x2 = -1e9, y2 = -1e9, any = false;
      for (const nd of activeNodes(act)) {
        any = true;
        x1 = Math.min(x1, nd.x - nd.r); y1 = Math.min(y1, nd.y - nd.r);
        x2 = Math.max(x2, nd.x + nd.r); y2 = Math.max(y2, nd.y + nd.r + 18);
      }
      if (!any) return;
      const pad = 24;
      const k = Math.min((S.W - pad * 2) / Math.max(1, x2 - x1), (S.H - pad * 2) / Math.max(1, y2 - y1));
      S.scale = Math.max(0.3, Math.min(1.5, k));
      S.tx = (S.W - (x2 - x1) * S.scale) / 2 - x1 * S.scale;
      S.ty = (S.H - (y2 - y1) * S.scale) / 2 - y1 * S.scale;
    }
    function toWorld(cx, cy) {
      const r = relc.getBoundingClientRect();
      return { x: (cx - r.left - S.tx) / S.scale, y: (cy - r.top - S.ty) / S.scale };
    }
    function hitNode(x, y) {
      for (const nd of S.nodes) {
        const rr = nd.r + 4 / S.scale;
        if ((x - nd.x) * (x - nd.x) + (y - nd.y) * (y - nd.y) <= rr * rr) return nd;
      }
      return null;
    }

    function zoomAt(mx, my, k) {
      const wx = (mx - S.tx) / S.scale, wy = (my - S.ty) / S.scale;
      S.scale = Math.max(0.3, Math.min(4, S.scale * k));
      S.tx = mx - wx * S.scale; S.ty = my - wy * S.scale;
      draw();
    }
    relc.addEventListener('wheel', (e) => {
      e.preventDefault();
      const r = relc.getBoundingClientRect();
      zoomAt(e.clientX - r.left, e.clientY - r.top, e.deltaY < 0 ? 1.1 : 0.9);
    }, { passive: false });
    const zin = document.getElementById('relzin'), zout = document.getElementById('relzout');
    if (zin) zin.addEventListener('click', () => zoomAt(S.W / 2, S.H / 2, 1.25));
    if (zout) zout.addEventListener('click', () => zoomAt(S.W / 2, S.H / 2, 0.8));

    function hitCheckbox(x, y) {
      const h = 9 / S.scale;
      for (const nd of activeNodes(activeSet())) {
        const bx = nd.x + nd.r * 0.72, by = nd.y - nd.r * 0.72;
        if (Math.abs(x - bx) <= h && Math.abs(y - by) <= h) return nd;
      }
      return null;
    }
    function toggleSel(id) {
      if (S.sel.has(id)) S.sel.delete(id); else S.sel.add(id);
      simulate(120); fit(); draw();
    }
    relc.addEventListener('mousedown', (e) => {
      const p = toWorld(e.clientX, e.clientY);
      const cb = hitCheckbox(p.x, p.y);
      if (cb) { toggleSel(cb.id); return; }
      const nd = hitNode(p.x, p.y);
      if (nd) S.drag = { node: nd, moved: false, ox: p.x - nd.x, oy: p.y - nd.y, sx: e.clientX, sy: e.clientY };
      else S.drag = { pan: true, moved: false, tx: S.tx, ty: S.ty, sx: e.clientX, sy: e.clientY };
    });
    window.addEventListener('mousemove', (e) => {
      const d = S.drag; if (!d) return;
      if (Math.hypot(e.clientX - d.sx, e.clientY - d.sy) > 3) d.moved = true;
      if (d.node) {
        if (!d.moved) return;
        const p = toWorld(e.clientX, e.clientY);
        d.node.x = p.x - d.ox; d.node.y = p.y - d.oy; d.node.fixed = true;
        draw();
      } else if (d.pan && d.moved) {
        S.tx = d.tx + (e.clientX - d.sx); S.ty = d.ty + (e.clientY - d.sy);
        draw();
      }
    });
    window.addEventListener('mouseup', (e) => {
      const d = S.drag; S.drag = null;
      if (!d || d.moved) return;
      if (d.node) { location.href = `${SITE}/f/${d.node.id}/`; return; }
      const p = toWorld(e.clientX, e.clientY);
      const es = activeEdges();
      const idx = AnnotCore.pickEdge(es, pos, p.x, p.y, 8 / S.scale);
      if (idx < 0) return;
      const ed = es[idx];
      const key = AnnotCore.relKey(ed.a, ed.b);
      const nm = prompt('关系（如 父女 / 朋友），留空删除', S.rels[key] || '');
      if (nm === null) return;
      const body = JSON.stringify({ a: Math.min(ed.a, ed.b), b: Math.max(ed.a, ed.b), rel: nm.trim() });
      fetch(`${SITE}/rel.cgi`, { method: 'POST', body })
        .then(r => r.text())
        .then(txt => { S.rels = AnnotCore.parseRels(txt); draw(); })
        .catch(() => alert('保存失败'));
    });

    window.addEventListener('resize', () => { size(); draw(); });
    if (minEl) minEl.addEventListener('input', () => {
      S.min = +minEl.value || 1;
      if (minVEl) minVEl.textContent = String(S.min);
      simulate(300); fit(); draw();
    });
    if (qEl) qEl.addEventListener('input', () => { S.q = qEl.value || ''; draw(); });
    if (degEl) degEl.addEventListener('change', () => { S.deg = +degEl.value || 0; if (S.sel.size) { simulate(120); fit(); } draw(); });
    if (resetEl) resetEl.addEventListener('click', () => { S.sel.clear(); initPos(); simulate(300); fit(); draw(); });

    Promise.all([
      fetch(`${SITE}/r/graph.json`).then(r => r.json()),
      fetch(`${SITE}/rel.cgi`).then(r => r.text()).catch(() => '')
    ]).then(([g, relTxt]) => {
      S.nodes = (g.nodes || []).map(n => ({
        ...n, r: Math.min(34, 14 + 6 * Math.log10((n.photos || 0) + 1)), x: 0, y: 0, vx: 0, vy: 0, fixed: false
      }));
      S.edges = (g.edges || []).map(e => ({ a: e[0], b: e[1], c: e[2] }));
      S.rels = AnnotCore.parseRels(relTxt);
      S.nodes.forEach(nd => {
        const img = new Image();
        img.onload = () => draw();
        img.src = `${SITE}/faces/${nd.id}.jpg`;
        nd.img = img;
      });
      size(); initPos(); simulate(300); fit(); draw();
    }).catch(() => { if (statEl) statEl.textContent = '加载失败'; });
  }

  /* ---------------- 首页「往年今日」（按浏览器今天） ---------------- */
  const otdrow = document.getElementById('otdrow');
  if (otdrow) {
    const now = new Date();
    const mm = String(now.getMonth() + 1).padStart(2, '0');
    const dd = String(now.getDate()).padStart(2, '0');
    const year = now.getFullYear();
    const daySrc = `onthisday/day/${mm}-${dd}`;
    const aD = document.getElementById('otdday'), aM = document.getElementById('otdmonth');
    if (aD) aD.href = `${SITE}/onthisday/day/${mm}-${dd}/`;
    if (aM) aM.href = `${SITE}/onthisday/month/${mm}/`;
    const hideOtd = () => {
      otdrow.style.display = 'none';
      const h = document.getElementById('otdh'); if (h) h.style.display = 'none';
    };
    fetch(`${SITE}/onthisday/day/${mm}-${dd}/list.json`)
      .then(r => r.ok ? r.json() : null)
      .then(d => {
        const all = (d && d.items) || [];
        const picks = [];
        all.forEach((it, k) => {
          if (String(it.d || '').startsWith(year + '年')) return;
          if (picks.length < 24) picks.push([it, k]);
        });
        if (!picks.length) { hideOtd(); return; }
        otdrow.innerHTML = picks.map(([it, k]) =>
          `<a class="tile" href="${SITE}/viewer.html?src=${daySrc}&i=${k}"><img loading="lazy" src="${thumbUrl(it.t)}" alt="">${it.k === 'v' ? '<span class="badge">▶</span>' : ''}</a>`).join('');
      })
      .catch(hideOtd);
  }

  /* ---------------- /onthisday/month/MM/ 往年同月年份列表（不含今年） ---------------- */
  const otdm = document.getElementById('otdmlist');
  if (otdm) {
    const mm = otdm.dataset.mm || '';
    const curYear = new Date().getFullYear();
    fetch(`${SITE}/onthisday/index.json`)
      .then(r => r.ok ? r.json() : null)
      .then(d => {
        const ys = (d && d.months && d.months[mm]) || {};
        const years = Object.keys(ys).map(Number).filter(y => y < curYear).sort((a, b) => b - a);
        if (!years.length) { otdm.innerHTML = '<p class="relhint">没有往年的这个月</p>'; return; }
        otdm.innerHTML = years.map(y =>
          `<a class="month" href="${SITE}/onthisday/month/${y}-${mm}/"><div class="t"><span>${y}年${+mm}月</span><span>${ys[String(y)]} 项</span></div></a>`).join('');
      })
      .catch(() => {});
  }

  /* ---------------- /onthisday/ 页卡片（按浏览器今天） ---------------- */
  const otdDayCard = document.getElementById('otddaycard');
  if (otdDayCard) {
    const now = new Date();
    const mm = String(now.getMonth() + 1).padStart(2, '0');
    const dd = String(now.getDate()).padStart(2, '0');
    const tD = document.getElementById('otddayt'), tM = document.getElementById('otdmontht');
    const mCard = document.getElementById('otdmonthcard');
    if (mCard) mCard.href = `${SITE}/onthisday/month/${mm}/`;
    if (tM) tM.textContent = `往年同月 · ${+mm}月`;
    fetch(`${SITE}/onthisday/day/${mm}-${dd}/list.json`)
      .then(r => r.ok ? r.json() : null)
      .then(d => {
        const n = (d && d.items) ? d.items.length : 0;
        if (!n) { if (tD) tD.textContent = `往年同日 · ${+mm}月${+dd}日（没有照片）`; return; }
        otdDayCard.href = `${SITE}/onthisday/day/${mm}-${dd}/`;
        if (tD) tD.textContent = `往年同日 · ${+mm}月${+dd}日（${n} 项）`;
      })
      .catch(() => {});
  }
})();
