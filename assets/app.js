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
  return { validateUser, plus1Toggle, fmtTime };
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

    fetch(`${SITE}/${src}/list.json`)
      .then(r => r.json())
      .then(d => { items = d.items || []; buildStrip(); show(); })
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
      if (!items.length) { stage.textContent = '空'; return; }
      i = (i % items.length + items.length) % items.length;
      const it = items[i];
      const orig = url(it);
      if (it.k === 'v') {
        // 优先用网页版 MP4（浏览器都能播），没有则回退原文件
        const play = it.w || orig;
        stage.innerHTML = `<video src="${play}" controls autoplay playsinline></video>`;
        const v = stage.querySelector('video');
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
      info.innerHTML = parts.join('');
      acts.innerHTML =
        `<a class="act" target="_blank" href="${orig}">🔍 查看原图</a>` +
        `<a class="act" href="${orig}" download="${esc(it.n)}">⬇ 下载原文件</a>` +
        (it.p ? `<a class="act" href="${SITE}/p/${it.p}/">📍 在地点中</a>` : '') +
        `<a class="act" href="javascript:void(0)" id="anotbtn">📝 标注</a>`;
      [...strip.children].forEach((c, k) => c.classList.toggle('on', k === i));
      document.title = it.d + ' · 相册';
      history.replaceState(null, '', `?src=${src}&i=${i}`);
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
      const q = (document.querySelector('.search input')?.value || q0 || '').trim();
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
    document.querySelector('.search')?.addEventListener('submit', e => { e.preventDefault(); render(); });
    document.querySelector('.search input')?.addEventListener('input', render);
  }
})();
