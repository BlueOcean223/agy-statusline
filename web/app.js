// Side panel (AUX_PANE) — Antigravity Tonal Quiet UI:
// Overview (dual rings, token split bar, dedicated speed card, quota + projected forecast, subagents),
// Turns, Usage (today KPIs, range-scoped stacked bar chart + daily table, standalone calendar heatmap,
// day drill-down, weekly quota forecasts), Theme (8 live palettes + look controls), and Settings
// (unified health/update banner, M3 switches, segment pill cloud, collapsible tips, debug relaunch).
(() => {
  const $ = (id) => document.getElementById(id);
  const convSelect = $('conv-select');
  const livePill = $('live-pill');
  const liveLabel = $('live-label');
  const connBanner = $('conn-banner');
  const stripBox = $('strip-box');
  const stripEl = $('status-strip');
  const toggleStripBtn = $('btn-toggle-strip');
  const turnsCountEl = $('turns-count');
  const updateDot = $('update-dot');
  const panelOverview = $('panel-overview');
  const panelTurns = $('panel-turns');
  const panelUsage = $('panel-usage');
  const panelTheme = $('panel-theme');
  const panelSettings = $('panel-settings');

  const params = new URLSearchParams(location.search);
  const hostConvId = window.sidecar?.conversationId || params.get('conversationId') || '';
  let selectedConvId = hostConvId;
  let activeTab = 'overview';
  let stripCollapsed = false;

  // Settings / Theme draft merged onto `last.config` for instant live previews before debounced save.
  let draft = null;
  let saveTimer = 0;
  let lastJson = '';
  let last = null;

  // Settings local UI state (persists across renders)
  let openTip = '';
  let diagOpen = false;
  let curLang = 'zh';

  // Usage tab + standalone calendar heatmap state
  let usageSpan = 7; // 7 | 30 | 'all'
  let usageData = null;
  let usageLoading = false;
  let heatmapData = null;
  let heatmapLoading = false;
  let hmMetric = 'usd'; // 'usd' | 'tokens' | 'calls'
  let usageDayDate = null;
  let usageDayData = null;
  let usageHoverCard = null;
  let usageDayRefreshTimer = 0;
  let usageDayReqSeq = 0;
  let dayView = 'calls'; // 'calls' | 'conv'
  let daySrc = 'all'; // 'all' | 'desktop' | 'cli'
  let dayModel = '';
  let dayConv = '';
  let dayOnlyMiss = false;
  let dayLimit = 600;

  // Checkpoint viewer state (persists across 1.5s polls while open)
  let ckptOpenConvId = null;
  let ckptData = null;
  let ckptLoading = false;
  let ckptReqSeq = 0;

  // Context breakdown expanded category (persists across 1.5s polls for the active conversation)
  let ctxBdConvId = null;
  let ctxBdOpenKind = null;

  // Last pushed dynamic sidecar tab title (Antigravity 2.38+ `window.sidecar.ui.setTabTitle`)
  let lastTabTitle = undefined;

  // Live status & update center caches
  let liveStatus = null;
  let updateStatus = null;
  let updatePollTimer = 0;

  // ---------------------------------------------------------------- scheme sync
  function syncScheme() {
    if (!getComputedStyle(document.documentElement).getPropertyValue('--background').trim()) {
      document.documentElement.dataset.theme = matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light';
      return;
    }
    const probe = document.createElement('span');
    probe.style.cssText = 'position:absolute;visibility:hidden;color:var(--background, #15171b)';
    document.documentElement.appendChild(probe);
    const c = getComputedStyle(probe).color;
    probe.remove();
    const nums = (c.match(/[\d.]+/g) || []).map(Number);
    if (nums.length >= 3) {
      const scale = c.startsWith('color(') ? 1 : 255;
      const [r, g, b] = nums.slice(0, 3).map((v) => v / scale);
      document.documentElement.dataset.theme = 0.2126 * r + 0.7152 * g + 0.0722 * b < 0.5 ? 'dark' : 'light';
    }
  }
  const isDarkTheme = () => document.documentElement.dataset.theme === 'dark';
  syncScheme();
  matchMedia('(prefers-color-scheme: dark)').addEventListener('change', () => {
    syncScheme();
    if (last) {
      renderStrip(last);
      if (activeTab === 'theme') renderTheme(last, true);
    }
  });
  window.addEventListener('message', (e) => {
    if (e.data?.type === 'theme-change') {
      requestAnimationFrame(() => {
        syncScheme();
        if (last) {
          renderStrip(last);
          if (activeTab === 'theme') renderTheme(last, true);
        }
      });
    }
  });

  // ---------------------------------------------------------------- header controls & tabs
  function effectiveLang(p = last) {
    const c = activeConfig(p);
    const raw = c.panel_lang || 'zh';
    if (raw === 'en') return 'en';
    if (raw === 'auto') return c.ui_zh ? 'zh' : 'en';
    return 'zh';
  }
  const isEn = () => effectiveLang() === 'en';
  const tr = (zh, en) => (isEn() ? en : zh);

  function syncStaticLang() {
    const en = isEn();
    curLang = en ? 'en' : 'zh';
    document.documentElement.lang = en ? 'en' : 'zh-CN';
    if (convSelect) {
      convSelect.title = en
        ? 'Switch conversation (follows the active pane by default)'
        : '切换查看的对话（默认自动跟随当前窗格对话）';
    }
    if (toggleStripBtn) {
      toggleStripBtn.title = en ? 'Expand or collapse statusline preview' : '展开或收起顶部状态栏预览';
      toggleStripBtn.textContent = en
        ? (stripCollapsed ? 'Preview ▸' : 'Preview ▾')
        : (stripCollapsed ? '预览 ▸' : '预览 ▾');
    }
    const tabLabels = en
      ? { overview: 'Overview', turns: 'Turns', usage: 'Usage', theme: 'Theme', settings: 'Settings' }
      : { overview: '概览', turns: '调用', usage: '用量', theme: '外观', settings: '设置' };
    for (const btn of document.querySelectorAll('.tab')) {
      const lbl = tabLabels[btn.dataset.tab];
      if (!lbl) continue;
      if (btn.firstChild && btn.firstChild.nodeType === 3) {
        btn.firstChild.nodeValue = lbl + (btn.childNodes.length > 1 ? ' ' : '');
      } else if (btn.childNodes.length === 0) {
        btn.textContent = lbl;
      }
    }
    if (updateDot) updateDot.title = en ? 'Update available' : '有新版本可用';
  }

  function setStripCollapsed(collapsed) {
    stripCollapsed = !!collapsed;
    stripBox?.classList.toggle('hidden', stripCollapsed);
    if (toggleStripBtn) {
      toggleStripBtn.textContent = isEn()
        ? (stripCollapsed ? 'Preview ▸' : 'Preview ▾')
        : (stripCollapsed ? '预览 ▸' : '预览 ▾');
    }
  }
  toggleStripBtn?.addEventListener('click', () => setStripCollapsed(!stripCollapsed));

  function switchTab(tab) {
    activeTab = tab;
    for (const b of document.querySelectorAll('.tab')) b.classList.toggle('active', b.dataset.tab === tab);
    panelOverview.classList.toggle('hidden', activeTab !== 'overview');
    panelTurns.classList.toggle('hidden', activeTab !== 'turns');
    panelUsage.classList.toggle('hidden', activeTab !== 'usage');
    panelTheme.classList.toggle('hidden', activeTab !== 'theme');
    panelSettings.classList.toggle('hidden', activeTab !== 'settings');
    hideHoverCard();
    if (activeTab !== 'theme' && seasonPreview) seasonPreview.pause();
    // Auto-expand statusbar preview when entering Theme tab so live edits are immediately visible.
    if (activeTab === 'theme' && stripCollapsed) setStripCollapsed(false);
    if (activeTab === 'usage') {
      loadUsage();
      if (!heatmapData) loadHeatmapData(true);
    }
    if (activeTab === 'settings') {
      refreshUpdateStatus();
      updateLiveStatus();
    }
    if (last) renderPanels(last, true);
  }
  for (const btn of document.querySelectorAll('.tab')) {
    btn.addEventListener('click', () => switchTab(btn.dataset.tab));
  }

  convSelect.addEventListener('change', () => {
    selectedConvId = convSelect.value;
    if (ckptOpenConvId && ckptOpenConvId !== selectedConvId) {
      ckptReqSeq++;
      ckptOpenConvId = null;
      ckptData = null;
      ckptLoading = false;
    }
    lastJson = '';
    poll();
  });

  // ---------------------------------------------------------------- helpers & formatting
  const postJson = (path, body) => {
    const f = window.sidecar?.fetch ? window.sidecar.fetch.bind(window.sidecar) : fetch;
    return f(path, { method: 'POST', body: JSON.stringify(body || {}) });
  };
  const secureGet = (path) => {
    const f = window.sidecar?.fetch ? window.sidecar.fetch.bind(window.sidecar) : fetch;
    return f(path, { method: 'GET', cache: 'no-store' });
  };
  function esc(s) {
    return String(s ?? '').replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;');
  }
  function fmtTok(n) {
    const v = Number(n) || 0;
    const a = Math.abs(v);
    if (a >= 1e9) return (v / 1e9).toFixed(2).replace(/\.?0+$/, '') + 'B';
    if (a >= 1e6) return (v / 1e6).toFixed(a >= 1e7 ? 1 : 2).replace(/\.?0+$/, '') + 'M';
    if (a >= 1e3) return (v / 1e3).toFixed(a >= 1e5 ? 0 : 1).replace(/\.0$/, '') + 'k';
    return String(Math.round(v));
  }
  function fmtUsd(n) {
    const v = Number(n) || 0;
    if (v === 0) return '$0.00';
    if (v < 0.01) return '$' + v.toFixed(4);
    if (v < 1) return '$' + v.toFixed(3);
    if (v >= 100) return '$' + Math.round(v).toLocaleString('en-US');
    return '$' + v.toFixed(2);
  }
  function fmtUsdShort(n) {
    const v = Number(n) || 0;
    if (v === 0) return '$0';
    if (v < 1) return '$' + v.toFixed(2);
    if (v >= 100) return '$' + Math.round(v);
    return '$' + v.toFixed(1);
  }
  const pct = (f, d = 1) => (f == null ? '—' : (f * 100).toFixed(d) + '%');
  const pad = (n) => String(n).padStart(2, '0');
  const hms = (ms) => { const d = new Date(ms); return `${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}`; };
  const hm = (ms) => { const d = new Date(ms); return `${pad(d.getHours())}:${pad(d.getMinutes())}`; };
  const mdHm = (ms) => { const d = new Date(ms); return `${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`; };
  const md = (ms) => { const d = new Date(ms); return `${pad(d.getMonth() + 1)}-${pad(d.getDate())}`; };
  const dateKeyLocal = (d) => `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
  function parseLocalDate(str) {
    const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(String(str || ''));
    return m ? new Date(Number(m[1]), Number(m[2]) - 1, Number(m[3])) : new Date();
  }
  function fmtDur(sec) {
    if (!(sec > 0)) return '—';
    const h = Math.floor(sec / 3600), m = Math.floor((sec % 3600) / 60), s = Math.floor(sec % 60);
    return h ? `${h}h ${m}m` : m ? `${m}m ${s}s` : `${s}s`;
  }
  function fmtLeft(ms) {
    const sec = Math.max(0, (ms - Date.now()) / 1000);
    const d = Math.floor(sec / 86400);
    return d ? `${d}d ${Math.floor((sec % 86400) / 3600)}h` : fmtDur(sec);
  }
  function fmtAgo(ms) {
    if (!ms) return tr('尚未', 'never');
    const sec = Math.max(0, Math.floor((Date.now() - ms) / 1000));
    if (sec < 60) return tr(`${sec} 秒前`, `${sec}s ago`);
    if (sec < 3600) return tr(`${Math.floor(sec / 60)} 分钟前`, `${Math.floor(sec / 60)}m ago`);
    if (sec < 86400) return tr(`${Math.floor(sec / 3600)} 小时前`, `${Math.floor(sec / 3600)}h ago`);
    return tr(`${Math.floor(sec / 86400)} 天前`, `${Math.floor(sec / 86400)}d ago`);
  }
  function ringSvg(percent, colorCss) {
    const clamped = Math.max(0, Math.min(100, Number(percent) || 0));
    const r = 19, circ = 2 * Math.PI * r;
    const dash = (circ * clamped) / 100;
    return `<svg class="ring-svg" viewBox="0 0 48 48" aria-hidden="true">
      <circle cx="24" cy="24" r="${r}" fill="none" stroke="var(--cell-off)" stroke-width="4.8"/>
      <circle cx="24" cy="24" r="${r}" fill="none" stroke="${colorCss}" stroke-width="4.8" stroke-linecap="round" stroke-dasharray="${dash.toFixed(1)} ${circ.toFixed(1)}"/>
    </svg>`;
  }
  function sparkAreaSvg(series, colorCss, gradId) {
    if (!Array.isArray(series) || series.length < 2) return '';
    const w = 260, h = 28;
    const min = Math.min(...series), max = Math.max(...series);
    const span = Math.max(1, max - min);
    const pts = series.map((v, i) => {
      const x = ((i / (series.length - 1)) * w).toFixed(1);
      const y = (h - 3 - ((v - min) / span) * (h - 6)).toFixed(1);
      return `${x},${y}`;
    }).join(' ');
    const areaPts = `${pts} ${w},${h} 0,${h}`;
    return `<svg class="spark-svg" viewBox="0 0 ${w} ${h}" preserveAspectRatio="none" aria-hidden="true">
      <defs>
        <linearGradient id="${gradId}" x1="0" y1="0" x2="0" y2="1">
          <stop offset="0%" stop-color="${colorCss}" stop-opacity="0.26"/>
          <stop offset="100%" stop-color="${colorCss}" stop-opacity="0"/>
        </linearGradient>
      </defs>
      <polygon fill="url(#${gradId})" points="${areaPts}"/>
      <polyline fill="none" stroke="${colorCss}" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" points="${pts}"/>
    </svg>`;
  }
  const kv = (k, v) => `<div class="kv-row"><span class="kv-k">${k}</span><span class="kv-v">${v}</span></div>`;

  const MISS_CAUSE = {
    user: ['your pause', '你隔了 1 分钟以上才发下一条消息', 'Idle over 1 minute before your next message'],
    turn: ['agent pause', '一轮中间停了 1 分钟以上（长命令、等你批准、等子代理）', 'Paused over 1 minute mid-turn (long command, approval, or subagent)'],
    wait: ['pause', '隔了 1 分钟以上才发下一次请求（agy CLI）', 'Waited over 1 minute before next request (agy CLI)'],
    compact: ['compaction', '上下文刚被压缩或截短', 'Context was just compacted or truncated'],
    model: ['model switch', '换了模型（新模型的缓存是空的）', 'Switched model (cold cache on new model)'],
    other: ['other', '间隔不到 1 分钟也没命中（服务端缓存未接上或前缀变化）', 'Missed within 1 minute (server cache eviction or prefix change)'],
  };
  const missCauseDesc = (k) => (isEn() ? MISS_CAUSE[k]?.[2] : MISS_CAUSE[k]?.[1]) || k;
  const MISS_ORDER = ['user', 'turn', 'wait', 'compact', 'model', 'other'];
  function missNote(m) {
    if (!m) return '';
    // The status bar's wording (web/bar.js, loaded first); the panel and the bar explain a miss alike.
    const lang = effectiveLang();
    const why = window.__agyBar?.missExplain(m, lang) || missCauseDesc(m.cause);
    return isEn()
      ? `Cache miss: ~${Number(m.tok || 0).toLocaleString()} uncached tokens, +${fmtUsd(m.usd)} extra\nCause: ${why}`
      : `缓存未命中：约 ${Number(m.tok || 0).toLocaleString()} token 未走缓存，多花约 ${fmtUsd(m.usd)}\n原因：${why}`;
  }
  function formatResetTip(resets) {
    if (!Array.isArray(resets) || !resets.length) return '';
    return resets.map((r) => isEn()
      ? `↺ Early reset (${r.name || r.bucketId}): ${mdHm(r.atMs)}, was ${(r.fromUsed * 100).toFixed(1)}% used, planned ${mdHm(r.wasResetMs)}`
      : `↺ 提前重置（${r.name || r.bucketId}）：${mdHm(r.atMs)} 重置前已用 ${(r.fromUsed * 100).toFixed(1)}%，原定 ${mdHm(r.wasResetMs)} 重置`
    ).join('\n');
  }

  async function toggleCheckpointViewer(convId) {
    if (ckptOpenConvId === convId) {
      ckptReqSeq++;
      ckptOpenConvId = null;
      ckptData = null;
      ckptLoading = false;
      if (last) renderOverview(last);
      return;
    }
    const seq = ++ckptReqSeq;
    ckptOpenConvId = convId;
    ckptData = null;
    ckptLoading = true;
    if (last) renderOverview(last);
    try {
      const res = await secureGet(`/api/checkpoint?conversationId=${encodeURIComponent(convId)}`);
      const next = res.ok ? await res.json() : { err: 'HTTP ' + res.status };
      if (seq !== ckptReqSeq || ckptOpenConvId !== convId) return;
      ckptData = next;
    } catch (e) {
      if (seq !== ckptReqSeq || ckptOpenConvId !== convId) return;
      ckptData = { err: e.message };
    } finally {
      if (seq === ckptReqSeq && ckptOpenConvId === convId) {
        ckptLoading = false;
        if (last && activeTab === 'overview') renderOverview(last);
      }
    }
  }

  const MODEL_COLORS = [
    'var(--k-model)', 'var(--k-context)', 'var(--k-cache)', 'var(--k-quota)',
    'var(--k-cost)', 'var(--k-git)', 'var(--k-timing)', 'var(--k-tokens)',
  ];
  function modelColor(name, legend) {
    const idx = (legend || []).findIndex((x) => x.name === name);
    return MODEL_COLORS[(idx >= 0 ? idx : 7) % MODEL_COLORS.length];
  }

  // Active config (merging pending draft edits)
  function activeConfig(p) {
    const base = (p && p.config) || {};
    return draft ? { ...base, ...draft } : base;
  }

  function syncHeaderDynamic(p) {
    if (!p) return;
    const recents = p.recent || [];
    const hostEntry = hostConvId ? recents.find((c) => c.id === hostConvId) : recents[0];
    const autoLabel = (hostConvId ? tr('当前窗格 · ', 'Active pane · ') : tr('自动 · ', 'Auto · ')) + (hostEntry?.title || recents[0]?.title || '');
    convSelect.innerHTML = `<option value="${esc(hostConvId)}" ${selectedConvId === hostConvId ? 'selected' : ''}>${esc(autoLabel)}</option>` +
      recents.filter((c) => c.id !== hostConvId).map((c) =>
        `<option value="${esc(c.id)}" ${c.id === selectedConvId ? 'selected' : ''}>${esc(c.title)}</option>`).join('');
    if (!panelConnErr) {
      const running = !!barView(p).main.running;
      livePill.classList.toggle('running', running);
      liveLabel.textContent = p.activity || (running ? tr('运行中', 'Running') : tr('空闲', 'Idle'));
    }
  }

  function scheduleSave(patch) {
    const prevLang = curLang;
    draft = { ...(draft || {}), ...patch };
    const nextLang = effectiveLang();
    const langChanged = nextLang !== prevLang;
    clearTimeout(saveTimer);
    saveTimer = setTimeout(async () => {
      const sent = draft;
      try {
        const res = await postJson('/api/config', sent);
        if (!res.ok) throw new Error('HTTP ' + res.status);
        setSaveState(tr('已保存 ✓', 'Saved ✓'), false, true);
        if (draft === sent) draft = null;
        lastJson = '';
        await poll();
      } catch (e) {
        setSaveState(tr('保存失败：', 'Save failed: ') + e.message, true, false);
      }
    }, 350);
    if (langChanged) syncStaticLang();
    if (last) {
      renderStrip(last);
      syncTabTitle(last);
      if (langChanged) {
        syncHeaderDynamic(last);
        renderPanels(last, true);
      } else if (activeTab === 'theme') renderTheme(last, true);
    }
    setSaveState(tr('保存中…', 'Saving…'));
  }
  function setSaveState(text, bad = false, ok = false) {
    const targets = activeTab === 'theme'
      ? [$('theme-save-state'), $('season-save-state')]
      : [$('save-state')];
    for (const n of targets) {
      if (!n) continue;
      n.textContent = text;
      n.classList.toggle('bad', !!bad);
      n.classList.toggle('ok', !!ok);
    }
  }

  // ---------------------------------------------------------------- dynamic sidecar tab title (2.38+)
  function syncTabTitle(p) {
    const fn = window.sidecar?.ui?.setTabTitle;
    if (typeof fn !== 'function') return;
    const c = activeConfig(p);
    let next = null;
    if (p && c.dynamic_tab_title !== false) {
      const v = barView(p);
      const m = v.main || {};
      if (m.calls > 0) {
        const ctxPart = m.ctxMax > 0
          ? `${Math.round(((m.ctxUsed || 0) / m.ctxMax) * 100)}%`
          : m.ctxUsed > 0 ? fmtTok(m.ctxUsed) : '';
        const costPart = fmtUsd(v.costConv);
        const core = [ctxPart, costPart].filter(Boolean).join(' · ');
        if (core) next = (m.running ? '● ' : '') + core;
      }
    }
    if (next === lastTabTitle) return;
    lastTabTitle = next;
    try { fn(next); } catch (e) {}
  }

  // ---------------------------------------------------------------- sticky status strip preview
  function renderStrip(p) {
    if (!window.__agyBar || !p.bar) return;
    const c = activeConfig(p);
    if (c.bar_enabled === false) {
      stripEl.classList.remove('agy-statusline-bar');
      stripEl.innerHTML = `<div class="strip-off">${tr('状态栏已关闭', 'Statusline disabled')}</div>`;
      return;
    }
    const bar = {
      ...p.bar,
      opts: { ...(p.bar.opts || {}), enabled: true, seg: c.bar_segments || {}, look: c.bar_look || {}, lang: effectiveLang(p) },
    };
    window.__agyBar.renderInto(stripEl, bar, p.id, isDarkTheme(), c.bar_look || null, null);
  }

  // Shared helper: render Weekly Quota Forecast sub-cards (used in both Overview and Usage)
  function renderForecastSubcards(forecasts, compact = false) {
    if (!Array.isArray(forecasts) || !forecasts.length) return '';
    return forecasts.map((f) => {
      const capParts = [];
      if (f.capUsd) capParts.push(`$${Number(f.capUsd).toLocaleString('en-US')}`);
      if (f.capTokens) capParts.push(`${fmtTok(f.capTokens)} tok`);
      const mix = f.mix && typeof f.mix === 'object' ? f.mix : null;
      const capQual = mix
        ? tr('仅本账号时段', 'this account only') + (mix.rough ? tr('，很粗', ', rough') : '')
        : f.capExact ? tr('按周期起点', 'exact cycle start') : tr('按整日估算', 'full-day est.');
      const capWait = mix
        ? tr('cap：等待中（换过账号）', 'cap: waiting (account switched)')
        : tr('cap 样本收集中', 'collecting cap samples');
      const capStr = capParts.length ? `cap ≈ ${capParts.join(' / ')} (${capQual})` : capWait;
      const mixTip = !mix ? '' : '\n' + (mix.spans
        ? tr(
          `本周期换过账号：只算本账号在用的 ${mix.spans} 段时间（花费 ${fmtUsd(mix.usd)}，已用增加 ${(mix.used * 100).toFixed(1)}%）` +
            (mix.cliOff ? '；agy CLI 登录其他账号期间的调用不计' : '') + (mix.waiting ? '；本账号新增满 5% 后再推算 cap' : ''),
          `Accounts were switched this cycle: only the ${mix.spans} period(s) this account was in use count (${fmtUsd(mix.usd)}, +${(mix.used * 100).toFixed(1)}% used)` +
            (mix.cliOff ? '; agy CLI calls made while signed in to another account are left out' : '') + (mix.waiting ? '; cap appears once this account has used 5% more' : ''))
        : tr('本周期换过账号，本账号的花费还没开始统计', 'Accounts were switched this cycle; this account has no tracked spend yet'));
      const use24 = f.proj24h != null;
      const proj = use24 ? f.proj24h : f.projWeek;
      const fullAt = use24 ? f.fullAt24h : f.fullAtWeek;
      const estStr = fullAt
        ? tr(`预计耗尽 ${mdHm(fullAt)}`, `est. empty ${mdHm(fullAt)}`)
        : proj != null
          ? tr(`预计重置时约 ${Math.round(proj * 100)}%`, `est. ${Math.round(proj * 100)}% at reset`)
          : '—';
      const basis = use24
        ? tr(`按近 ${Math.round(f.spanH)}h 速度`, `based on last ${Math.round(f.spanH)}h`)
        : tr(`按本周均速（已过 ${Math.round(f.elapsedH)}h）`, `week avg (${Math.round(f.elapsedH)}h elapsed)`);
      const earlyBadge = f.earlyReset
        ? `<span class="reset-tag" title="${esc(tr(
            `本周期始于提前重置：重置前已用 ${(f.earlyReset.fromUsed * 100).toFixed(1)}%，原定 ${mdHm(f.earlyReset.wasResetMs)} 重置`,
            `Cycle started from an early reset: was ${(f.earlyReset.fromUsed * 100).toFixed(1)}% used, planned ${mdHm(f.earlyReset.wasResetMs)}`
          ))}">↺ ${tr('提前重置', 'early reset')}</span>`
        : '';
      const usedPct = Math.max(0, Math.min(100, Math.round((Number(f.used) || 0) * 100)));
      const estColor = fullAt ? 'var(--warning)' : 'var(--k-quota)';
      const barColor = fullAt ? 'var(--warning)' : 'var(--k-quota)';
      const pastHtml = !compact && Array.isArray(f.pastCycles) && f.pastCycles.length
        ? `<div class="past-cycles">${tr('历史周期：', 'Past cycles: ')}${f.pastCycles.map((c) => {
            const range = `${md(c.startMs)}~${md(c.endMs)}`;
            const cap = c.capUsd ? `cap≈$${Number(c.capUsd).toLocaleString('en-US')}` : fmtUsd(c.usd);
            return `${range}${c.early ? '↺' : ''}${c.mix ? '⇄' : ''} ${cap} (${Math.round(c.used * 100)}%)`;
          }).join(' · ')}</div>`
        : '';
      const tip = tr(
        `本周期（${f.startMs ? mdHm(f.startMs) : '—'} 起）本机已计 ${fmtUsd(f.cycleUsd)} / ${fmtTok(f.cycleTokens)} tok；多设备共享时估值会有偏差`,
        `This cycle (since ${f.startMs ? mdHm(f.startMs) : '—'}): ${fmtUsd(f.cycleUsd)} / ${fmtTok(f.cycleTokens)} tok on this machine; shared accounts may vary`
      ) + mixTip;
      if (compact) {
        return `<div class="forecast-sub" title="${esc(tip)}">
          <div class="forecast-sub-head">
            <span style="color:${estColor}">${esc(f.label)} · ${estStr}${earlyBadge}</span>
            <span class="tonal-tag ${fullAt ? 'warn' : 'pri'}">${capParts.length ? 'cap ≈ ' + capParts.join(' / ') : mix ? tr('等待中（换过账号）', 'waiting (switched)') : tr('样本收集中', 'collecting')}</span>
          </div>
          <div class="forecast-sub-meta">${tr(`已用 ${usedPct}% · 本周期已计 ${fmtUsd(f.cycleUsd)} · 重置 ${f.resetMs ? mdHm(f.resetMs) : '—'}`, `${usedPct}% used · ${fmtUsd(f.cycleUsd)} this cycle · resets ${f.resetMs ? mdHm(f.resetMs) : '—'}`)} · ${basis}</div>
        </div>`;
      }
      return `<div class="forecast-sub" title="${esc(tip)}">
        <div class="forecast-sub-head">
          <span style="color:var(--k-quota)">${esc(f.label)} ${tr('每周额度', 'weekly')} · ${usedPct}% used${earlyBadge}</span>
          <span style="color:${fullAt ? 'var(--warning)' : 'var(--fg)'}">${estStr}</span>
        </div>
        <div class="q-track" style="margin:3px 0"><i style="width:${usedPct}%;background:${barColor}"></i></div>
        <div class="forecast-sub-meta">${capStr} · ${tr('重置', 'resets')} ${f.resetMs ? mdHm(f.resetMs) : '—'} · ${basis}</div>
        ${pastHtml}
      </div>`;
    }).join('');
  }

  // What the panel shows that the status bar shows too (context, last call, cost, quota, running)
  // comes from the bar's view of the conversation. The panel snapshot tests mirror these reads
  // (`as_shown` in src/live/panel.rs): change both together.
  const barView = (p) => p.bar?.views?.[p.id] || { main: {}, quota: [] };

  const CTX_BD_META = {
    tools: ['内置工具', 'Built-in tools', 'var(--k-model)'],
    mcp: ['MCP 工具', 'MCP tools', 'var(--k-quota)'],
    system: ['系统提示词', 'System prompt', 'var(--k-cache)'],
    rules: ['规则', 'Rules', 'var(--k-cost)'],
    skills: ['技能', 'Skills', 'var(--k-git)'],
    subagents: ['子代理', 'Subagents', 'var(--k-agent)'],
    plugins: ['插件', 'Plugins', 'var(--k-timing)'],
    workflows: ['工作流', 'Workflows', 'var(--k-tokens)'],
    flows: ['流程', 'Flows', 'var(--k-tokens)'],
    chat: ['对话历史', 'Conversation', 'var(--k-context)'],
    other: ['其他', 'Other', 'var(--fg-muted)'],
  };
  const ctxBdMeta = (kind) => {
    const row = CTX_BD_META[kind];
    return row ? [isEn() ? row[1] : row[0], row[2]] : [kind, 'var(--fg-muted)'];
  };

  // ---------------------------------------------------------------- Overview tab
  function renderOverview(p) {
    if (ctxBdConvId !== p.id) {
      ctxBdConvId = p.id;
      ctxBdOpenKind = null;
    }
    const { ctx, cache, tokens: t, speed } = p;
    const v = barView(p);
    const m = v.main;
    const ctxUsed = m.ctxUsed || 0;
    const ctxMax = m.ctxMax || 0;
    const compactions = m.compactions || 0;
    // `null` when the last call had nothing to hit (no input, no cache read): shown as "—".
    const lastHit = m.cacheHit;
    const ctxPct = ctxMax ? (ctxUsed / ctxMax) * 100 : 0;
    const ctxColor = ctxPct >= 85 ? 'var(--k-crit)' : ctxPct >= 65 ? 'var(--k-warn)' : 'var(--k-context)';
    const cacheHitPct = (lastHit || 0) * 100;

    // Checkpoint viewer button & expandable summary box
    const ckptBtn = compactions > 0
      ? `<button type="button" class="pill-btn sm" id="btn-view-ckpt">${ckptOpenConvId === p.id ? tr('收起摘要', 'Hide summary') : tr(`压缩 ${compactions}×`, `Compact ${compactions}×`)}</button>`
      : `<span style="color:var(--fg-faint)">${tr('压缩 0×', 'Compact 0×')}</span>`;
    let ckptBoxHtml = '';
    if (ckptOpenConvId === p.id) {
      if (ckptLoading) {
        ckptBoxHtml = `<div class="ckpt-box"><div class="ckpt-meta">${tr('读取压缩摘要中…', 'Loading compaction summary…')}</div></div>`;
      } else if (ckptData?.err) {
        ckptBoxHtml = `<div class="ckpt-box"><div class="ckpt-head"><span>${tr('上下文压缩查看器', 'Compaction Summary Viewer')}</span><button type="button" class="pill-btn sm" id="btn-close-ckpt">${tr('收起', 'Close')}</button></div><div class="ckpt-meta">${esc(ckptData.err)}</div></div>`;
      } else if (ckptData) {
        const atStr = ckptData.at ? mdHm(ckptData.at) : '—';
        ckptBoxHtml = `
          <div class="ckpt-box">
            <div class="ckpt-head">
              <span>${tr(`最近一次压缩摘要（共 ${ckptData.n} 次 · #${ckptData.step} · ${atStr}）`, `Latest compaction (${ckptData.n} total · #${ckptData.step} · ${atStr})`)}</span>
              <button type="button" class="pill-btn sm" id="btn-close-ckpt">${tr('收起', 'Close')}</button>
            </div>
            <div class="ckpt-meta">${tr(`截断前用户请求 ${ckptData.requests} 条 · Artifacts ${ckptData.artifacts} 个`, `${ckptData.requests} requests before trim · ${ckptData.artifacts} artifacts`)} · ${esc(ckptData.log || '')}</div>
            <pre class="ckpt-summary">${esc(ckptData.summary || tr('（日志中未找到 <summary> 区块）', '(No <summary> block found in transcript)'))}</pre>
          </div>`;
      }
    }

    // Token distribution bar segments
    const totTok = Math.max(1, Number(t.total) || 0);
    const segBarParts = [
      [t.cache, 'var(--k-cache)', `${tr('缓存读取', 'Cache read')} ${fmtTok(t.cache)}`],
      [t.fresh, 'var(--k-model)', `${tr('未缓存输入', 'Fresh input')} ${fmtTok(t.fresh)}`],
      [t.cacheWrite, 'var(--k-quota)', `${tr('缓存写入', 'Cache write')} ${fmtTok(t.cacheWrite)}`],
      [t.out, 'var(--k-cost)', `${tr('模型输出', 'Output')} ${fmtTok(t.out)}`],
    ].filter(([val]) => val > 0);
    const splitBarHtml = t.total > 0
      ? `<div class="split-bar">${segBarParts.map(([val, col, tip]) =>
          `<span style="width:${((val / totTok) * 100).toFixed(2)}%;background:${col}" title="${esc(tip)}"></span>`
        ).join('')}</div>`
      : '';

    const ms = cache.missSummary || { count: cache.misses || 0, usd: 0, by: {} };
    const missPillsHtml = ms.count > 0
      ? `<div class="miss-pills">
          <span class="miss-chip">${tr(`缓存未命中 ${ms.count}× · +${fmtUsd(ms.usd)}`, `Cache misses ${ms.count}× · +${fmtUsd(ms.usd)}`)}</span>
          ${MISS_ORDER.filter((k) => ms.by && ms.by[k]).map((k) => {
            const b = ms.by[k];
            const shortLbl = MISS_CAUSE[k]?.[0] || k;
            const desc = missCauseDesc(k);
            return `<span class="tonal-tag" title="${esc(tr(`${desc}：${b.count} 次，多花约 ${fmtUsd(b.usd)}`, `${desc}: ${b.count}x, ~${fmtUsd(b.usd)} extra`))}">${esc(shortLbl)} ${b.count}× ${fmtUsd(b.usd)}</span>`;
          }).join('')}
        </div>`
      : '';

    const today = p.bar?.today || 0;
    const todayCli = p.bar?.todayCli || 0;
    const todayVal = todayCli > 0
      ? `<b>${fmtUsd(today)}</b> <span style="color:var(--fg-muted);font-size:10.5px">(${tr('含 CLI', 'incl. CLI')} ${fmtUsd(todayCli)})</span>`
      : `<b>${fmtUsd(today)}</b>`;

    // Quota windows (dual track: used + elapsed) + AI Credits + Banked Resets + embedded weekly forecasts
    const quotaAt = p.bar?.quotaAt;
    const quotaReadTitle = quotaAt
      ? ` title="${esc(tr(`读数时间 ${mdHm(quotaAt)}（用过模型后约 5 分钟读一次，空闲时 1 小时一次，窗口在后台时更少）`, `Read at ${mdHm(quotaAt)} (every ~5 min after model use, hourly when idle, less in the background)`))}"`
      : '';
    // Settings › quota number: show the used share (default) or what is left. Colours still follow used.
    const qLeft = activeConfig(p).quota_number === 'left';
    const quotaRow = (q, i, label) => {
      const win = q.window === '5h' ? tr('5 小时窗口', '5-hour window') : q.window === 'weekly' ? tr('每周窗口', 'Weekly window') : q.window;
      const name = i === 0 && label ? label + ' · ' + win : win;
      const shown = qLeft ? Math.max(0, 1 - (q.used || 0)) : (q.used || 0);
      const qColor = q.used >= 0.9 ? 'var(--k-crit)' : q.used >= 0.7 ? 'var(--k-warn)' : 'var(--k-quota)';
      // Ahead of an even pace means used climbs faster, so remaining falls faster.
      const paceArrow = (up) => (up !== qLeft ? '↑' : '↓');
      const pacePill = q.pace == null || Math.abs(q.pace) < 0.01
        ? `<span class="tonal-tag" style="padding:1px 6px;font-size:10px">${tr('平稳', 'Even')}</span>`
        : q.pace > 0
          ? `<span class="tonal-tag warn" style="padding:1px 6px;font-size:10px">${paceArrow(true)}${Math.round(q.pace * 100)}%</span>`
          : `<span class="tonal-tag ok" style="padding:1px 6px;font-size:10px">${paceArrow(false)}${Math.round(-q.pace * 100)}%</span>`;
      return `
        <div class="q-block"${quotaReadTitle}>
          <div class="q-head">
            <span class="q-head-name">${esc(name)}</span>
            <span class="q-head-val">
              <b>${pct(shown, 0)}</b>${qLeft ? ` <span style="color:var(--fg-muted)">${tr('剩余', 'left')}</span>` : ''}
              <span style="color:var(--fg-muted)">${q.resetMs ? tr(fmtLeft(q.resetMs) + ' 后重置', 'resets in ' + fmtLeft(q.resetMs)) : '—'}</span>
              ${pacePill}
            </span>
          </div>
          <div class="q-track"><i style="width:${Math.min(100, shown * 100).toFixed(1)}%;background:${qLeft ? qColor : 'var(--k-quota)'}"></i></div>
          <div class="q-track sub"><i style="width:${Math.min(100, (q.elapsed || 0) * 100).toFixed(1)}%;background:var(--fg-muted)"></i></div>
        </div>`;
    };
    // With the Gemini quota pinned, the model's own group is one muted line under it.
    const qm = v.quotaModel;
    const modelQuotaLine = qm && Array.isArray(qm.buckets) && qm.buckets.length
      ? `<div class="form-hint" style="margin:2px 0 8px">${esc(tr('当前模型额度（' + qm.name + '）', 'Current model quota (' + qm.name + ')'))}：${qm.buckets.map((b) => {
        const win = b.window === '5h' ? '5h' : b.window === 'weekly' ? '7d' : b.window;
        const shown = qLeft ? Math.max(0, 1 - (b.used || 0)) : (b.used || 0);
        return esc(win + ' ' + pct(shown, 0) + (qLeft ? tr(' 剩余', ' left') : tr(' 已用', ' used')));
      }).join(' · ')}</div>`
      : '';
    const quotaRows = (v.quota || []).map((q, i) => quotaRow(q, i, v.quotaLabel)).join('') + modelQuotaLine;

    const acctLive = p.account || usageData?.account || heatmapData?.account;
    const aiCredits = acctLive?.aiCredits;
    const aiCreditsMin = acctLive?.aiCreditsMin;
    const creditsHtml = aiCredits != null ? (() => {
      const low = aiCredits <= 0 || (aiCreditsMin != null && aiCredits < aiCreditsMin);
      const badgeCls = low ? 'warn' : 'ok';
      const badgeTxt = aiCredits <= 0
        ? tr('已用尽', 'Empty')
        : (aiCreditsMin != null && aiCredits < aiCreditsMin)
          ? tr(`低于起用阈值 (${aiCreditsMin})`, `Below min (${aiCreditsMin})`)
          : tr('可用', 'Available');
      return `
        <div class="banked-box">
          <div class="banked-head">
            <span>AI Credits · ${Number(aiCredits).toLocaleString('en-US')}</span>
            <span class="tonal-tag ${badgeCls}" style="padding:1px 6px;font-size:10px">${badgeTxt}</span>
          </div>
          <div class="banked-hint">${tr('超出模型配额后自动使用（可在 Antigravity「设置 → 用量」中开关，2.42 及更早版本在模型设置页）', 'Used after model quota is exhausted (toggle in Settings → Usage; on the Models page in 2.42 and earlier)')}</div>
        </div>`;
    })() : '';

    const bankedList = Array.isArray(p.bar?.bankedResets) ? p.bar.bankedResets.filter((r) => (r.remainingCount || 0) > 0) : [];
    const bankedTotal = bankedList.reduce((s, r) => s + (Number(r.remainingCount) || 0), 0);
    const bankedHtml = bankedTotal > 0 ? (() => {
      const anyClaimable = bankedList.some((r) => r.claimable);
      const reason = !anyClaimable ? bankedList[0]?.ineligibleReason : null;
      const badgeCls = anyClaimable ? 'ok' : '';
      const badgeTxt = anyClaimable
        ? tr('可立即使用', 'Claimable')
        : reason === 'usage_below_threshold'
          ? tr('满额无需使用', 'Already at 100%')
          : reason === 'plan_manager_only'
            ? tr('仅家庭组管理员可用', 'Plan manager only')
            : tr('暂不可用', 'Unavailable');
      const rows = bankedList.map((r) => {
        let expHtml = '';
        if (r.expireMs) {
          const d = new Date(r.expireMs);
          const daysLeft = Math.max(0, Math.ceil((r.expireMs - Date.now()) / 86400e3));
          const soon = r.expireMs > Date.now() && (r.expireMs - Date.now()) <= 172800e3;
          const dateTxt = `${d.getMonth() + 1}/${d.getDate()}`;
          expHtml = `<span class="${soon ? 'banked-soon' : ''}">${tr(`${dateTxt} 到期（剩 ${daysLeft} 天）`, `Expires ${dateTxt} (${daysLeft}d left)`)}</span>`;
        }
        const cntTxt = r.remainingCount > 1 ? ` ×${r.remainingCount}` : '';
        return `<div class="banked-row"><span>${esc(r.label || tr('Gemini 额度重置', 'Gemini quota reset'))}${cntTxt}</span>${expHtml}</div>`;
      }).join('');
      return `
        <div class="banked-box">
          <div class="banked-head">
            <span>${tr(`储备重置 · ${bankedTotal} 次可用`, `Banked Resets · ${bankedTotal} available`)}</span>
            <span class="tonal-tag ${badgeCls}" style="padding:1px 6px;font-size:10px">${badgeTxt}</span>
          </div>
          ${rows}
          <div class="banked-hint">${tr('可在 Antigravity「设置 → 用量」中兑换（2.42 及更早版本在模型设置页），将 Gemini 额度恢复至 100%', 'Redeem in Antigravity Settings → Usage (the Models page in 2.42 and earlier) to refill Gemini limits to 100%')}</div>
        </div>`;
    })() : '';

    const forecasts = (usageData || heatmapData)?.forecasts || [];
    const ovForecastHtml = forecasts.length
      ? `<div class="forecast-stack">
          ${renderForecastSubcards(forecasts, true)}
          <div style="display:flex;justify-content:flex-end">
            <button type="button" class="pill-btn sm" id="btn-ov-go-usage">${tr('查看完整周期与用量 →', 'Full cycles & usage →')}</button>
          </div>
        </div>`
      : '';

    const subs = p.subagents || [];
    const canOpenSubagentTab = (s) => Boolean(
      window.sidecar?.ui?.toggleAuxPane &&
      hostConvId &&
      p.id === hostConvId &&
      s.inLs !== false &&
      (!s.parent || s.parent === hostConvId)
    );
    const subOpenTip = (s, nativeOk) => {
      if (nativeOk) return tr('在侧边栏以 Antigravity 原生子代理标签页打开', 'Open in Antigravity native subagent tab');
      if (hostConvId && p.id !== hostConvId) return tr('仅当前对话窗格支持以原生标签页打开；点击在面板内查看该子代理统计', 'Native tabs only work for the active pane; click to inspect here');
      if (s.inLs === false) return tr('该历史子代理未加载到当前会话列表，无法打开原生标签页；点击在面板内查看统计', 'Historical subagent not loaded in language_server; click to inspect here');
      if (s.parent && s.parent !== hostConvId) return tr('嵌套子代理暂不支持原生标签页直达；点击在面板内查看统计', 'Nested subagent; click to inspect here');
      return tr('在面板内查看该子代理统计', 'Inspect subagent stats in panel');
    };
    const subagentsSection = subs.length ? `
      <div class="sec-title"><span>${tr('子代理', 'Subagents')} (${subs.length})</span><span class="sec-meta">${fmtUsd(p.subCost)}</span></div>
      <div class="surface">
        ${subs.map((s) => {
          const nativeOk = canOpenSubagentTab(s);
          const tabTitle = s.role || s.type || '';
          return `
          <div class="item">
            <div class="item-info">
              <div class="item-title">
                <span>${esc(s.type || 'subagent')}${s.role ? ' · ' + esc(s.role) : ''}</span>
                <span class="tonal-tag ${s.running ? 'ok' : ''}" style="font-size:10px">${s.running ? 'running' : 'done'}</span>
              </div>
              <div class="item-sub" style="font-family:var(--mono)">${esc(s.model || '—')} · ${fmtTok(s.tokens)} tok · ${fmtUsd(s.cost)}</div>
            </div>
            <button type="button" class="pill-btn sm btn-open-conv" data-conv="${esc(s.id)}" data-open-mode="${nativeOk ? 'aux' : 'panel'}" data-title="${esc(tabTitle)}" title="${esc(subOpenTip(s, nativeOk))}">${nativeOk ? tr('打开', 'Open') : tr('详情', 'Details')}</button>
          </div>`;
        }).join('')}
      </div>` : '';

    const subBackBar = p.isSub && p.root ? `
      <div class="usage-top" style="margin-bottom:8px">
        <button type="button" class="pill-btn sm" id="btn-back-parent" data-root="${esc(p.root)}">${tr('← 返回主对话', '← Back to parent')}</button>
        <span class="tonal-tag">${tr('子代理详情', 'Subagent details')}</span>
      </div>` : '';

    const warmTxt = cache.warmLeftSec
      ? `<span class="ok">${tr('热', 'Warm')} · ${fmtDur(cache.warmLeftSec)}</span>`
      : `<span>${tr('冷', 'Cold')} · ${Math.round((cache.ttlSec || 300) / 60)}m TTL</span>`;
    const ctxLeftInfo = ctx.turnsLeft
      ? tr(`剩 ${fmtTok(ctx.left)} · ~${ctx.turnsLeft} 轮`, `${fmtTok(ctx.left)} left · ~${ctx.turnsLeft} turns`)
      : tr(`剩 ${fmtTok(ctx.left)}`, `${fmtTok(ctx.left)} left`);

    // Context window token breakdown card (Antigravity `tokenBreakdown`)
    let ctxBdHtml = '';
    const bd = ctx.breakdown;
    if (bd && Array.isArray(bd.groups) && bd.groups.length) {
      const denom = Math.max(1, ctxMax || ctxUsed || bd.total || 0);
      const chatGrp = bd.groups.find((g) => g.kind === 'chat');
      const chatTok = chatGrp ? chatGrp.tokens : 0;
      const instTok = bd.groups.filter((g) => g.kind !== 'chat').reduce((s, g) => s + (g.tokens || 0), 0);
      const freeTok = ctxMax > 0 ? Math.max(0, ctxMax - ctxUsed) : 0;
      const fmtShare = (n) => `${Math.round((n / denom) * 100)}%`;
      const metaParts = [];
      if (instTok > 0) metaParts.push(`${tr('指令与工具', 'Instructions & tools')} ${fmtTok(instTok)}`);
      if (chatTok > 0) metaParts.push(`${tr('对话', 'Chat')} ${fmtTok(chatTok)}`);
      if (ctxMax > 0) metaParts.push(`${tr('可用', 'Free')} ${fmtTok(freeTok)}`);

      const bdBarSpans = bd.groups.map((g) => {
        const [label, col] = ctxBdMeta(g.kind);
        const w = Math.max(0, (g.tokens / denom) * 100);
        return `<span style="width:${w.toFixed(2)}%;background:${col}" title="${esc(label)} ${fmtTok(g.tokens)} (${fmtShare(g.tokens)})"></span>`;
      }).join('');

      const bdRows = bd.groups.map((g) => {
        const [label, col] = ctxBdMeta(g.kind);
        const hasItems = Array.isArray(g.items) && g.items.length > 0;
        const isOpen = hasItems && ctxBdOpenKind === g.kind;
        const tip = hasItems
          ? tr(`${label}（点击${isOpen ? '收起' : '展开'}明细）：\n`, `${label} (click to ${isOpen ? 'collapse' : 'expand'}):\n`) + g.items.slice(0, 6).map((it) => `${it.name}: ${fmtTok(it.tokens)}`).join('\n')
          : tr(`${label}：${Number(g.tokens).toLocaleString()} tokens（占窗口 ${fmtShare(g.tokens)}）`, `${label}: ${Number(g.tokens).toLocaleString()} tokens (${fmtShare(g.tokens)} of window)`);
        const inner = `
          <span class="ctx-bd-k">
            <i class="ctx-bd-dot" style="--bc:${col}"></i>
            <span>${esc(label)}</span>
            ${hasItems ? `<span class="ctx-bd-chev">${isOpen ? '▾' : '▸'}</span>` : ''}
          </span>
          <span class="ctx-bd-v">${fmtTok(g.tokens)}<span class="ctx-bd-pct">${fmtShare(g.tokens)}</span></span>`;
        return hasItems
          ? `<button type="button" class="ctx-bd-row clickable${isOpen ? ' open' : ''}" data-ctx-kind="${esc(g.kind)}" title="${esc(tip)}">${inner}</button>`
          : `<div class="ctx-bd-row" title="${esc(tip)}">${inner}</div>`;
      }).join('') + (ctxMax > 0
        ? `<div class="ctx-bd-row" title="${esc(tr(`可用上下文空间：${Number(freeTok).toLocaleString()} tokens（${fmtShare(freeTok)}）`, `Free context space: ${Number(freeTok).toLocaleString()} tokens (${fmtShare(freeTok)})`))}">
            <span class="ctx-bd-k"><i class="ctx-bd-dot free"></i><span>${tr('可用', 'Free')}</span></span>
            <span class="ctx-bd-v" style="color:var(--fg-muted)">${fmtTok(freeTok)}<span class="ctx-bd-pct">${fmtShare(freeTok)}</span></span>
          </div>`
        : '');

      const openGrp = ctxBdOpenKind ? bd.groups.find((g) => g.kind === ctxBdOpenKind && g.items?.length) : null;
      const openItemsHtml = openGrp
        ? `<div class="ctx-bd-items">
            <div class="ctx-bd-items-head">${esc(ctxBdMeta(openGrp.kind)[0])}${tr(`明细（Top ${openGrp.items.length}）`, ` breakdown (Top ${openGrp.items.length})`)}</div>
            ${openGrp.items.map((it) => `
              <div class="ctx-bd-item">
                <span class="ctx-bd-item-name" title="${esc(it.name)}">${esc(it.name)}</span>
                <span class="ctx-bd-item-tok">${fmtTok(it.tokens)}</span>
              </div>`).join('')}
          </div>`
        : '';

      ctxBdHtml = `
        <div class="sec-title">
          <span>${tr('上下文构成', 'Context Breakdown')}</span>
          <span class="sec-meta">${esc(metaParts.join(' · '))}</span>
        </div>
        <div class="surface surface-pad">
          <div class="split-bar" style="margin-top:2px">${bdBarSpans}</div>
          <div class="ctx-bd-grid">${bdRows}</div>
          ${openItemsHtml}
        </div>`;
    }

    panelOverview.innerHTML = `
      ${subBackBar}
      <!-- Dual Ring Hero Cards -->
      <div class="ring-grid">
        <div class="ring-card">
          <div class="ring-top">
            ${ringSvg(ctxPct, ctxColor)}
            <div class="ring-info">
              <div class="ring-label">${tr('上下文窗口', 'Context Window')}</div>
              <div class="ring-hero" style="color:${ctxColor}">${ctxMax ? ctxPct.toFixed(1) + '%' : '—'}</div>
              <div class="ring-sub">${fmtTok(ctxUsed)}${ctxMax ? ' / ' + fmtTok(ctxMax) : ''}</div>
            </div>
          </div>
          <div class="ring-foot">
            <span>${ctxLeftInfo}</span>
            ${ckptBtn}
          </div>
        </div>

        <div class="ring-card">
          <div class="ring-top">
            ${ringSvg(cacheHitPct, 'var(--k-cache)')}
            <div class="ring-info">
              <div class="ring-label">${tr('Prompt 缓存', 'Prompt Cache')}</div>
              <div class="ring-hero" style="color:var(--k-cache)">${pct(lastHit)}</div>
              <div class="ring-sub">${warmTxt}</div>
            </div>
          </div>
          <div class="ring-foot">
            <span>${tr('均值', 'Avg')} ${pct(cache.sessionHit)}</span>
            <span class="ok">${tr('省', 'Saved')} ${fmtUsd(cache.savedUsd)}</span>
          </div>
        </div>
      </div>

      ${ckptBoxHtml}
      ${ctxBdHtml}

      <!-- Tokens & Cost Card -->
      <div class="sec-title">
        <span>${tr('费用与 Token 分布', 'Cost & Token Split')}</span>
        <span class="sec-meta">${v.includesSubagents ? tr('含子代理 · ', 'incl. subagents · ') : ''}${fmtTok(t.total)} tok</span>
      </div>
      <div class="surface surface-pad">
        <div class="hero-row">
          <span class="hero-num" style="color:var(--k-cost)">${fmtUsd(v.costConv)}</span>
          <span class="hero-unit">${tr('今日全部', 'Today total')} ${todayVal}</span>
        </div>
        ${splitBarHtml}
        <div class="kv-grid">
          ${kv(tr('未缓存输入', 'Fresh input'), `${fmtTok(t.fresh)} (${fmtUsd(t.costIn)})`)}
          ${kv(tr('缓存读取', 'Cache read'), `${fmtTok(t.cache)} (${fmtUsd(t.costCache)})`)}
          ${t.cacheWrite > 0 ? kv(tr('缓存写入', 'Cache write'), `${fmtTok(t.cacheWrite)} (${fmtUsd(t.costCacheWrite)})`) : ''}
          ${kv(tr('模型输出', 'Output'), `${fmtTok(t.out)} (${fmtUsd(t.costOut)})`)}
          ${kv(tr('消耗速率', 'Burn rate'), t.ratePerHr != null ? fmtUsd(t.ratePerHr) + '/h' : '—')}
          ${kv(tr('今日 Token', 'Today tokens'), fmtTok(t.todayTokens))}
        </div>
        ${missPillsHtml}
      </div>

      <!-- Dedicated Speed & Timing Card -->
      <div class="sec-title">
        <span>${tr('速度与延迟', 'Speed & Latency')}</span>
        <span class="sec-meta">${tr('会话耗时', 'Elapsed')} ${fmtDur(speed.wallSec)}</span>
      </div>
      <div class="surface surface-pad">
        <div class="hero-row" style="margin-bottom:10px">
          <div style="display:flex;align-items:baseline;gap:6px">
            <span class="hero-num" style="color:var(--k-tokens)">${m.tps ? m.tps.toFixed(1) : '—'}</span>
            <span class="hero-unit">${tr('tok/s 最近输出', 'tok/s latest')}</span>
          </div>
          <span class="tonal-tag">TTFT ${m.ttftMs ? (m.ttftMs / 1000).toFixed(1) + 's' : '—'}</span>
        </div>
        <div class="kv-grid">
          ${kv(tr('平均速度', 'Avg speed'), speed.avgTps ? speed.avgTps.toFixed(1) + ' tok/s' : '—')}
          ${kv(tr('最近首字', 'Latest TTFT'), m.ttftMs ? (m.ttftMs / 1000).toFixed(1) + 's' : '—')}
          ${kv(tr('平均首字', 'Avg TTFT'), speed.avgTtftMs ? (speed.avgTtftMs / 1000).toFixed(1) + 's' : '—')}
          ${kv(tr('上次上下文 Δ', 'Last ctx Δ'), (ctx.delta >= 0 ? '+' : '') + fmtTok(ctx.delta))}
        </div>
        ${speed.series.length >= 2 ? `<div class="spark-wrap"><span class="spark-lbl">${tr('TPS 趋势', 'TPS trend')}</span>${sparkAreaSvg(speed.series, 'var(--k-timing)', 'tps-grad')}</div>` : ''}
        ${ctx.series.length >= 2 ? `<div class="spark-wrap"><span class="spark-lbl">${tr('上下文增长', 'Context growth')}</span>${sparkAreaSvg(ctx.series, 'var(--k-context)', 'ctx-grad')}</div>` : ''}
      </div>

      <!-- Antigravity Quota & Projected Consumption Card -->
      <div class="sec-title">
        <span>${tr('Antigravity 额度与预计消耗', 'Antigravity Quota & Forecast')}</span>
        <span class="sec-meta">${activeConfig(p).quota_number === 'left' ? tr('剩余 / 时间进度', 'Left / Elapsed') : tr('已用 / 时间进度', 'Used / Elapsed')}</span>
      </div>
      <div class="surface surface-pad">
        ${quotaRows || `<div class="form-hint">${tr('暂无额度数据', 'No quota data yet')}</div>`}
        ${creditsHtml}
        ${bankedHtml}
        ${ovForecastHtml}
      </div>

      ${subagentsSection}
    `;

    $('btn-view-ckpt')?.addEventListener('click', () => toggleCheckpointViewer(p.id));
    $('btn-close-ckpt')?.addEventListener('click', () => toggleCheckpointViewer(p.id));
    panelOverview.querySelectorAll('[data-ctx-kind]').forEach((btn) => {
      btn.addEventListener('click', () => {
        const k = btn.dataset.ctxKind;
        ctxBdOpenKind = ctxBdOpenKind === k ? null : k;
        if (last) renderOverview(last);
      });
    });
    $('btn-ov-go-usage')?.addEventListener('click', () => switchTab('usage'));
    $('btn-back-parent')?.addEventListener('click', () => {
      const root = $('btn-back-parent')?.dataset.root;
      if (!root) return;
      selectedConvId = root;
      lastJson = '';
      poll();
    });
    for (const btn of panelOverview.querySelectorAll('.btn-open-conv')) {
      btn.addEventListener('click', () => {
        const cid = btn.dataset.conv;
        if (!cid) return;
        if (btn.dataset.openMode === 'aux' && window.sidecar?.ui?.toggleAuxPane) {
          const title = btn.dataset.title || '';
          window.sidecar.ui.toggleAuxPane({
            tabType: 'subagentView',
            conversationId: cid,
            ...(title ? { title } : {}),
          });
        } else {
          selectedConvId = cid;
          lastJson = '';
          poll();
        }
      });
    }
  }

  // ---------------------------------------------------------------- Turns tab
  function renderTurns(p) {
    const turns = p.turns || [];
    if (!turns.length) {
      panelTurns.innerHTML = `<div class="empty-msg">${tr('暂无模型调用记录', 'No model calls yet')}</div>`;
      return;
    }
    const total = p.turnsTotal ?? turns.length;
    const capText = total > turns.length
      ? tr(`最近 ${turns.length} / 共 ${total} 条`, `Latest ${turns.length} of ${total}`)
      : tr(`共 ${total} 条`, `${total} calls`);
    panelTurns.innerHTML = `
      <div class="sec-title"><span>${tr('模型调用记录', 'Model Calls')}</span><span class="sec-meta">${capText}</span></div>
      <div class="surface">
        ${turns.slice().reverse().map((t) => {
          const m = t.miss;
          const missTag = m
            ? `<span class="miss-chip" title="${esc(missNote(m))}">miss +${fmtUsd(m.usd)} · ${esc(MISS_CAUSE[m.cause]?.[0] || m.cause)}</span>`
            : '';
          const costCls = t.costly ? 'turn-costly' : '';
          const costTip = t.costly
            ? (m
                ? tr(`高价调用提醒 · ${missNote(m)}`, `Costly call alert · ${missNote(m)}`)
                : tr('高价调用提醒：缓存已命中，主要来自长上下文或大量输出', 'Costly call: cache hit, mainly from long context or large output'))
            : '';
          return `
            <div class="item">
              <div class="item-info">
                <div class="turn-label">${esc(t.label)}</div>
                <div class="turn-step">
                  <span>#${t.step ?? '–'} · ${hms(t.at)} · ctx ${fmtTok(t.ctx)} (${t.hit != null ? Math.round(t.hit * 100) + '%' : '—'} hit)</span>
                  ${missTag}
                </div>
              </div>
              <div class="turn-right">
                <div class="${costCls}"${costTip ? ` title="${esc(costTip)}"` : ''}>${t.costly ? '!' : ''}${fmtUsd(t.cost)} · +${fmtTok(t.out)}</div>
                <div class="turn-sub">${t.tps ? Math.round(t.tps) + ' tok/s' : '—'}${t.ttftMs ? ' · ' + (t.ttftMs / 1000).toFixed(1) + 's TTFT' : ''}</div>
              </div>
            </div>`;
        }).join('')}
      </div>`;
  }

  // ---------------------------------------------------------------- Usage tab + Standalone Heatmap
  function showHoverCard(html, ev) {
    if (!usageHoverCard) {
      usageHoverCard = document.createElement('div');
      usageHoverCard.className = 'hover-card';
      document.body.appendChild(usageHoverCard);
    }
    usageHoverCard.innerHTML = html;
    usageHoverCard.style.display = 'block';
    const w = usageHoverCard.offsetWidth, h = usageHoverCard.offsetHeight;
    const x = Math.min(window.innerWidth - w - 10, Math.max(10, ev.clientX + 12));
    const y = ev.clientY - h - 12 > 10 ? ev.clientY - h - 12 : Math.min(window.innerHeight - h - 10, ev.clientY + 14);
    usageHoverCard.style.left = x + 'px';
    usageHoverCard.style.top = y + 'px';
  }
  function hideHoverCard() {
    if (usageHoverCard) usageHoverCard.style.display = 'none';
  }

  async function loadHeatmapData(silent = false) {
    if (heatmapLoading) return;
    heatmapLoading = true;
    try {
      const res = await fetch('/api/usage?days=all', { cache: 'no-store' });
      if (res.ok) {
        heatmapData = await res.json();
        if (usageSpan === 'all') usageData = heatmapData;
        if (activeTab === 'usage' && !usageDayDate && usageData) renderUsage();
        if (activeTab === 'overview' && last) renderOverview(last);
      }
    } catch (e) {
      if (!silent) console.error('heatmap load failed:', e);
    } finally {
      heatmapLoading = false;
    }
  }

  async function loadUsage(silent = false) {
    if (usageLoading) return;
    usageLoading = true;
    if (!silent && !usageData) {
      panelUsage.innerHTML = `<div class="empty-msg">${tr('加载每日用量数据中…', 'Loading daily usage…')}</div>`;
    }
    try {
      const res = await fetch(`/api/usage?days=${usageSpan}`, { cache: 'no-store' });
      if (res.ok) {
        usageData = await res.json();
        if (usageSpan === 'all') heatmapData = usageData;
        if (activeTab === 'usage' && !usageDayDate) renderUsage();
        if (activeTab === 'overview' && last) renderOverview(last);
      }
    } catch (e) {
      if (!usageData) panelUsage.innerHTML = `<div class="empty-msg err">${tr('加载失败：', 'Load failed: ')}${esc(e.message)}</div>`;
    } finally {
      usageLoading = false;
    }
  }

  async function openUsageDay(date, silent = false, opts = null) {
    if (opts) {
      dayView = opts.view || 'calls';
      daySrc = opts.src || 'all';
      dayModel = opts.model || '';
      dayConv = opts.conv || '';
      dayOnlyMiss = !!opts.onlyMiss;
      dayLimit = opts.limit ?? 600;
    } else if (!silent && usageDayDate !== date) {
      dayView = 'calls';
      daySrc = 'all';
      dayModel = '';
      dayConv = '';
      dayOnlyMiss = false;
      dayLimit = 600;
    }
    usageDayDate = date;
    clearInterval(usageDayRefreshTimer);
    usageDayRefreshTimer = 0;
    const seq = ++usageDayReqSeq;
    if (!silent) {
      panelUsage.innerHTML = `<div class="empty-msg">${tr(`加载 ${esc(date)} 调用明细…`, `Loading ${esc(date)} call details…`)}</div>`;
    }
    try {
      const res = await fetch(`/api/usage/day?date=${encodeURIComponent(date)}&limit=${dayLimit}`, { cache: 'no-store' });
      if (!res.ok) throw new Error('HTTP ' + res.status);
      const next = await res.json();
      if (seq !== usageDayReqSeq) return;
      const changed = JSON.stringify(next) !== JSON.stringify(usageDayData);
      usageDayData = next;
      if (activeTab === 'usage' && usageDayDate === date && (!silent || changed)) {
        const scroller = panelUsage.querySelector('.u-table-wrap');
        const prevTop = scroller ? scroller.scrollTop : 0;
        renderUsageDay();
        const after = panelUsage.querySelector('.u-table-wrap');
        if (after && silent) after.scrollTop = prevTop;
      }
      const todayKey = usageData?.today?.date || heatmapData?.today?.date;
      if (date === todayKey) {
        clearInterval(usageDayRefreshTimer);
        usageDayRefreshTimer = setInterval(() => {
          if (!document.hidden && activeTab === 'usage' && usageDayDate === date) openUsageDay(date, true);
        }, 30000);
      }
    } catch (e) {
      if (seq !== usageDayReqSeq) return;
      panelUsage.innerHTML = `<div class="usage-top"><button class="pill-btn sm" id="btn-usage-back">${tr('← 返回用量', '← Back to Usage')}</button></div><div class="empty-msg err">${tr('读取明细失败：', 'Failed to load details: ')}${esc(e.message)}</div>`;
      $('btn-usage-back')?.addEventListener('click', closeUsageDay);
    }
  }

  function closeUsageDay() {
    usageDayDate = null;
    usageDayData = null;
    usageDayReqSeq++;
    clearInterval(usageDayRefreshTimer);
    usageDayRefreshTimer = 0;
    renderUsage();
  }

  function renderUsageDay() {
    const d = usageDayData;
    if (!d) return;
    const t = d.totals || {};
    const ms = d.missSummary || { count: 0, usd: 0, by: {} };
    const allCalls = d.calls || [];
    const byConv = d.byConv || [];
    const models = d.models || [];
    const legendRef = usageData?.legend || heatmapData?.legend || models;

    const filteredCalls = allCalls.filter((c) => {
      if (daySrc !== 'all' && c.source !== daySrc) return false;
      if (dayModel && c.model !== dayModel) return false;
      if (dayConv && c.convId !== dayConv) return false;
      if (dayOnlyMiss && !c.miss) return false;
      return true;
    });
    const filteredConvs = byConv.filter((c) => {
      if (daySrc !== 'all' && c.source !== daySrc) return false;
      if (dayModel && !(c.models || []).includes(dayModel)) return false;
      if (dayOnlyMiss && !(c.missCount > 0)) return false;
      return true;
    });

    const convTitle = dayConv
      ? (byConv.find((x) => x.convId === dayConv)?.convTitle || dayConv.slice(0, 8))
      : '';

    const srcBtns = d.cliCalls > 0
      ? `<div class="pill-seg">
          <button type="button" class="${daySrc === 'all' ? 'on' : ''}" data-dsrc="all">${tr('全部', 'All')}</button>
          <button type="button" class="${daySrc === 'desktop' ? 'on' : ''}" data-dsrc="desktop">${tr('桌面端', 'Desktop')}</button>
          <button type="button" class="${daySrc === 'cli' ? 'on' : ''}" data-dsrc="cli">CLI (${d.cliCalls})</button>
        </div>`
      : '';

    const modelChips = models.length >= 2
      ? `<div class="btn-group">${models.slice(0, 6).map((m) => {
          const col = modelColor(m.name, legendRef);
          const on = dayModel === m.name;
          return `<button type="button" class="pill-btn sm ${on ? 'on' : ''}" data-dmod="${esc(m.name)}"><i class="model-dot" style="--mc:${col}"></i>${esc(m.name)}</button>`;
        }).join('')}</div>`
      : '';

    const missToggle = ms.count > 0
      ? `<button type="button" class="pill-btn sm ${dayOnlyMiss ? 'on' : ''}" id="btn-day-miss" title="${esc(tr('只看缓存未命中的调用', 'Show cache misses only'))}">${tr(`仅未命中 (${ms.count})`, `Misses (${ms.count})`)}</button>`
      : '';

    const convChip = dayConv
      ? `<button type="button" class="pill-btn sm on" id="btn-clear-conv" title="${esc(tr('取消对话筛选', 'Clear conversation filter'))}">${tr('对话: ', 'Conv: ')}${esc(convTitle.slice(0, 18))} ×</button>`
      : '';

    let tableHtml = '';
    if (dayView === 'conv') {
      const convRows = filteredConvs.map((c) => {
        const cliTag = c.source === 'cli' ? '<span class="cli-tag">CLI</span>' : '';
        const spanTxt = c.firstAt === c.lastAt ? hm(c.firstAt) : `${hm(c.firstAt)}–${hm(c.lastAt)}`;
        const missCell = c.missCount > 0
          ? `<td class="c-miss-usd" title="${esc(tr(`缓存未命中 ${c.missCount} 次，多花约 ${fmtUsd(c.missUsd)}`, `${c.missCount} cache misses, ~${fmtUsd(c.missUsd)} extra`))}">+${fmtUsd(c.missUsd)} (${c.missCount})</td>`
          : `<td style="color:var(--fg-faint)">—</td>`;
        return `<tr class="clickable" data-pick-conv="${esc(c.convId)}">
          <td class="c-conv" title="${esc(c.convTitle)}">${cliTag}${esc(c.convTitle)}</td>
          <td>${c.calls}</td>
          <td class="c-cost">${fmtUsd(c.usd)}</td>
          <td>${Math.round((c.share || 0) * 100)}%</td>
          <td>${fmtTok(c.tokens)}</td>
          <td class="c-hit">${c.hit != null ? Math.round(c.hit * 100) + '%' : '—'}</td>
          ${missCell}
          <td>${spanTxt}</td>
          <td class="c-mod" title="${esc((c.models || []).join(', '))}">${esc((c.models || []).slice(0, 2).join(', '))}</td>
        </tr>`;
      }).join('');
      tableHtml = `
        <table class="u-table">
          <thead><tr><th>${tr('对话', 'Conversation')}</th><th>${tr('次数', 'Calls')}</th><th>${tr('花费', 'Cost')}</th><th>${tr('占比', 'Share')}</th><th>Token</th><th>${tr('命中', 'Hit')}</th><th>Miss</th><th>${tr('时段', 'Time')}</th><th>${tr('模型', 'Models')}</th></tr></thead>
          <tbody>${convRows || `<tr><td colspan="9" style="text-align:center;color:var(--fg-muted);padding:16px">${tr('没有符合筛选条件的对话', 'No conversations match the filter')}</td></tr>`}</tbody>
        </table>`;
    } else {
      const rows = filteredCalls.map((c) => {
        const cwTxt = c.cw > 0 ? `+${fmtTok(c.cw)}w` : '';
        const cliTag = c.source === 'cli' ? '<span class="cli-tag">CLI</span>' : '';
        const missTip = c.miss ? missNote(c.miss) : '';
        const costTip = c.costly
          ? (c.miss
              ? tr(`高价调用 · ${missTip}`, `Costly call · ${missTip}`)
              : tr('高价调用：缓存已命中，主要来自长上下文或大量输出', 'Costly call: cache hit, mainly from long context or large output'))
          : missTip;
        return `<tr>
          <td>${hm(c.at)}</td>
          <td class="c-conv" title="${esc(c.convTitle)}">${cliTag}${esc(c.convTitle)}</td>
          <td class="c-mod" title="${esc(c.model)}">${esc(c.model)}</td>
          <td class="c-cost${c.costly ? ' c-costly' : ''}"${costTip ? ` title="${esc(costTip)}"` : ''}>${c.costly ? '!' : ''}${fmtUsd(c.usd)}</td>
          <td>${fmtTok(c.in)}/${fmtTok(c.out)}</td>
          <td class="c-hit${c.miss ? ' c-miss' : ''}"${missTip ? ` title="${esc(missTip)}"` : ''}>${fmtTok(c.cr)}${cwTxt} (${c.hit != null ? Math.round(c.hit * 100) + '%' : '—'})</td>
          <td>${c.tps ? Math.round(c.tps) + '/s' : '—'}${c.ttftMs ? ' · ' + (c.ttftMs / 1000).toFixed(1) + 's' : ''}</td>
        </tr>`;
      }).join('');
      tableHtml = `
        <table class="u-table">
          <thead><tr><th>${tr('时间', 'Time')}</th><th>${tr('对话', 'Conversation')}</th><th>${tr('模型', 'Model')}</th><th>${tr('花费', 'Cost')}</th><th>${tr('入/出', 'In/Out')}</th><th>${tr('缓存', 'Cache')}</th><th>${tr('速度/首字', 'Speed/TTFT')}</th></tr></thead>
          <tbody>${rows || `<tr><td colspan="7" style="text-align:center;color:var(--fg-muted);padding:16px">${tr('没有符合筛选条件的调用记录', 'No calls match the filter')}</td></tr>`}</tbody>
        </table>`;
    }

    const loadMoreHtml = dayView === 'calls' && d.truncated
      ? `<div class="load-more-row">
          <span>${tr(`当前已加载最新 ${d.shown} / ${d.totalCalls} 条（顶部合计与按对话汇总均覆盖全部）`, `Showing latest ${d.shown} of ${d.totalCalls} calls (totals & conversation summary cover all)`)}</span>
          <div class="btn-group">
            <button type="button" class="pill-btn sm" id="btn-more-600">${tr('再显示 600 条', 'Load 600 more')}</button>
            <button type="button" class="pill-btn sm" id="btn-more-all">${tr(`显示全部 (${d.totalCalls})`, `Show all (${d.totalCalls})`)}</button>
          </div>
        </div>`
      : '';

    const missBadge = ms.count > 0
      ? ` <span class="miss-chip" title="${esc(tr(`当日缓存未命中 ${ms.count} 次，多花约 ${fmtUsd(ms.usd)}`, `${ms.count} cache misses today, ~${fmtUsd(ms.usd)} extra`))}">miss +${fmtUsd(ms.usd)}</span>`
      : '';

    panelUsage.innerHTML = `
      <div class="usage-top" style="flex-wrap:wrap">
        <button type="button" class="pill-btn sm" id="btn-usage-back">${tr('← 返回用量', '← Back to Usage')}</button>
        <span style="font-size:13px;font-weight:600">${esc(d.date)} ${tr('调用明细', 'Calls')}</span>
        <span class="tonal-tag">${tr(`${d.totalCalls || 0} 次`, `${d.totalCalls || 0} calls`)} · ${fmtUsd(t.usd)}${missBadge}</span>
      </div>
      <div class="kpi-grid">
        <div class="kpi-card"><div class="kpi-label">${tr('当日花费', 'Day Cost')}</div><div class="kpi-val" style="color:var(--k-cost)">${fmtUsd(t.usd)}</div></div>
        <div class="kpi-card"><div class="kpi-label">${tr('调用次数', 'Calls')}</div><div class="kpi-val" style="color:var(--k-model)">${d.totalCalls || 0}</div></div>
        <div class="kpi-card"><div class="kpi-label">${tr('Token 总数', 'Total Tokens')}</div><div class="kpi-val" style="color:var(--k-tokens)">${fmtTok(t.tokens)}</div></div>
        <div class="kpi-card"><div class="kpi-label">${tr('缓存命中', 'Cache Hit')}</div><div class="kpi-val" style="color:var(--k-cache)">${pct(t.hit, 0)}</div></div>
      </div>
      <div class="calls-toolbar">
        <div class="pill-seg">
          <button type="button" class="${dayView === 'calls' ? 'on' : ''}" data-dview="calls">${tr('逐次调用', 'By Call')}</button>
          <button type="button" class="${dayView === 'conv' ? 'on' : ''}" data-dview="conv">${tr(`按对话 (${byConv.length})`, `By Conv (${byConv.length})`)}</button>
        </div>
        ${srcBtns}
        ${missToggle}
        ${convChip}
        ${modelChips}
      </div>
      <div class="u-table-wrap">${tableHtml}</div>
      ${loadMoreHtml}
    `;

    $('btn-usage-back').addEventListener('click', closeUsageDay);
    panelUsage.querySelectorAll('[data-dview]').forEach((b) => {
      b.addEventListener('click', () => { dayView = b.dataset.dview; renderUsageDay(); });
    });
    panelUsage.querySelectorAll('[data-dsrc]').forEach((b) => {
      b.addEventListener('click', () => { daySrc = b.dataset.dsrc; renderUsageDay(); });
    });
    panelUsage.querySelectorAll('[data-dmod]').forEach((b) => {
      b.addEventListener('click', () => {
        dayModel = dayModel === b.dataset.dmod ? '' : b.dataset.dmod;
        renderUsageDay();
      });
    });
    $('btn-day-miss')?.addEventListener('click', () => { dayOnlyMiss = !dayOnlyMiss; renderUsageDay(); });
    $('btn-clear-conv')?.addEventListener('click', () => { dayConv = ''; renderUsageDay(); });
    panelUsage.querySelectorAll('[data-pick-conv]').forEach((row) => {
      row.addEventListener('click', () => {
        dayConv = row.dataset.pickConv;
        dayView = 'calls';
        renderUsageDay();
      });
    });
    $('btn-more-600')?.addEventListener('click', () => {
      dayLimit = (d.shown || 600) + 600;
      openUsageDay(d.date, false, { view: dayView, src: daySrc, model: dayModel, conv: dayConv, onlyMiss: dayOnlyMiss, limit: dayLimit });
    });
    $('btn-more-all')?.addEventListener('click', () => {
      dayLimit = 0;
      openUsageDay(d.date, false, { view: dayView, src: daySrc, model: dayModel, conv: dayConv, onlyMiss: dayOnlyMiss, limit: 0 });
    });
  }

  function weekBuckets(days) {
    const out = [];
    for (let i = 0; i < days.length; i += 7) {
      const slice = days.slice(i, i + 7);
      const mMap = new Map();
      let usd = 0, calls = 0, tokens = 0;
      const resets = [];
      for (const d of slice) {
        usd += Number(d.usd) || 0;
        calls += d.calls || 0;
        tokens += d.tokens || 0;
        if (d.resets?.length) resets.push(...d.resets);
        for (const m of (d.models || [])) {
          const prev = mMap.get(m.name) || { name: m.name, usd: 0, calls: 0, tokens: 0, in: 0, cr: 0 };
          prev.usd += Number(m.usd) || 0;
          prev.calls += m.calls || 0;
          prev.tokens += m.tokens || 0;
          prev.in += m.in || 0;
          prev.cr += m.cr || 0;
          mMap.set(m.name, prev);
        }
      }
      const models = [...mMap.values()]
        .map((m) => ({ ...m, hit: m.cr + m.in > 0 ? m.cr / (m.cr + m.in) : null }))
        .sort((a, b) => b.usd - a.usd);
      const first = slice[0].date;
      const lastD = slice[slice.length - 1].date;
      out.push({
        weekly: true,
        date: lastD,
        rangeLabel: first === lastD ? first : `${first.slice(5)} ~ ${lastD.slice(5)}`,
        isToday: slice.some((d) => d.isToday),
        usd,
        calls,
        tokens,
        resets,
        models,
      });
    }
    return out;
  }

  // Build standalone calendar heatmap (independent of 7d/30d/all range selector)
  function buildHeatmapView(srcData) {
    if (!srcData || !Array.isArray(srcData.days)) {
      return { html: `<div class="form-hint" style="padding:12px 0;text-align:center">${tr('加载热力图数据中…', 'Loading heatmap…')}</div>`, dayMap: new Map() };
    }
    const dayMap = new Map();
    for (const d of srcData.days) dayMap.set(d.date, d);

    const todayStr = srcData.today?.date || dateKeyLocal(new Date());
    const endDate = parseLocalDate(todayStr);
    // Show at least 20 weeks (140 days), or full available history up to 400 days.
    const totalSpan = Math.max(140, srcData.days.length);
    const startDate = new Date(endDate);
    startDate.setDate(endDate.getDate() - (totalSpan - 1));

    const series = [];
    for (let cur = new Date(startDate); cur <= endDate; cur.setDate(cur.getDate() + 1)) {
      const key = dateKeyLocal(cur);
      const rec = dayMap.get(key);
      const item = rec
        ? { ...rec, dow: cur.getDay(), month: cur.getMonth() + 1 }
        : { date: key, isToday: key === todayStr, usd: 0, calls: 0, tokens: 0, hit: null, models: [], resets: [], dow: cur.getDay(), month: cur.getMonth() + 1 };
      dayMap.set(key, item);
      series.push(item);
    }

    const metricVal = (d) => (hmMetric === 'usd' ? Number(d.usd) || 0 : hmMetric === 'tokens' ? Number(d.tokens) || 0 : Number(d.calls) || 0);
    const activeVals = series.map(metricVal).filter((v) => v > 0).sort((a, b) => a - b);
    const q = (p) => activeVals[Math.min(activeVals.length - 1, Math.floor(activeVals.length * p))] || 0;
    const t1 = q(0.25), t2 = q(0.55), t3 = q(0.82);
    const lvOf = (v) => (v <= 0 ? 0 : v <= t1 ? 1 : v <= t2 ? 2 : v <= t3 ? 3 : 4);

    // Align first column to Monday (Mon=0..Sun=6)
    const mondayOffset = (series[0].dow + 6) % 7;
    const cells = [];
    for (let i = 0; i < mondayOffset; i++) cells.push({ empty: true });
    for (const d of series) cells.push({ ...d, lv: lvOf(metricVal(d)) });
    while (cells.length % 7 !== 0) cells.push({ future: true });

    const numWeeks = cells.length / 7;
    const enMonths = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'];
    const monthSpans = [];
    let lastM = -1;
    for (let w = 0; w < numWeeks; w++) {
      const c = (cells[w * 7] && !cells[w * 7].empty && !cells[w * 7].future)
        ? cells[w * 7]
        : cells.slice(w * 7, w * 7 + 7).find((x) => x.month);
      if (c && c.month !== lastM) {
        monthSpans.push(`<span>${isEn() ? (enMonths[c.month - 1] || c.month) : `${c.month}月`}</span>`);
        lastM = c.month;
      } else {
        monthSpans.push('<span></span>');
      }
    }

    const activeDays = series.filter((d) => (d.calls || 0) > 0).length;
    let streak = 0;
    for (let i = series.length - 1; i >= 0; i--) {
      if ((series[i].calls || 0) > 0) streak++;
      else break;
    }
    let peak = null;
    for (const d of series) {
      if (!peak || metricVal(d) > metricVal(peak)) peak = d;
    }
    const peakV = peak ? metricVal(peak) : 0;
    const peakTxt = peakV <= 0 ? '—'
      : hmMetric === 'usd' ? fmtUsd(peakV)
        : hmMetric === 'tokens' ? fmtTok(peakV)
          : tr(`${peakV} 次`, `${peakV} calls`);
    const [w1, w3, w5, w7] = isEn() ? ['M', 'W', 'F', 'S'] : ['一', '三', '五', '日'];

    const html = `
      <div class="hm-scroll" id="hm-scroll">
        <div class="hm-layout">
          <div class="hm-wdays">
            <span></span><span>${w1}</span><span></span><span>${w3}</span><span></span><span>${w5}</span><span></span><span>${w7}</span>
          </div>
          <div class="hm-cols">
            <div class="hm-months" style="grid-template-columns:repeat(${numWeeks}, 12px)">${monthSpans.join('')}</div>
            <div class="hm-grid">
              ${cells.map((c) => {
                if (c.empty) return '<div class="hm-cell future" style="visibility:hidden"></div>';
                if (c.future) return '<div class="hm-cell future"></div>';
                return `<div class="hm-cell${c.lv ? ' lv' + c.lv : ''}${c.isToday ? ' today' : ''}" data-hm-date="${esc(c.date)}"></div>`;
              }).join('')}
            </div>
          </div>
        </div>
      </div>
      <div class="hm-foot">
        <span>${tr(`近 ${numWeeks} 周活跃 <b>${activeDays}</b> 天 · 连续 <b>${streak}</b> 天 · 峰值 <b>${peakTxt}</b>`, `<b>${activeDays}</b> active days in ${numWeeks}w · Streak <b>${streak}</b>d · Peak <b>${peakTxt}</b>`)}</span>
        <span class="hm-scale">
          <span>${tr('少', 'Less')}</span>
          <i style="background:var(--hm-0)"></i>
          <i style="background:var(--hm-1)"></i>
          <i style="background:var(--hm-2)"></i>
          <i style="background:var(--hm-3)"></i>
          <i style="background:var(--hm-4)"></i>
          <span>${tr('多', 'More')}</span>
        </span>
      </div>`;
    return { html, dayMap };
  }

  function renderUsage() {
    hideHoverCard();
    if (usageDayDate && usageDayData) { renderUsageDay(); return; }
    const u = usageData;
    if (!u) { loadUsage(); return; }
    const td = u.today || {};
    const days = u.days || [];
    const legend = u.legend || [];
    const totals = u.totals || {};
    const isWeekly = days.length > 62;
    const barItems = isWeekly ? weekBuckets(days) : days;
    const maxUsd = Math.max(0.01, ...barItems.map((d) => Number(d.usd) || 0));
    const peakDate = barItems.reduce((best, d) => ((d.usd || 0) > (best?.usd || 0) ? d : best), null)?.date;
    const activeWeeks = isWeekly ? barItems.filter((w) => (Number(w.usd) || 0) > 0) : [];
    const avgVal = isWeekly
      ? (activeWeeks.length ? activeWeeks.reduce((s, w) => s + (Number(w.usd) || 0), 0) / activeWeeks.length : 0)
      : (totals.avgUsd || 0);
    const avgPct = avgVal > 0 ? Math.min(96, (avgVal / maxUsd) * 100) : 0;

    const acct = u.account;
    const acctTier = acct?.tier ? acct.tier.replace(/^Google AI\s*/i, '') : '';
    const acctHidden = !!(u.hideAccountInfo || last?.hideAccountInfo);
    const acctTxt = acctHidden
      ? (acctTier ? `${tr('隐私模式', 'Privacy mode')} · ${acctTier}` : tr('隐私模式', 'Privacy mode'))
      : acct && acct.masked
        ? `${acct.masked}${acctTier ? ' · ' + acctTier : ''}`
        : (acctTier || tr('每日用量统计', 'Daily Usage'));
    const acctTip = acctHidden
      ? tr('已随 Antigravity「隐藏姓名和邮箱」隐藏账号邮箱', 'Email hidden per Antigravity "Hide name and email" setting')
      : acctTxt;
    const aiCredits = last?.account?.aiCredits ?? acct?.aiCredits;
    const aiCreditsMin = last?.account?.aiCreditsMin ?? acct?.aiCreditsMin;
    const creditsBadge = aiCredits != null
      ? `<span class="tonal-tag ${aiCredits <= 0 || (aiCreditsMin != null && aiCredits < aiCreditsMin) ? 'warn' : 'ok'}" title="${esc(tr('Google AI Credits 剩余额度（超配额时可用）', 'Google AI Credits remaining (used after quota is exhausted)'))}">${Number(aiCredits).toLocaleString('en-US')} Credits</span>`
      : '';

    const barsHtml = barItems.map((d, idx) => {
      const showVal = (!isWeekly && barItems.length <= 7 && d.usd > 0) || (d.usd > 0 && (d.isToday || d.date === peakDate));
      const parts = (d.models || []).slice().reverse().map((m, mi, arr) => {
        const h = Math.max(2.5, (m.usd / maxUsd) * 100);
        const col = modelColor(m.name, legend);
        const isTop = mi === arr.length - 1;
        return `<div class="chart-part${isTop ? ' top' : ''}" data-day-idx="${idx}" data-model="${esc(m.name)}" style="height:${h.toFixed(2)}%;--mc:${col}"></div>`;
      }).join('');
      const valTag = showVal ? `<div class="chart-val">${fmtUsdShort(d.usd)}</div>` : '';
      return `<div class="chart-col" data-day-idx="${idx}" data-date="${esc(d.date)}"><div class="chart-stack">${parts}${valTag}</div></div>`;
    }).join('');

    const step = barItems.length <= 7 ? 1 : Math.max(1, Math.ceil(barItems.length / 7));
    const labelsHtml = barItems.map((d, idx) => {
      const shortD = d.date.slice(5);
      const show = barItems.length <= 7 || d.isToday || idx === 0 || idx % step === 0;
      const rstMark = d.resets?.length ? '↺' : '';
      const txt = show ? (d.isToday ? tr('今天', 'Today') : shortD) + rstMark : rstMark;
      return `<span class="${d.isToday ? 'today' : ''}" title="${esc(formatResetTip(d.resets))}">${txt}</span>`;
    }).join('');

    const legendHtml = legend.map((m) => {
      const col = modelColor(m.name, legend);
      return `<span class="legend-item" data-legend="${esc(m.name)}" style="--mc:${col}"><i></i><span>${esc(m.name)}</span><span class="v">${fmtUsdShort(m.usd)}</span></span>`;
    }).join('');

    const tableRows = days.slice().reverse().map((d) => {
      const qg = d.qGemini != null ? `G +${(d.qGemini * 100).toFixed(1)}%` : '';
      const qc = d.qClaude != null ? `C +${(d.qClaude * 100).toFixed(1)}%` : '';
      const rstTip = formatResetTip(d.resets);
      const rstBadge = d.resets?.length ? ` <span class="reset-tag" title="${esc(rstTip)}">↺</span>` : '';
      const qTxt = ([qg, qc].filter(Boolean).join(' ') || '—') + rstBadge;
      const cliDot = d.cliCalls > 0 ? `<span class="bf-tag" title="${esc(tr(`含 ${d.cliCalls} 次 agy CLI 调用`, `Includes ${d.cliCalls} agy CLI calls`))}">CLI</span>` : '';
      const bfTag = d.bf ? `<span class="bf-tag" title="${esc(tr('从对话库补算', 'Backfilled from conversation history'))}">${tr('补', 'BF')}</span>` : '';
      return `<tr class="clickable${d.isToday ? ' today' : ''}" data-date="${esc(d.date)}">
        <td>${d.isToday ? tr('今天', 'Today') : esc(d.date.slice(5))}${bfTag}${cliDot}</td>
        <td class="c-cost">${fmtUsd(d.usd)}</td>
        <td>${d.calls || 0}</td>
        <td>${fmtTok(d.tokens)}</td>
        <td class="c-hit">${d.hit != null ? Math.round(d.hit * 100) + '%' : '—'}</td>
        <td class="c-q">${qTxt}</td>
      </tr>`;
    }).join('');

    const mt = u.missToday;
    let missBannerHtml = '';
    if (mt && mt.count > 0) {
      const sharePct = mt.totalUsd > 0 ? ` (${Math.round((mt.usd / mt.totalUsd) * 100)}%)` : '';
      const causes = MISS_ORDER
        .filter((k) => mt.by && mt.by[k] && mt.by[k].usd >= 0.05)
        .map((k) => `${MISS_CAUSE[k][0]} ${fmtUsd(mt.by[k].usd)}`)
        .join(' · ');
      const tipLines = MISS_ORDER
        .filter((k) => mt.by && mt.by[k])
        .map((k) => tr(
          `${missCauseDesc(k)}：${mt.by[k].count} 次，多花约 ${fmtUsd(mt.by[k].usd)}`,
          `${missCauseDesc(k)}: ${mt.by[k].count}×, ~${fmtUsd(mt.by[k].usd)} extra`
        ))
        .join('\n');
      const missBannerTip = tr(
        `今天缓存未命中 ${mt.count} 次，多花约 ${fmtUsd(mt.usd)}：\n${tipLines}\n\n点击查看今天未命中的调用明细`,
        `${mt.count} cache misses today, ~${fmtUsd(mt.usd)} extra:\n${tipLines}\n\nClick to view missed calls`
      );
      missBannerHtml = `
        <div class="miss-banner" id="btn-miss-today" title="${esc(missBannerTip)}">
          <span>${tr(`今日缓存未命中 +${fmtUsd(mt.usd)}${sharePct}`, `Today cache misses +${fmtUsd(mt.usd)}${sharePct}`)}${causes ? ' · ' + esc(causes) : ''}</span>
          <span style="flex:none;font-weight:600">${tr('查看 →', 'View →')}</span>
        </div>`;
    }

    const hmView = buildHeatmapView(heatmapData || (usageSpan === 'all' ? u : null));
    const hmLegend = (heatmapData || u)?.legend || legend;
    const forecastsHtml = renderForecastSubcards(u.forecasts || [], false);
    const spanLabel = usageSpan === 'all'
      ? tr(`全部 ${u.spanDays || days.length} 天`, `All ${u.spanDays || days.length}d`)
      : tr(`近 ${u.span} 天`, `Last ${u.span}d`);
    const cliNote = u.hasCli ? tr(' · 含 agy CLI', ' · incl. agy CLI') : '';
    const avgLabel = isWeekly ? tr('周均', 'Avg/wk') : tr('日均', 'Avg/day');

    panelUsage.innerHTML = `
      <!-- Top Account Row -->
      <div class="usage-top">
        <span class="acct-badge" title="${esc(acctTip)}">${esc(acctTxt)}</span>
        <div class="btn-group">
          ${creditsBadge}
          <button type="button" class="pill-btn sm" id="btn-usage-refresh" title="${esc(tr('刷新用量与热力图', 'Refresh usage & heatmap'))}">${tr('↻ 刷新', '↻ Refresh')}</button>
        </div>
      </div>

      <!-- Today Snapshot KPIs -->
      <div class="kpi-grid">
        <div class="kpi-card"><div class="kpi-label">${tr('今日花费', 'Today Cost')}</div><div class="kpi-val" style="color:var(--k-cost)">${fmtUsd(td.usd)}</div></div>
        <div class="kpi-card"><div class="kpi-label">${tr('今日调用', 'Today Calls')}</div><div class="kpi-val" style="color:var(--k-model)">${td.calls || 0}</div></div>
        <div class="kpi-card"><div class="kpi-label">${tr('今日 Token', 'Today Tokens')}</div><div class="kpi-val" style="color:var(--k-tokens)">${fmtTok(td.tokens)}</div></div>
        <div class="kpi-card"><div class="kpi-label">${tr('缓存命中', 'Cache Hit')}</div><div class="kpi-val" style="color:var(--k-cache)">${pct(td.hit, 0)}</div></div>
      </div>

      ${missBannerHtml}

      <!-- Section 1: Range-Scoped Stacked Bar Chart + Daily Table -->
      <div class="sec-title">
        <span>${tr('花费趋势与每日明细', 'Cost Trend & Daily Breakdown')}</span>
        <div class="pill-seg">
          <button type="button" class="${usageSpan === 7 ? 'on' : ''}" data-span="7">${tr('7天', '7d')}</button>
          <button type="button" class="${usageSpan === 30 ? 'on' : ''}" data-span="30">${tr('30天', '30d')}</button>
          <button type="button" class="${usageSpan === 'all' ? 'on' : ''}" data-span="all">${tr('全部', 'All')}</button>
        </div>
      </div>
      <div class="surface surface-pad surface-gap">
        <div class="period-stats">
          <span>${spanLabel} <b>${fmtUsd(totals.usd)}</b></span>
          <span>${avgLabel} <b>${fmtUsd(avgVal)}</b></span>
          <span>${tr('调用', 'Calls')} <b>${totals.calls || 0}</b></span>
          <span>Token <b>${fmtTok(totals.tokens)}</b></span>
        </div>

        <div class="chart-area">
          <div class="chart-grid-line" style="bottom:50%"></div>
          <div class="chart-bars ${barItems.length <= 10 ? 'wide' : ''}" id="usage-bars">
            ${barsHtml}
            ${avgPct > 0 ? `<div class="chart-avg" style="bottom:${avgPct.toFixed(1)}%"><span class="chart-avg-lbl">${avgLabel} ${fmtUsdShort(avgVal)}</span></div>` : ''}
          </div>
        </div>
        <div class="chart-labels">${labelsHtml}</div>
        <div class="chart-legend">${legendHtml || `<span class="form-hint">${tr('暂无模型花费数据', 'No model cost data')}</span>`}</div>

        <div class="sub-tbl-wrap">
          <table class="u-table">
            <thead><tr><th>${tr('日期', 'Date')}</th><th>${tr('花费', 'Cost')}</th><th>${tr('调用', 'Calls')}</th><th>Token</th><th>${tr('命中', 'Hit')}</th><th>${tr('周额度 Δ', '7d Quota Δ')}</th></tr></thead>
            <tbody>${tableRows}</tbody>
          </table>
        </div>
        <div class="form-hint" style="margin-top:6px">${tr(`点击柱子或任意日期行查看当天逐次调用明细${isWeekly ? '（柱图按周合并）' : ''}${cliNote} · 价格：${esc(u.priceSource || 'bundled')}`, `Click any bar or row for per-call details${isWeekly ? ' (bars grouped weekly)' : ''}${cliNote} · Prices: ${esc(u.priceSource || 'bundled')}`)}</div>
      </div>

      <!-- Section 2: Standalone Calendar Heatmap Card -->
      <div class="sec-title">
        <span>${tr('活跃度热力图', 'Activity Heatmap')}</span>
        <div class="pill-seg">
          <button type="button" class="${hmMetric === 'usd' ? 'on' : ''}" data-hm="usd">${tr('花费', 'Cost')}</button>
          <button type="button" class="${hmMetric === 'tokens' ? 'on' : ''}" data-hm="tokens">Token</button>
          <button type="button" class="${hmMetric === 'calls' ? 'on' : ''}" data-hm="calls">${tr('调用', 'Calls')}</button>
        </div>
      </div>
      <div class="surface surface-pad surface-gap">
        ${hmView.html}
      </div>

      <!-- Section 3: Weekly Quota Forecasts -->
      ${forecastsHtml ? `
        <div class="sec-title"><span>${tr('每周额度预测', 'Weekly Quota Forecasts')}</span></div>
        <div class="surface surface-pad"><div class="forecast-stack flush">${forecastsHtml}</div></div>` : ''}
    `;

    panelUsage.querySelectorAll('[data-span]').forEach((b) => {
      b.addEventListener('click', () => {
        usageSpan = b.dataset.span === 'all' ? 'all' : Number(b.dataset.span);
        if (usageSpan === 'all' && heatmapData) {
          usageData = heatmapData;
          renderUsage();
          return;
        }
        usageData = null;
        loadUsage();
      });
    });
    panelUsage.querySelectorAll('[data-hm]').forEach((b) => {
      b.addEventListener('click', () => { hmMetric = b.dataset.hm; renderUsage(); });
    });
    $('btn-usage-refresh')?.addEventListener('click', () => {
      loadUsage(false);
      if (usageSpan !== 'all') loadHeatmapData(true);
    });
    $('btn-miss-today')?.addEventListener('click', () => {
      if (td.date) openUsageDay(td.date, false, { view: 'calls', onlyMiss: true });
    });

    const barsEl = $('usage-bars');
    panelUsage.querySelectorAll('.chart-col').forEach((col) => {
      col.addEventListener('click', () => openUsageDay(col.dataset.date));
      col.addEventListener('mousemove', (ev) => {
        const d = barItems[Number(col.dataset.dayIdx)];
        if (!d) return;
        const titleLabel = d.weekly
          ? tr(`周 ${d.rangeLabel}`, `Week ${d.rangeLabel}`)
          : `${d.date}${d.bf ? tr('（补算）', ' (backfilled)') : ''}`;
        const part = ev.target.closest('.chart-part');
        if (part) {
          const m = (d.models || []).find((x) => x.name === part.dataset.model);
          if (m) {
            const share = d.usd > 0 ? Math.round((m.usd / d.usd) * 100) : 0;
            showHoverCard(
              `<div class="hc-title">${esc(titleLabel)} · ${esc(m.name)}</div>` +
              `<div class="hc-row"><i style="--mc:${modelColor(m.name, legend)}"></i><span>${fmtUsd(m.usd)}</span><span class="val dim">${tr(`占 ${share}%`, `${share}% share`)}</span></div>` +
              `<div class="dim">${tr(`${m.calls} 次 · ${fmtTok(m.tokens)} tok · 命中 ${pct(m.hit, 0)}`, `${m.calls} calls · ${fmtTok(m.tokens)} tok · Hit ${pct(m.hit, 0)}`)}</div>`,
              ev
            );
            return;
          }
        }
        const rows = (d.models || []).slice(0, 5).map((m) =>
          `<div class="hc-row"><i style="--mc:${modelColor(m.name, legend)}"></i><span>${esc(m.name)}</span><span class="val">${fmtUsd(m.usd)}</span></div>`
        ).join('');
        const rstHtml = d.resets?.length ? `<div style="color:var(--warning);margin-top:2px">${esc(formatResetTip(d.resets))}</div>` : '';
        showHoverCard(
          `<div class="hc-title">${esc(titleLabel)} · ${fmtUsd(d.usd)}</div>` +
          (rows || `<div class="dim">${tr('无调用', 'No calls')}</div>`) +
          `<div class="dim" style="margin-top:2px">${tr(`${d.calls || 0} 次 · ${fmtTok(d.tokens)} tok · 点击看明细`, `${d.calls || 0} calls · ${fmtTok(d.tokens)} tok · Click for details`)}</div>` +
          rstHtml,
          ev
        );
      });
      col.addEventListener('mouseleave', hideHoverCard);
    });

    panelUsage.querySelectorAll('.legend-item').forEach((item) => {
      item.addEventListener('mouseenter', () => {
        const name = item.dataset.legend;
        barsEl?.classList.add('focus');
        barsEl?.querySelectorAll('.chart-part').forEach((p) => p.classList.toggle('hl', p.dataset.model === name));
      });
      item.addEventListener('mouseleave', () => {
        barsEl?.classList.remove('focus');
        barsEl?.querySelectorAll('.chart-part.hl').forEach((p) => p.classList.remove('hl'));
      });
    });

    panelUsage.querySelectorAll('.u-table tbody tr[data-date]').forEach((row) => {
      const date = row.dataset.date;
      const barCol = panelUsage.querySelector(`.chart-col[data-date="${date}"]`);
      row.addEventListener('mouseenter', () => barCol?.classList.add('hl-row'));
      row.addEventListener('mouseleave', () => barCol?.classList.remove('hl-row'));
      row.addEventListener('click', () => openUsageDay(date));
    });

    // Anchor heatmap scroll to latest week + wire hover tooltip & click drill-down
    const hmScroll = $('hm-scroll');
    if (hmScroll) hmScroll.scrollLeft = hmScroll.scrollWidth;
    const wdays = isEn() ? ['Sun', 'Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat'] : ['周日', '周一', '周二', '周三', '周四', '周五', '周六'];
    panelUsage.querySelectorAll('[data-hm-date]').forEach((cell) => {
      const d = hmView.dayMap.get(cell.dataset.hmDate);
      if (!d) return;
      cell.addEventListener('mousemove', (ev) => {
        const rows = (d.models || []).slice(0, 5).map((m) =>
          `<div class="hc-row"><i style="--mc:${modelColor(m.name, hmLegend)}"></i><span>${esc(m.name)}</span><span class="val">${fmtUsd(m.usd)}</span></div>`
        ).join('');
        const rstHtml = d.resets?.length ? `<div style="color:var(--warning);margin-top:2px">${esc(formatResetTip(d.resets))}</div>` : '';
        showHoverCard(
          `<div class="hc-title">${esc(d.date)} (${wdays[d.dow] || ''}) · ${fmtUsd(d.usd)}</div>` +
          (rows || `<div class="dim">${tr('当日无调用', 'No calls on this day')}</div>`) +
          (d.calls ? `<div class="dim" style="margin-top:2px">${tr(`${d.calls} 次 · ${fmtTok(d.tokens)} tok · 命中 ${pct(d.hit, 0)} · 点击看明细`, `${d.calls} calls · ${fmtTok(d.tokens)} tok · Hit ${pct(d.hit, 0)} · Click for details`)}</div>` : '') +
          rstHtml,
          ev
        );
      });
      cell.addEventListener('mouseleave', hideHoverCard);
      cell.addEventListener('click', () => { if ((d.calls || 0) > 0) openUsageDay(d.date); });
    });
  }

  // ---------------------------------------------------------------- Theme tab
  const DEFAULT_LOOK = { palette: 'cometix', skin: 'plain', bars: 'thin', density: 'compact', icons: 'solid' };
  const DEFAULT_SEASON = {
    theme: 'off',
    intensity: 'normal',
    native_effects: 'auto',
    particles: true,
    rim: true,
    idle_corners: true,
    pause_unfocused: false,
  };
  let seasonPreview = null;
  let seasonCat = null;
  let seasonPreviewTyping = false;

  function renderTheme(p, force = false) {
    if (!window.__agyBar) return;
    if (!force && panelTheme.childElementCount) {
      if (seasonPreview) seasonPreview.resume();
      return;
    }
    if (seasonPreview) { seasonPreview.destroy(); seasonPreview = null; }
    const c = activeConfig(p);
    const look = { ...DEFAULT_LOOK, ...(c.bar_look || {}) };
    const rawSeason = c.season || {};
    const season = {
      ...DEFAULT_SEASON,
      ...rawSeason,
      native_effects: rawSeason.native_effects ?? rawSeason.native_snow ?? DEFAULT_SEASON.native_effects,
    };
    const pals = window.__agyBar.PALETTES || [];
    const seasons = (window.__agySeason && window.__agySeason.THEMES) || [];
    const seasonList = seasons.filter((s) => s.category === 'season');
    const holidayList = seasons.filter((s) => s.category === 'holiday');
    const dark = isDarkTheme();
    const darkCls = dark ? ' dark' : '';
    const autoResolvedId = window.__agySeason ? window.__agySeason.resolveTheme('auto') : 'winter';
    const autoResolvedObj = seasons.find((s) => s.id === autoResolvedId);
    const activeSeasonObj = seasons.find((s) => s.id === season.theme);
    if (!seasonCat) {
      seasonCat = (activeSeasonObj && activeSeasonObj.category === 'holiday') ? 'holiday' : 'season';
    }
    const seasonName = (s) => (s ? (isEn() ? s.nameEn : s.name) : '');
    const seasonShort = (s) => seasonName(s).replace(/^[^·]*·\s*/, '');
    const seasonBadge = season.theme === 'off'
      ? tr('预览 · 未开启', 'Preview · Off')
      : season.theme === 'auto'
        ? tr('自动 · ', 'Auto · ') + seasonName(autoResolvedObj)
        : tr('实时预览 · ', 'Live preview · ') + seasonName(activeSeasonObj);

    const rowHtml = (label, key, opts) => `
      <div class="item">
        <div class="item-info"><div class="item-title">${label}</div></div>
        <div class="pill-seg">
          ${opts.map(([v, txt]) => `<button type="button" class="${look[key] === v ? 'on' : ''}" data-look-key="${key}" data-look-val="${v}">${txt}</button>`).join('')}
        </div>
      </div>`;

    const visibleList = seasonCat === 'holiday' ? holidayList : seasonList;
    const seasonTilesHtml = visibleList.map((st) => {
      const on = season.theme === st.id;
      const autoHit = season.theme === 'auto' && autoResolvedId === st.id;
      const dots = dark ? st.dotsDark : st.dotsLight;
      let tag = isEn() ? st.tagEn : st.tag;
      if (on) tag = tr('使用中', 'Active');
      else if (autoHit) tag = tr('自动命中', 'Auto active');
      return `
        <button type="button" class="pal-tile ${on ? 'on' : ''}" data-season-id="${esc(st.id)}">
          <div class="pal-head">
            <span class="pal-name">${esc(seasonName(st))}</span>
            <span class="pal-tag">${esc(tag)}</span>
          </div>
          <div class="season-dots">
            ${dots.map((col) => `<span style="background:${esc(col)}"></span>`).join('')}
          </div>
        </button>`;
    }).join('');

    const hasSeasonDot = seasonList.some((s) => s.id === season.theme);
    const hasHolidayDot = holidayList.some((s) => s.id === season.theme);

    panelTheme.innerHTML = `
      <div class="sec-title">
        <span>${tr('配色主题', 'Color Palettes')}</span>
        <div class="btn-group">
          <span id="theme-save-state" class="save-state"></span>
          <button type="button" id="btn-look-reset" class="pill-btn sm">${tr('恢复默认', 'Reset')}</button>
        </div>
      </div>
      <div class="pal-grid">
        ${pals.map((pal) => `
          <button type="button" class="pal-tile ${look.palette === pal.id ? 'on' : ''}" data-pal-id="${esc(pal.id)}">
            <div class="pal-head">
              <span class="pal-name">${esc(pal.name)}</span>
              <span class="pal-tag">${look.palette === pal.id ? tr('使用中', 'Active') : esc(isEn() && pal.descEn ? pal.descEn : pal.desc)}</span>
            </div>
            <div class="pal-dots agy-statusline-bar${darkCls}" data-pal="${esc(pal.id)}">
              <span style="background:var(--k-model)"></span>
              <span style="background:var(--k-context)"></span>
              <span style="background:var(--k-cache)"></span>
              <span style="background:var(--k-quota)"></span>
              <span style="background:var(--k-cost)"></span>
              <span style="background:var(--k-git)"></span>
            </div>
          </button>`).join('')}
      </div>

      <div class="sec-title"><span>${tr('外形与细节', 'Style & Details')}</span></div>
      <div class="surface">
        ${rowHtml(tr('外形样式', 'Bar style'), 'skin', [['plain', 'Plain'], ['pill', 'Pill'], ['powerline', 'Powerline']])}
        ${rowHtml(tr('额度进度条', 'Quota bar'), 'bars', [['thin', tr('细条', 'Thin')], ['cells', tr('10格', 'Cells')], ['ring', tr('圆环', 'Ring')], ['none', tr('隐藏', 'Hide')]])}
        ${rowHtml(tr('信息密度', 'Density'), 'density', [['compact', tr('紧凑', 'Compact')], ['full', tr('完整', 'Full')]])}
        ${rowHtml(tr('图标样式', 'Icons'), 'icons', [['solid', tr('实心', 'Solid')], ['outline', tr('线条', 'Outline')], ['unicode', tr('字符', 'Glyphs')], ['off', tr('关闭', 'Off')]])}
      </div>
      <div class="form-hint" style="margin:8px 4px 0">${tr('所有配色均含浅色与深色两版，随 Antigravity 明暗主题自动切换；点选后立刻反映在顶部状态栏预览并自动同步到所有窗口。', 'Every palette has light and dark variants following Antigravity’s theme; selections preview immediately and sync across all windows.')}</div>

      ${seasons.length ? `
        <div class="sec-title">
          <span>${tr('季节与节日氛围', 'Seasonal & Holiday Touches')}</span>
          <span id="season-save-state" class="save-state">${esc(
            season.theme === 'off'
              ? (season.native_effects === 'hide' ? tr('仅隐藏原生动画', 'Hiding native effects') : tr('已关闭', 'Off'))
              : tr('输入框实时同步', 'Synced to composer')
          )}</span>
        </div>
        <div class="season-stage">
          <div class="season-stage-badge">${esc(seasonBadge)}</div>
          <div class="season-state-seg" role="group" aria-label="${tr('预览输入态', 'Preview input state')}">
            <button type="button" class="${!seasonPreviewTyping ? 'on' : ''}" data-season-preview-typing="0">${tr('空态', 'Idle')}</button>
            <button type="button" class="${seasonPreviewTyping ? 'on' : ''}" data-season-preview-typing="1">${tr('输入态', 'Typing')}</button>
          </div>
          <div class="season-mock-box" id="season-mock-box">
            <span id="season-mock-ph" class="season-mock-ph ${seasonPreviewTyping ? 'typing' : ''}">${
              seasonPreviewTyping
                ? tr('帮我看看这段代码还能怎么优化…', 'Help me refine this animation…')
                : tr('向 Antigravity 提问…', 'Ask Antigravity anything…')
            }</span>
            <span class="season-mock-send" aria-hidden="true">↑</span>
          </div>
          <div class="season-stage-canvas" id="season-stage-canvas" aria-hidden="true"></div>
        </div>

        <div class="season-mode-row">
          <button type="button" class="season-mode-btn ${season.theme === 'off' ? 'on' : ''}" data-season-id="off">
            <span class="pal-name">${tr('关闭', 'Off')}</span>
            <span class="pal-tag">${season.theme === 'off' ? tr('使用中', 'Active') : tr('保持原生', 'Native')}</span>
          </button>
          <button type="button" class="season-mode-btn ${season.theme === 'auto' ? 'on' : ''}" data-season-id="auto">
            <span class="pal-name">${tr('自动随历', 'Auto Calendar')}</span>
            <span class="pal-tag">${tr('当前：', 'Now: ') + esc(seasonShort(autoResolvedObj))}</span>
          </button>
        </div>

        <div class="season-cat-bar" role="tablist">
          <button type="button" class="season-cat-btn ${seasonCat === 'season' ? 'on' : ''}" data-season-cat="season" role="tab" aria-selected="${seasonCat === 'season'}">
            <span>${tr('季节向', 'Seasons')}</span>
            <span class="season-cat-cnt">${seasonList.length}</span>
            ${hasSeasonDot && seasonCat !== 'season' ? '<span class="season-cat-dot" aria-hidden="true"></span>' : ''}
          </button>
          <button type="button" class="season-cat-btn ${seasonCat === 'holiday' ? 'on' : ''}" data-season-cat="holiday" role="tab" aria-selected="${seasonCat === 'holiday'}">
            <span>${tr('节日向', 'Holidays')}</span>
            <span class="season-cat-cnt">${holidayList.length}</span>
            ${hasHolidayDot && seasonCat !== 'holiday' ? '<span class="season-cat-dot" aria-hidden="true"></span>' : ''}
          </button>
        </div>

        <div class="pal-grid">${seasonTilesHtml}</div>

        <div class="surface season-int-wrap">
          <div class="item">
            <div class="item-info">
              <div class="item-title">${tr('Antigravity 原生动画', 'Native AGY effects')}</div>
              <div class="item-sub">${tr('自动：开启自定义氛围时隐藏自带季节动画与输入框装饰', 'Auto: hides built-in seasonal animations & composer touches while custom theme is on')}</div>
            </div>
            <div class="pill-seg">
              ${[['auto', tr('自动隐藏', 'Auto')], ['hide', tr('始终隐藏', 'Hide')], ['keep', tr('保留', 'Keep')]].map(([v, txt]) =>
                `<button type="button" class="${season.native_effects === v ? 'on' : ''}" data-season-native="${v}">${txt}</button>`).join('')}
            </div>
          </div>
          <div class="item ${season.theme === 'off' ? 'season-row-muted' : ''}">
            <div class="item-info"><div class="item-title">${tr('氛围强度', 'Intensity')}</div></div>
            <div class="pill-seg">
              ${[['subtle', tr('轻柔', 'Subtle')], ['normal', tr('适中', 'Normal')], ['vivid', tr('浓郁', 'Vivid')]].map(([v, txt]) =>
                `<button type="button" class="${season.intensity === v ? 'on' : ''}" data-season-int="${v}">${txt}</button>`).join('')}
            </div>
          </div>
          <div class="item ${season.theme === 'off' ? 'season-row-muted' : ''}">
            <div class="item-info">
              <div class="item-title">${tr('飘落粒子动效', 'Drifting particles')}</div>
              <div class="item-sub">${tr('关闭后仅保留输入框边缘与角饰', 'Turn off to keep calm rim & corner accents only')}</div>
            </div>
            <label class="m3-sw">
              <input type="checkbox" data-season-toggle="particles" ${season.particles !== false ? 'checked' : ''} />
              <span></span>
            </label>
          </div>
          <div class="item ${season.theme === 'off' ? 'season-row-muted' : ''}">
            <div class="item-info">
              <div class="item-title">${tr('顶边光带与摆件', 'Top rim & ornaments')}</div>
              <div class="item-sub">${tr('积雪层、氛围光带、弯月、灯笼与微光彩灯', 'Snowdrift, top glow, moon, lanterns & fairy lights')}</div>
            </div>
            <label class="m3-sw">
              <input type="checkbox" data-season-toggle="rim" ${season.rim !== false ? 'checked' : ''} />
              <span></span>
            </label>
          </div>
          <div class="item ${season.theme === 'off' ? 'season-row-muted' : ''}">
            <div class="item-info">
              <div class="item-title">${tr('空态边角装饰', 'Idle corner art')}</div>
              <div class="item-sub">${tr('输入框为空时浮现冰晶/花枝/蛛网/梅枝，输入内容后自动融化淡出', 'Blooms inside empty composer corners (frost, twigs, cobweb, plum) and melts smoothly on typing')}</div>
            </div>
            <label class="m3-sw">
              <input type="checkbox" data-season-toggle="idle_corners" ${season.idle_corners !== false ? 'checked' : ''} />
              <span></span>
            </label>
          </div>
          <div class="item ${season.theme === 'off' ? 'season-row-muted' : ''}">
            <div class="item-info">
              <div class="item-title">${tr('窗口失焦时暂停动画', 'Pause when unfocused')}</div>
              <div class="item-sub">${tr('默认切到其他窗口降至 12fps，开启后完全静止省电', 'Idles at 12fps by default; enable to freeze completely when unfocused')}</div>
            </div>
            <label class="m3-sw">
              <input type="checkbox" data-season-toggle="pause_unfocused" ${season.pause_unfocused ? 'checked' : ''} />
              <span></span>
            </label>
          </div>
        </div>
        <div class="form-hint" style="margin:8px 4px 0">${tr(
          '所有主题均含浅色/深色双版，独立于状态栏开关生效；全部关闭时零脚本注入。如需彻底关闭官方季节动画，也可在 Antigravity「设置 → 外观 → 节日装饰」关闭。',
          'All themes include light & dark variants and work independently of the statusline toggle, with zero injection when off. Official effects can also be toggled in Antigravity Settings → Appearance → Seasonal touches.'
        )}</div>
      ` : ''}
    `;

    const updateLook = (patch) => {
      const cur = { ...DEFAULT_LOOK, ...(activeConfig(last).bar_look || {}) };
      scheduleSave({ bar_look: { ...cur, ...patch } });
    };
    const updateSeason = (patch) => {
      const prevRaw = activeConfig(last).season || {};
      const cur = {
        ...DEFAULT_SEASON,
        ...prevRaw,
        native_effects: prevRaw.native_effects ?? prevRaw.native_snow ?? DEFAULT_SEASON.native_effects,
      };
      delete cur.native_snow;
      scheduleSave({ season: { ...cur, ...patch } });
    };
    panelTheme.querySelectorAll('[data-pal-id]').forEach((btn) => {
      btn.addEventListener('click', () => updateLook({ palette: btn.dataset.palId }));
    });
    panelTheme.querySelectorAll('[data-look-key]').forEach((btn) => {
      btn.addEventListener('click', () => updateLook({ [btn.dataset.lookKey]: btn.dataset.lookVal }));
    });
    panelTheme.querySelectorAll('[data-season-id]').forEach((btn) => {
      btn.addEventListener('click', () => {
        const id = btn.dataset.seasonId;
        const meta = seasons.find((s) => s.id === id);
        if (meta && (meta.category === 'season' || meta.category === 'holiday')) seasonCat = meta.category;
        updateSeason({ theme: id });
      });
    });
    panelTheme.querySelectorAll('[data-season-cat]').forEach((btn) => {
      btn.addEventListener('click', () => {
        const nextCat = btn.dataset.seasonCat;
        if (nextCat === seasonCat) return;
        seasonCat = nextCat;
        renderTheme(last, true);
      });
    });
    panelTheme.querySelectorAll('[data-season-int]').forEach((btn) => {
      btn.addEventListener('click', () => updateSeason({ intensity: btn.dataset.seasonInt }));
    });
    panelTheme.querySelectorAll('[data-season-native]').forEach((btn) => {
      btn.addEventListener('click', () => updateSeason({ native_effects: btn.dataset.seasonNative }));
    });
    panelTheme.querySelectorAll('[data-season-toggle]').forEach((inp) => {
      inp.addEventListener('change', () => updateSeason({ [inp.dataset.seasonToggle]: inp.checked }));
    });
    panelTheme.querySelectorAll('[data-season-preview-typing]').forEach((btn) => {
      btn.addEventListener('click', () => {
        seasonPreviewTyping = btn.dataset.seasonPreviewTyping === '1';
        panelTheme.querySelectorAll('[data-season-preview-typing]').forEach((b) => {
          b.classList.toggle('on', (b.dataset.seasonPreviewTyping === '1') === seasonPreviewTyping);
        });
        const ph = $('season-mock-ph');
        if (ph) {
          ph.classList.toggle('typing', seasonPreviewTyping);
          ph.textContent = seasonPreviewTyping
            ? tr('帮我看看这段代码还能怎么优化…', 'Help me refine this animation…')
            : tr('向 Antigravity 提问…', 'Ask Antigravity anything…');
        }
        if (seasonPreview && seasonPreview.setTyping) seasonPreview.setTyping(seasonPreviewTyping);
      });
    });
    $('btn-look-reset')?.addEventListener('click', () => scheduleSave({ bar_look: { ...DEFAULT_LOOK } }));

    const canvasHost = $('season-stage-canvas');
    const mockBox = $('season-mock-box');
    if (canvasHost && window.__agySeason) {
      try {
        seasonPreview = window.__agySeason.previewInto(canvasHost, season, dark, {
          boxEl: mockBox,
          typing: seasonPreviewTyping,
        });
      } catch (e) {
        console.warn('agy season preview', e);
      }
    }
  }

  // ---------------------------------------------------------------- Settings tab (Antigravity Tonal Quiet)
  const SEGMENTS = [
    ['model', '模型', 'Model'], ['git', 'Git', 'Git'], ['context', '上下文', 'Context'], ['cache', '缓存命中', 'Cache'],
    ['cost', '对话花费', 'Conv Cost'], ['today', '今日花费', 'Today'], ['ttft', '首字延迟', 'TTFT'], ['speed', '输出速度', 'Speed'],
    ['quota_5h', '5 小时额度', '5h Quota'], ['quota_7d', '7 天额度', '7d Quota'], ['running', '运行状态', 'Status'], ['subagents', '子代理行', 'Subagents'],
  ];
  const CTX_PRESETS = [[0, '自动', 'Auto'], [200000, '200K', '200K'], [256000, '256K', '256K'], [512000, '512K', '512K'], [1000000, '1M', '1M']];
  const CHECK_SVG = '<svg width="11" height="11" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.8" aria-hidden="true"><path d="M5 13l4 4L19 7"/></svg>';

  function readSettingsForm() {
    const seg = {};
    for (const [k] of SEGMENTS) {
      const chip = panelSettings.querySelector(`[data-seg="${k}"]`);
      seg[k] = chip ? chip.getAttribute('aria-pressed') === 'true' : true;
    }
    const langActive = panelSettings.querySelector('[data-lang].on');
    const rlActive = panelSettings.querySelector('[data-rl].on');
    const qsrcActive = panelSettings.querySelector('[data-qsrc].on');
    const qnumActive = panelSettings.querySelector('[data-qnum].on');
    const ctxActive = panelSettings.querySelector('[data-ctx].on');
    const ctxSel = $('cfg-ctx-win-custom');
    const ctxVal = ctxSel ? Number(ctxSel.value) || 0 : (ctxActive ? Number(ctxActive.dataset.ctx) || 0 : 0);
    return {
      bar_enabled: $('cfg-bar-on').checked,
      dynamic_tab_title: $('cfg-tab-title').checked,
      toolbar_shortcut: $('cfg-toolbar-shortcut').checked,
      bar_segments: seg,
      ui_zh: $('cfg-zh').checked,
      official_i18n: $('cfg-official') ? $('cfg-official').checked : true,
      market_i18n: $('cfg-market') ? $('cfg-market').checked : true,
      panel_lang: langActive ? langActive.dataset.lang : 'zh',
      relaunch_mode: rlActive ? rlActive.dataset.rl : 'never',
      quota_source: qsrcActive ? qsrcActive.dataset.qsrc : 'auto',
      quota_number: qnumActive ? qnumActive.dataset.qnum : 'used',
      online_updates: $('cfg-online-upd').checked,
      auto_update: $('cfg-auto-upd').checked,
      online_data_sync: $('cfg-data-sync').checked,
      context_limit_override: ctxVal,
      cache_ttl_sec: Math.max(30, Number($('cfg-ttl').value) || 300),
      costly_call_usd: Math.max(0, Number($('cfg-costly').value) || 0),
      include_subagents: $('cfg-sub').checked,
    };
  }

  const isMac = /Mac/i.test(navigator.platform || navigator.userAgent);
  const shortcutKey = isMac ? 'Ctrl+Option+E' : 'Ctrl+Alt+E';

  // What the main windows' UI language leaves to the plugin (translator v17, following agy-zh-pack
  // v2.0.41): 'fill' = official Chinese, 'none' = another language, 'full' or '' = English / unknown.
  function zhSub(c, st) {
    const m = c.ui_zh && st ? st.uiMode : '';
    if (m === 'fill') return tr('界面已是官方中文，只补官方没翻的文字', 'Antigravity is in Chinese; only text it leaves in English is translated');
    if (m === 'none') return tr('界面是别的语言，只翻译 Swarm 面板', 'Antigravity is in another language; only the Swarm panel is translated');
    return tr('即时生效，不动对话内容与代码', 'Applies instantly without touching messages or code');
  }

  // Temporary English only exists while the UI is in English; an override left on can still be ended.
  function renderEnToggle(c, st) {
    const btn = $('btn-toggle-en');
    const sub = $('toggle-en-sub');
    const own = !!c.ui_zh && (st?.uiMode === 'fill' || st?.uiMode === 'none');
    if (btn) {
      btn.disabled = !c.ui_zh || !(st?.debug ?? true) || (own && !st?.zhPaused);
      btn.textContent = st?.zhPaused ? tr('切回中文', 'Resume ZH') : tr('临时英文', 'Pause ZH');
    }
    if (sub) {
      sub.textContent = own
        ? tr('现在用不上：换语言请到 Antigravity「设置 → 外观 → 语言」', 'Not needed now: change the language in Antigravity Settings → Appearance → Language')
        : tr(`快捷键 ${shortcutKey}，不改配置、刷新恢复中文`, `Shortcut ${shortcutKey}; keeps config, restores on reload`);
    }
  }

  // Sub-line under "Fill in with official translations" (following agy-zh-pack v2.0.38).
  function officialSub(c, st) {
    if (!c.ui_zh) return tr('要先打开「中文界面」', 'Turn on Chinese UI first');
    if (c.official_i18n === false) return tr('只用我们的词典', 'Uses our dictionary only');
    if (st && (st.uiMode === 'fill' || st.uiMode === 'none')) return tr('只在英文界面下用得上', 'Only used while Antigravity is in English');
    const of = st && st.official;
    if (of && of.n) return tr(`用 Antigravity 自带的中文包补了 ${of.n} 条、${of.r} 种句式`, `${of.n} entries and ${of.r} patterns from the Chinese pack bundled with Antigravity`);
    if (of && of.err) return tr('这个版本的 Antigravity 没有官方中文包（2.42.0 起才有）', 'This Antigravity has no official Chinese pack (2.42.0 and later)');
    return tr('连上主窗口后读取', 'Loads after the main window is connected');
  }

  // Sub-line under "Translate the plugin marketplace" (following agy-zh-pack v2.0.39).
  function marketSub(c, st) {
    if (!c.ui_zh) return tr('要先打开「中文界面」', 'Turn on Chinese UI first');
    if (c.online_data_sync === false) return tr('要先打开「在线同步词典与价格表」', 'Turn on "Sync dictionary & prices online" first');
    if (c.market_i18n === false) return tr('插件介绍保持英文，不下载译文', 'Plugin descriptions stay in English; nothing is downloaded');
    const m = st && st.market;
    if (m && m.n) return tr(`插件市场的 ${m.n} 条介绍有中文`, `${m.n} marketplace texts have Chinese`);
    if (m && m.busy) return tr('正在下载译文…', 'Downloading…');
    if (m && m.err) return tr('译文没下载成，之后会再试，也可以点下面的「同步」', 'Download failed; it is tried again later, or click "Sync" below');
    return tr('连上网后下载，约 0.4 MB', 'Downloads when online, about 0.4 MB');
  }

  // Sub-line under "Update the plugin automatically" (following agy-zh-pack v2.0.35).
  function autoUpdateSub(c, s) {
    if (c.online_updates === false) return tr('要先打开「自动检查插件更新」', 'Turn on "Auto-check plugin updates" first');
    if (!c.auto_update) return tr('有新版本时，自己点「更新」', 'Click "Update" yourself when there is a new version');
    if (s && s.available && s.autoAt > 0) {
      const v = esc(s.release?.latest || '');
      return s.autoAt > Date.now()
        ? tr(`v${v} 将在 ${mdHm(s.autoAt)} 后自动安装`, `v${v} installs automatically after ${mdHm(s.autoAt)}`)
        : tr(`v${v} 很快会自动安装`, `v${v} installs automatically soon`);
    }
    return tr('新版本发布满 1 天后自动安装', 'Installs a new version 1 day after its release');
  }

  function onSettingsChange() {
    const patch = readSettingsForm();
    const autoSw = $('cfg-auto-upd');
    if (autoSw) autoSw.disabled = !patch.online_updates;
    const autoSub = $('auto-update-summary');
    if (autoSub) autoSub.textContent = autoUpdateSub(patch, updateStatus);
    panelSettings.querySelector('.chip-cloud')?.classList.toggle('off', !patch.bar_enabled);
    renderEnToggle(patch, liveStatus);
    const zhSubEl = $('zh-sub');
    if (zhSubEl) zhSubEl.textContent = zhSub(patch, liveStatus);
    const offSw = $('cfg-official');
    if (offSw) offSw.disabled = !patch.ui_zh;
    const offSub = $('official-sub');
    if (offSub) offSub.textContent = officialSub(patch, liveStatus);
    renderMarketRow(patch, liveStatus);
    scheduleSave(patch);
  }

  function renderMarketRow(c, st) {
    const sw = $('cfg-market');
    if (sw) sw.disabled = !c.ui_zh || c.online_data_sync === false;
    const sub = $('market-sub');
    if (sub) sub.textContent = marketSub(c, st);
  }

  function tipBtn(id) {
    return `<button type="button" class="tip-btn ${openTip === id ? 'open' : ''}" data-tip="${id}" title="${esc(tr('查看说明', 'Show details'))}" aria-expanded="${openTip === id}">?</button>`;
  }

  function renderSettings(p, force = false) {
    if (!force && panelSettings.childElementCount) {
      updateLiveStatus();
      renderUpdateCenter();
      return;
    }
    const c = activeConfig(p);
    const sg = c.bar_segments || {};
    const panelLang = c.panel_lang || 'zh';
    const rlMode = c.relaunch_mode || 'never';
    const ctxVal = Number(c.context_limit_override) || 0;
    const isPresetCtx = CTX_PRESETS.some(([v]) => v === ctxVal);
    const showMacLauncher = liveStatus?.relaunch?.launcher ? !!liveStatus.relaunch.launcher.supported : isMac;

    const ctxControlHtml = isPresetCtx
      ? `<div class="pill-seg">
          ${CTX_PRESETS.map(([v, zh, en]) => `<button type="button" data-ctx="${v}" class="${ctxVal === v ? 'on' : ''}">${isEn() ? en : zh}</button>`).join('')}
        </div>`
      : `<select id="cfg-ctx-win-custom" class="t-select">
          ${CTX_PRESETS.map(([v, zh, en]) => `<option value="${v}">${isEn() ? en : zh}</option>`).join('')}
          <option value="${ctxVal}" selected>${fmtTok(ctxVal)} (${tr('自定义', 'Custom')})</option>
        </select>`;

    panelSettings.innerHTML = `
      <!-- Top Unified Health & Update Banner -->
      <div id="health-banner-wrap"></div>

      <!-- Section 1: Statusline Bar -->
      <div class="sec-title">
        <span>${tr('输入框状态栏', 'Input Statusline')}</span>
        <span id="save-state" class="save-state">${tr('自动保存', 'Auto-save')}</span>
      </div>
      <div class="surface">
        <div class="item">
          <div class="item-info">
            <div class="item-title">${tr('在输入框上方显示状态栏', 'Show statusline above chat input')} ${tipBtn('bar')}</div>
            <div class="item-sub">${tr('配色与外形样式请在「外观」页切换', 'Change palettes & visual style in the Theme tab')}</div>
          </div>
          <label class="m3-sw">
            <input id="cfg-bar-on" type="checkbox" ${c.bar_enabled !== false ? 'checked' : ''} />
            <span></span>
          </label>
        </div>
        ${openTip === 'bar' ? `<div class="tip-drawer">${tr('状态栏通过本地调试端口注入至对话输入框上方。点击下方任意字段标签立刻反映在顶部预览并自动保存到 config.toml。', 'Injected above the chat input over the local debug port. Toggle any segment chip below to preview immediately and save to config.toml.')}</div>` : ''}
        <div class="chip-cloud ${c.bar_enabled !== false ? '' : 'off'}">
          ${SEGMENTS.map(([k, zh, en]) => {
            const on = sg[k] !== false;
            const label = isEn() ? en : zh;
            return `<button type="button" class="t-chip ${on ? 'on' : ''}" data-seg="${k}" aria-pressed="${on}">${on ? CHECK_SVG : ''}<span>${label}</span></button>`;
          }).join('')}
        </div>
        <div class="item">
          <div class="item-info">
            <div class="item-title">${tr('动态右侧标签标题', 'Dynamic sidecar tab title')} ${tipBtn('tabtitle')}</div>
            <div class="item-sub">${tr('右侧面板标签实时显示上下文占比与花费（2.38+）', 'Show live context % and cost on the side panel tab (2.38+)')}</div>
          </div>
          <label class="m3-sw">
            <input id="cfg-tab-title" type="checkbox" ${c.dynamic_tab_title !== false ? 'checked' : ''} />
            <span></span>
          </label>
        </div>
        ${openTip === 'tabtitle' ? `<div class="tip-drawer">${tr('使用 Antigravity 2.38+ 的 setTabTitle 接口，在右侧辅助面板标签页实时显示上下文占比与当前对话花费（如 37% · $1.73）；关闭则恢复默认 Statusline。', 'Uses Antigravity 2.38+ setTabTitle to show live context usage and conversation cost (e.g. 37% · $1.73) on the side panel tab; turn off to restore "Statusline".')}</div>` : ''}
        <div class="item">
          <div class="item-info">
            <div class="item-title">${tr('标题栏右上角快捷图标', 'Titlebar shortcut icon')} ${tipBtn('toolbar')}</div>
            <div class="item-sub">${tr('在窗口右上角显示一键开关 Statusline 面板图标（2.38+）', 'Show quick-toggle Statusline icon in the top-right titlebar (2.38+)')}</div>
          </div>
          <label class="m3-sw">
            <input id="cfg-toolbar-shortcut" type="checkbox" ${c.toolbar_shortcut !== false ? 'checked' : ''} />
            <span></span>
          </label>
        </div>
        ${openTip === 'toolbar' ? `<div class="tip-drawer">${tr('在 Antigravity 2.38+ 右上角标题栏显示 Statusline 快捷图标，点击可一键展开或收起右侧面板。关闭后通过本地调试端口即时隐藏（无需重启或修改插件清单）；若未开启调试端口则默认保持显示。', 'Shows a quick-toggle Statusline icon in the Antigravity 2.38+ top-right titlebar. Turning it off hides the button immediately across all windows via the local debug port without modifying plugin manifests (stays shown if debug port is not connected).')}</div>` : ''}

        <div class="item">
          <div class="item-info">
            <div class="item-title">${tr('额度来源', 'Quota source')} ${tipBtn('qsrc')}</div>
            <div class="item-sub">${tr('状态栏和总览显示哪一组模型的额度', 'Which model group\'s quota the statusline and Overview show')}</div>
          </div>
          <div class="pill-seg">
            ${[['auto', tr('跟随模型', 'Follow model')], ['gemini', 'Gemini']].map(([v, label]) =>
              `<button type="button" data-qsrc="${v}" class="${(c.quota_source || 'auto') === v ? 'on' : ''}">${label}</button>`
            ).join('')}
          </div>
        </div>
        ${openTip === 'qsrc' ? `<div class="tip-drawer">${tr('「跟随模型」显示当前对话所用模型那一组的额度（默认）。选「Gemini」后始终显示 Gemini 那一组；当前模型是 Claude 或 GPT 时，状态栏额度前会标上「Gemini」，总览里另起一行显示当前模型那一组。没有 Gemini 额度数据时仍跟随模型。', 'Follow model shows the quota of the group the conversation\'s model belongs to (default). Gemini always shows the Gemini group; when the model is Claude or GPT, the statusline quota is labelled "Gemini" and Overview adds a line for the model\'s own group. Without Gemini quota data it still follows the model.')}</div>` : ''}
        <div class="item">
          <div class="item-info">
            <div class="item-title">${tr('额度数字', 'Quota number')}</div>
            <div class="item-sub">${tr('显示已用的比例，或剩下的比例；颜色仍按已用变化', 'Show the share used or the share left; colours still follow the share used')}</div>
          </div>
          <div class="pill-seg">
            ${[['used', tr('已用', 'Used')], ['left', tr('剩余', 'Left')]].map(([v, label]) =>
              `<button type="button" data-qnum="${v}" class="${(c.quota_number || 'used') === v ? 'on' : ''}">${label}</button>`
            ).join('')}
          </div>
        </div>
      </div>

      <!-- Section 2: Language & Debug Launch -->
      <div class="sec-title"><span>${tr('语言与调试启动', 'Language & Debug Launch')}</span></div>
      <div class="surface">
        <div class="item">
          <div class="item-info">
            <div class="item-title">${tr('面板与状态栏提示语言', 'Panel & tooltip language')} ${tipBtn('lang')}</div>
            <div class="item-sub">${tr('切换本面板与状态栏悬停提示的中英文', 'Language for this panel and statusline hover tooltips')}</div>
          </div>
          <div class="pill-seg">
            ${[['zh', '中文'], ['en', 'English'], ['auto', tr('跟随汉化', 'Follow UI')]].map(([v, label]) =>
              `<button type="button" data-lang="${v}" class="${panelLang === v ? 'on' : ''}">${label}</button>`
            ).join('')}
          </div>
        </div>
        ${openTip === 'lang' ? `<div class="tip-drawer">${tr('选择「跟随汉化」时，开启 Antigravity 中文界面则显示中文，关闭则自动切换为英文。', 'When set to "Follow UI", shows Chinese while Antigravity Chinese UI is enabled and English otherwise.')}</div>` : ''}

        <div class="item">
          <div class="item-info">
            <div class="item-title">${tr('中文界面（含 Swarm）', 'Antigravity Chinese UI (incl. Swarm)')} ${tipBtn('zh')}</div>
            <div class="item-sub" id="zh-sub">${zhSub(c, liveStatus)}</div>
          </div>
          <label class="m3-sw">
            <input id="cfg-zh" type="checkbox" ${c.ui_zh ? 'checked' : ''} />
            <span></span>
          </label>
        </div>
        ${openTip === 'zh' ? `<div class="tip-drawer">${tr('将 Antigravity 主界面与 Swarm 面板文案实时译为中文，词典来源于 agy-zh-pack。打开或关闭均立刻生效，无需刷新窗口。主窗口跟着 Antigravity 的界面语言走：英文界面整套翻译；官方中文界面只补官方没翻的（如斜杠命令和技能的说明）；别的语言不翻。Swarm 面板一直整套翻译。', 'Translates Antigravity UI and Swarm panes into Simplified Chinese in real time using the agy-zh-pack dictionary. Takes effect immediately without reload. Main windows follow the Antigravity UI language: everything is translated in English, only what is left in English (such as slash-command and skill descriptions) in the official Chinese UI, and nothing in other languages. The Swarm panel is always translated.')}</div>` : ''}

        <div class="item">
          <div class="item-info">
            <div class="item-title">${tr('补充官方译文', 'Fill in with official translations')} ${tipBtn('official')}</div>
            <div class="item-sub" id="official-sub">${officialSub(c, liveStatus)}</div>
          </div>
          <label class="m3-sw">
            <input id="cfg-official" type="checkbox" ${c.official_i18n !== false ? 'checked' : ''} ${c.ui_zh ? '' : 'disabled'} />
            <span></span>
          </label>
        </div>
        ${openTip === 'official' ? `<div class="tip-drawer">${tr('Antigravity 2.42.0 起自带官方中文包，2.43.0 起分批开放官方中文界面。界面还是英文时，我们词典没有的文字，用这个中文包补上；我们词典里有的照旧用我们的，功能名保留英文、单独出现的歧义词不翻，官方的“您”统一成“你”。中文包只从你电脑上的 Antigravity 读取，存在插件数据目录的 official-i18n.json，不上传、不分发；Antigravity 升级后自动重新读取。智能体写的内容（运行状态行、任务标题等）不套官方句式。只用于主窗口，Swarm 面板不用。', 'Antigravity 2.42.0 and later ship an official Chinese pack; the official Chinese UI has been rolling out since 2.43.0. While the UI is in English, text our dictionary does not cover is filled in from it; our dictionary always comes first, feature names stay English, and ambiguous single words stay untranslated. The pack is read only from Antigravity on this computer and cached in official-i18n.json in the plugin data folder; it is never uploaded or shared, and it is read again after Antigravity updates. Agent-written text (status line, task titles) is not changed by its patterns. Main windows only, not the Swarm panel.')}</div>` : ''}

        <div class="item">
          <div class="item-info">
            <div class="item-title">${tr('翻译插件市场', 'Translate the plugin marketplace')} ${tipBtn('market')}</div>
            <div class="item-sub" id="market-sub">${marketSub(c, liveStatus)}</div>
          </div>
          <label class="m3-sw">
            <input id="cfg-market" type="checkbox" ${c.market_i18n !== false ? 'checked' : ''} ${c.ui_zh && c.online_data_sync !== false ? '' : 'disabled'} />
            <span></span>
          </label>
        </div>
        ${openTip === 'market' ? `<div class="tip-drawer">${tr('把插件市场里的插件说明、示例提示词和技能说明翻成中文，品牌名和插件自己的 README 保持英文。译文来自 agy-zh-pack，单独一个文件，不在安装包里：中文界面、在线同步和这个开关都打开时才下载（约 0.4 MB），之后跟着词典每 6 小时更新一次。关掉后不再使用，也不再下载。', 'Translates plugin descriptions, sample prompts and skill descriptions in the plugin marketplace; brand names and the plugins\' own READMEs stay in English. The translations come from agy-zh-pack as a separate file that is not in the package: it is downloaded (about 0.4 MB) only while the Chinese UI, online sync and this switch are all on, then updated with the dictionary every 6 hours. Turning it off stops both using and downloading it.')}</div>` : ''}

        <div class="item">
          <div class="item-info">
            <div class="item-title">${tr('临时切回英文', 'Temporarily pause Chinese UI')}</div>
            <div class="item-sub" id="toggle-en-sub"></div>
          </div>
          <button id="btn-toggle-en" type="button" class="pill-btn" ${c.ui_zh ? '' : 'disabled'}></button>
        </div>

        <div class="item">
          <div class="item-info">
            <div class="item-title">${tr('未带调试端口启动时', 'When launched without debug port')} ${tipBtn('rl')}</div>
            <div class="item-sub">${tr('启动检测策略', 'Startup detection policy')}</div>
          </div>
          <div class="pill-seg">
            ${[['never', tr('不处理', 'Ignore')], ['ask', tr('询问', 'Ask')], ['auto', tr('自动', 'Auto')]].map(([v, label]) =>
              `<button type="button" data-rl="${v}" class="${rlMode === v ? 'on' : ''}">${label}</button>`
            ).join('')}
          </div>
        </div>
        ${openTip === 'rl' ? `<div class="tip-drawer">${tr('先核验主进程命令行确实未带 --remote-debugging-port 再触发，防止端口短暂繁忙时误重启 Antigravity。', 'Verifies the main process command line truly lacks --remote-debugging-port before prompting or relaunching.')}</div>` : ''}

        ${showMacLauncher ? `
        <div class="item" id="mac-launcher-row">
          <div class="item-info">
            <div class="item-title">${tr('macOS 调试启动器', 'macOS debug launcher')} ${tipBtn('launcher')}</div>
            <div class="item-sub" id="mac-launcher-sub">${tr('正在检测启动器状态…', 'Checking launcher status…')}</div>
          </div>
          <div id="mac-launcher-btns" class="btn-group"></div>
        </div>
        ${openTip === 'launcher' ? `<div class="tip-drawer">${tr('在 ~/Applications 生成纯 shell 包装的轻量应用「Antigravity (Statusline).app」（复制原版图标，不修改 Antigravity.app 本体，不影响签名与自动更新）。拖到程序坞代替原图标后，冷启动即直接携带 --remote-debugging-port=0，无需等待 3 秒后自动重开；移除时会先从 LaunchServices 注销，不留残留记录。', 'Creates a lightweight shell-wrapper app ("Antigravity (Statusline).app") in ~/Applications with Antigravity\'s icon without modifying Antigravity.app itself (preserves code signature & auto-updates). Drag it to your Dock so cold launches include --remote-debugging-port=0 directly; removing unregisters it cleanly from LaunchServices.')}</div>` : ''}
        ` : ''}

        <div class="item">
          <div class="item-info">
            <div class="item-title">${tr('以调试模式重启 Antigravity', 'Restart Antigravity with debug port')}</div>
            <div class="item-sub" id="restart-hint">${restartPending ? tr('正在退出 Antigravity，稍后自动重新打开…', 'Quitting Antigravity and reopening shortly…') : tr('关闭所有窗口并附带调试端口重新打开', 'Closes all windows and reopens with remote debugging enabled')}</div>
          </div>
          <button id="btn-restart" type="button" class="pill-btn err" ${restartPending ? 'disabled' : ''}>${restartPending ? tr('重启中…', 'Restarting…') : tr('重启', 'Restart')}</button>
        </div>
      </div>

      <!-- Section 3: Updates & Online Data Sync -->
      <div class="sec-title"><span>${tr('更新与在线数据', 'Updates & Online Data')}</span></div>
      <div class="surface">
        <div class="item">
          <div class="item-info">
            <div class="item-title">${tr('自动检查插件更新', 'Auto-check plugin updates')}</div>
            <div class="item-sub" id="plugin-update-summary">${tr('加载版本信息中…', 'Loading version info…')}</div>
          </div>
          <div class="btn-group">
            <span id="plugin-update-btns" class="btn-group"></span>
            <label class="m3-sw">
              <input id="cfg-online-upd" type="checkbox" ${c.online_updates !== false ? 'checked' : ''} />
              <span></span>
            </label>
          </div>
        </div>
        <div id="plugin-update-detail" class="update-detail-line hidden"></div>

        <div class="item">
          <div class="item-info">
            <div class="item-title">${tr('自动更新插件', 'Update the plugin automatically')} ${tipBtn('autoupd')}</div>
            <div class="item-sub" id="auto-update-summary">${autoUpdateSub(c, updateStatus)}</div>
          </div>
          <label class="m3-sw">
            <input id="cfg-auto-upd" type="checkbox" ${c.auto_update ? 'checked' : ''} ${c.online_updates !== false ? '' : 'disabled'} />
            <span></span>
          </label>
        </div>
        ${openTip === 'autoupd' ? `<div class="tip-drawer">${tr('默认关闭。打开后，新版本在 GitHub 发布满 1 天才会自动安装：某一版有问题时，这一天里可以撤下或发修正版，自动更新的人不会装到它。安装步骤和点「更新」一样（先核对 SHA256SUMS，备份后替换，出错自动回滚），装好后 sidecar 自动重启、状态栏重新加载几秒，不打断对话；之后在看得见的窗口底部提示一次。同一个版本 6 小时内最多自动尝试一次；版本信息超过 12 小时没检查成功时先不装。开发目录（含 .git）不会自动更新。', 'Off by default. When on, a new version installs automatically once it has been on GitHub for a day, so a bad release can be pulled or fixed before it reaches anyone. It installs exactly like "Update" (SHA256SUMS check, backup, replace, rollback on error); the sidecar restarts and the status bar reloads for a few seconds without interrupting conversations, then a one-time notice appears at the bottom of a visible window. The same version is tried at most once every 6 hours, and nothing installs while the version info is more than 12 hours old. Dev checkouts (.git) never update automatically.')}</div>` : ''}

        <div class="item">
          <div class="item-info">
            <div class="item-title">${tr('在线同步词典与价格表', 'Sync dictionary & prices online')}</div>
            <div class="item-sub" id="data-sync-summary">${tr('加载同步状态中…', 'Loading sync status…')}</div>
          </div>
          <div class="btn-group">
            <button type="button" id="btn-sync-data" class="pill-btn sm">${tr('同步', 'Sync')}</button>
            <label class="m3-sw">
              <input id="cfg-data-sync" type="checkbox" ${c.online_data_sync !== false ? 'checked' : ''} />
              <span></span>
            </label>
          </div>
        </div>
        <div id="data-sync-detail" class="update-detail-line hidden"></div>
      </div>

      <!-- Section 4: Calculation Config (config.toml) -->
      <div class="sec-title"><span>${tr('计算口径', 'Calculation')}</span><span class="sec-meta">config.toml</span></div>
      <div class="surface">
        <div class="item">
          <div class="item-info">
            <div class="item-title">${tr('上下文上限', 'Context window limit')}</div>
            <div class="item-sub">${tr('默认使用后台 maxContextTokens', 'Defaults to backend maxContextTokens')}</div>
          </div>
          ${ctxControlHtml}
        </div>
        <div class="item">
          <div class="item-info">
            <div class="item-title">${tr('Prompt 缓存 TTL（秒）', 'Prompt cache TTL (sec)')}</div>
            <div class="item-sub">${tr('概览页「缓存热度」倒计时', 'Warm-cache countdown in Overview')}</div>
          </div>
          <input id="cfg-ttl" type="number" step="30" min="30" class="t-input" value="${c.cache_ttl_sec || 300}" />
        </div>
        <div class="item">
          <div class="item-info">
            <div class="item-title">${tr('高价调用提醒阈值（$）', 'Costly call alert threshold ($)')}</div>
            <div class="item-sub">${tr('达标在状态栏与明细标红，填 0 关闭', 'Highlights calls in bar & details; 0 disables')}</div>
          </div>
          <input id="cfg-costly" type="number" step="0.1" min="0" class="t-input" value="${c.costly_call_usd ?? 0.5}" />
        </div>
        <div class="item">
          <div class="item-info">
            <div class="item-title">${tr('总计包含子代理', 'Include subagents in totals')}</div>
            <div class="item-sub">${tr('将子代理 Token 与费用计入主对话总计', 'Roll subagent tokens & cost into the root conversation')}</div>
          </div>
          <label class="m3-sw">
            <input id="cfg-sub" type="checkbox" ${c.include_subagents !== false ? 'checked' : ''} />
            <span></span>
          </label>
        </div>
      </div>
      <div class="form-hint" style="margin:8px 4px 0">${tr('模型单价（含 Claude 缓存写入与分时调价）可在 config.toml 的 [[models]] 中自定义。', 'Custom model rates (including Claude cache-write and scheduled price tiers) can be configured under [[models]] in config.toml.')}</div>
    `;

    panelSettings.querySelectorAll('[data-tip]').forEach((b) => {
      b.addEventListener('click', () => {
        openTip = openTip === b.dataset.tip ? '' : b.dataset.tip;
        if (last) renderSettings(last, true);
      });
    });
    panelSettings.querySelectorAll('[data-seg]').forEach((chip) => {
      chip.addEventListener('click', () => {
        const next = chip.getAttribute('aria-pressed') !== 'true';
        chip.setAttribute('aria-pressed', String(next));
        chip.classList.toggle('on', next);
        const label = chip.querySelector('span')?.textContent || '';
        chip.innerHTML = `${next ? CHECK_SVG : ''}<span>${esc(label)}</span>`;
        onSettingsChange();
      });
    });
    panelSettings.querySelectorAll('[data-lang]').forEach((b) => {
      b.addEventListener('click', () => {
        panelSettings.querySelectorAll('[data-lang]').forEach((x) => x.classList.toggle('on', x === b));
        onSettingsChange();
      });
    });
    for (const key of ['qsrc', 'qnum']) {
      panelSettings.querySelectorAll(`[data-${key}]`).forEach((b) => {
        b.addEventListener('click', () => {
          panelSettings.querySelectorAll(`[data-${key}]`).forEach((x) => x.classList.toggle('on', x === b));
          onSettingsChange();
        });
      });
    }
    panelSettings.querySelectorAll('[data-rl]').forEach((b) => {
      b.addEventListener('click', () => {
        panelSettings.querySelectorAll('[data-rl]').forEach((x) => x.classList.toggle('on', x === b));
        onSettingsChange();
      });
    });
    panelSettings.querySelectorAll('[data-ctx]').forEach((b) => {
      b.addEventListener('click', () => {
        panelSettings.querySelectorAll('[data-ctx]').forEach((x) => x.classList.toggle('on', x === b));
        onSettingsChange();
      });
    });
    panelSettings.querySelectorAll('input[type=checkbox], select').forEach((el) => el.addEventListener('change', onSettingsChange));
    $('cfg-ttl').addEventListener('change', onSettingsChange);
    $('cfg-costly').addEventListener('change', onSettingsChange);
    $('btn-restart').addEventListener('click', onRestart);
    $('btn-toggle-en')?.addEventListener('click', async () => {
      const btn = $('btn-toggle-en');
      if (!btn || btn.disabled) return;
      btn.disabled = true;
      try {
        const res = await postJson('/api/i18n/toggle-english', {});
        const j = await res.json().catch(() => ({}));
        if (liveStatus) liveStatus.zhPaused = !!j.paused;
      } catch (e) {}
      await updateLiveStatus();
    });
    $('btn-sync-data')?.addEventListener('click', onSyncDataClick);

    renderEnToggle(c, liveStatus);
    renderHealthBanner();
    renderMacLauncher();
    renderUpdateCenter();
    updateLiveStatus();
    if (!updateStatus) refreshUpdateStatus();
  }

  let launcherBusy = false;
  let launcherNotice = null;

  function renderMacLauncher() {
    const row = $('mac-launcher-row');
    const sub = $('mac-launcher-sub');
    const btns = $('mac-launcher-btns');
    if (!row || !sub || !btns) return;
    const info = liveStatus?.relaunch?.launcher;
    if (info && !info.supported) {
      row.classList.add('hidden');
      return;
    }
    row.classList.remove('hidden');
    const installed = !!info?.installed;
    sub.classList.toggle('err', !!launcherNotice?.err);
    if (launcherNotice) {
      sub.textContent = launcherNotice.text;
    } else if (!info) {
      sub.textContent = tr('正在检测启动器状态…', 'Checking launcher status…');
    } else if (installed) {
      sub.textContent = tr(
        `已创建：~/Applications/${info.name || 'Antigravity (Statusline).app'}（拖到程序坞即可）`,
        `Installed: ~/Applications/${info.name || 'Antigravity (Statusline).app'} (drag to Dock)`
      );
    } else {
      sub.textContent = tr(
        '在 ~/Applications 生成轻量启动器，从程序坞打开即可直接生效',
        'Creates a lightweight launcher in ~/Applications for one-step Dock launches'
      );
    }

    if (!info) {
      btns.innerHTML = '';
      return;
    }
    if (installed) {
      btns.innerHTML = `
        <button type="button" id="btn-launcher-reveal" class="pill-btn sm" ${launcherBusy ? 'disabled' : ''}>${tr('显示', 'Reveal')}</button>
        <button type="button" id="btn-launcher-remove" class="pill-btn sm err" ${launcherBusy ? 'disabled' : ''}>${launcherBusy ? tr('处理中…', 'Working…') : tr('移除', 'Remove')}</button>
      `;
      $('btn-launcher-reveal')?.addEventListener('click', () => onMacLauncherAction('reveal'));
      $('btn-launcher-remove')?.addEventListener('click', () => onMacLauncherAction('remove'));
    } else {
      btns.innerHTML = `<button type="button" id="btn-launcher-create" class="pill-btn sm pri" ${launcherBusy ? 'disabled' : ''}>${launcherBusy ? tr('创建中…', 'Creating…') : tr('创建', 'Create')}</button>`;
      $('btn-launcher-create')?.addEventListener('click', () => onMacLauncherAction('create'));
    }
  }

  async function onMacLauncherAction(action) {
    if (launcherBusy) return;
    launcherBusy = true;
    launcherNotice = null;
    renderMacLauncher();
    try {
      const res = await postJson(`/api/mac-launcher/${action}`, {});
      const j = await res.json().catch(() => ({}));
      if (!res.ok || !j.ok) throw new Error(j.error || 'HTTP ' + res.status);
      if (j.launcher) {
        if (!liveStatus) liveStatus = {};
        if (!liveStatus.relaunch) liveStatus.relaunch = {};
        liveStatus.relaunch.launcher = j.launcher;
      }
      if (action === 'create') {
        launcherNotice = {
          text: tr('已创建到 ~/Applications，点「显示」可直接拖到程序坞', 'Created in ~/Applications — click Reveal to drag it to your Dock'),
          err: false,
        };
      } else if (action === 'remove') {
        launcherNotice = {
          text: tr('已注销并移除启动器', 'Unregistered and removed launcher'),
          err: false,
        };
      }
    } catch (e) {
      launcherNotice = {
        text: tr('操作失败：', 'Failed: ') + (e.message || String(e)),
        err: true,
      };
    } finally {
      launcherBusy = false;
      renderMacLauncher();
    }
  }

  function renderHealthBanner() {
    const wrap = $('health-banner-wrap');
    if (!wrap) return;
    const j = liveStatus;
    const s = updateStatus;
    const rel = s?.release || {};
    const debugOk = j ? !!j.debug : true;
    const title = !j
      ? tr('检测连接状态中…', 'Checking connection…')
      : debugOk
        ? tr(
            `调试端口已连接${j.zhPaused ? '（当前临时英文）' : ''}`,
            `Debug port connected${j.zhPaused ? ' (ZH paused)' : ''}`
          )
        : tr('未连上调试端口：状态栏和中文界面需要调试模式启动', 'Debug port not connected: statusline & Chinese UI require debug launch');
    let sub = tr('加载版本信息中…', 'Loading version info…');
    if (s) {
      sub = s.available
        ? tr(`v${s.current} → 发现新版本 v${rel.latest}`, `v${s.current} → v${rel.latest} available`)
        : tr(`当前 v${s.current}${rel.latest ? ' · 已是最新' : ''}`, `v${s.current}${rel.latest ? ' · Up to date' : ''}`);
    }
    const ico = debugOk
      ? '<svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round"><path d="M5 13l4 4L19 7"/></svg>'
      : '<svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round"><path d="M12 9v4m0 4h.01M10.3 3.9L1.8 18a2 2 0 0 0 1.7 3h17a2 2 0 0 0 1.7-3L13.7 3.9a2 2 0 0 0-3.4 0z"/></svg>';

    const quickUpdBtn = s?.available && s?.canSelfUpdate
      ? `<button type="button" class="pill-btn sm pri" id="btn-banner-upd" ${s.installing || s.restartPending ? 'disabled' : ''}>${s.installing ? tr('更新中…', 'Updating…') : tr('更新 v', 'Update v') + esc(rel.latest)}</button>`
      : '';

    let diagHtml = '';
    if (diagOpen) {
      const rawFlag = j?.relaunch?.lastFlag || '';
      const flag = (rawFlag && (!j?.debug || rawFlag === 'flag')) ? ` · ${tr('进程校验', 'Flag')}: ${esc(rawFlag)}` : '';
      const swarm = j?.swarmFrames ? ` · ${tr('Swarm 面板', 'Swarm frames')}: ${j.swarmFrames}` : '';
      const panes = j?.panes?.length ? `<div>showing: ${j.panes.map((x) => esc(String(x).slice(0, 8))).join(', ')}</div>` : '';
      diagHtml = `
        <div class="diag-card">
          <div class="diag-head">
            <span>${tr('连接诊断信息', 'Connection Diagnostics')}</span>
            <button type="button" class="pill-btn sm err" id="btn-diag-restart" ${restartPending ? 'disabled' : ''}>${restartPending ? tr('重启中…', 'Restarting…') : tr('以调试模式重启', 'Restart in debug mode')}</button>
          </div>
          <div>CDP: ${esc(j?.cdp || '—')}${swarm}${flag}</div>
          <div>language_server: ${esc(j?.ls || '—')}</div>
          ${panes}
        </div>`;
    }

    wrap.innerHTML = `
      <div class="health-banner ${debugOk ? '' : 'warn'}">
        <div class="health-banner-l">
          <div class="health-ico">${ico}</div>
          <div style="min-width:0">
            <div class="health-title">${esc(title)}</div>
            <div class="health-sub">${esc(sub)}</div>
          </div>
        </div>
        <div class="btn-group">
          <button type="button" class="pill-btn sm" id="btn-toggle-diag" style="background:color-mix(in srgb,currentColor 15%,transparent);color:inherit">${diagOpen ? tr('收起诊断', 'Hide diag') : tr('诊断', 'Diagnostics')}</button>
          ${quickUpdBtn}
        </div>
      </div>
      ${diagHtml}
    `;

    $('btn-toggle-diag')?.addEventListener('click', () => { diagOpen = !diagOpen; renderHealthBanner(); });
    $('btn-diag-restart')?.addEventListener('click', onRestart);
    $('btn-banner-upd')?.addEventListener('click', onInstallUpdateClick);
  }

  // ---------------------------------------------------------------- Update Center logic
  async function refreshUpdateStatus() {
    try {
      const res = await fetch('/api/update/status', { cache: 'no-store' });
      if (!res.ok) return;
      updateStatus = await res.json();
      updateDot?.classList.toggle('hidden', !updateStatus.available);
      if (activeTab === 'settings') {
        renderHealthBanner();
        renderUpdateCenter();
      }
      if (updateStatus.installing && !updatePollTimer) {
        updatePollTimer = setInterval(async () => {
          await refreshUpdateStatus();
          if (!updateStatus?.installing) {
            clearInterval(updatePollTimer);
            updatePollTimer = 0;
          }
        }, 1200);
      }
    } catch (e) {}
  }

  async function onCheckUpdateClick() {
    const btn = $('btn-check-upd');
    if (btn) { btn.disabled = true; btn.textContent = tr('检查中…', 'Checking…'); }
    try {
      await postJson('/api/update/check', {});
    } catch (e) {}
    await refreshUpdateStatus();
  }

  async function onInstallUpdateClick() {
    for (const id of ['btn-install-upd', 'btn-banner-upd']) {
      const b = $(id);
      if (b) { b.disabled = true; b.textContent = tr('启动更新…', 'Starting…'); }
    }
    try {
      const res = await postJson('/api/update/install', {});
      const j = await res.json().catch(() => ({}));
      if (!res.ok) alert(j.error || tr('更新失败', 'Update failed'));
    } catch (e) {
      alert(tr('更新失败：', 'Update failed: ') + e.message);
    }
    await refreshUpdateStatus();
  }

  async function onSyncDataClick() {
    const btn = $('btn-sync-data');
    if (btn) { btn.disabled = true; btn.textContent = tr('同步中…', 'Syncing…'); }
    try {
      await postJson('/api/data-sync', {});
    } catch (e) {}
    await refreshUpdateStatus();
    lastJson = '';
    poll();
  }

  function renderUpdateCenter() {
    const pSum = $('plugin-update-summary');
    const pBtns = $('plugin-update-btns');
    const pDet = $('plugin-update-detail');
    const dSum = $('data-sync-summary');
    const dBtn = $('btn-sync-data');
    const dDet = $('data-sync-detail');
    if (!pSum || !dSum) return;
    if (!updateStatus) {
      pSum.textContent = tr('加载版本信息中…', 'Loading version info…');
      dSum.textContent = tr('加载同步状态中…', 'Loading sync status…');
      return;
    }
    const s = updateStatus;
    const rel = s.release || {};
    const inst = s.install || {};
    const ds = s.dataSync || {};

    let verLine = tr(`当前 v${esc(s.current)}`, `v${esc(s.current)}`);
    if (s.available) verLine += ` · <span class="ok">${tr(`发现 v${esc(rel.latest)}`, `v${esc(rel.latest)} available`)}</span>`;
    else if (rel.latest) verLine += tr(' · 已是最新', ' · Up to date');
    verLine += tr(`（${fmtAgo(rel.checked_at)}检查）`, ` (checked ${fmtAgo(rel.checked_at)})`);
    pSum.innerHTML = verLine;

    let btnsHtml = `<button type="button" id="btn-check-upd" class="pill-btn sm" ${s.checking || s.installing ? 'disabled' : ''}>${s.checking ? tr('检查中…', 'Checking…') : tr('检查', 'Check')}</button>`;
    if (s.available && s.canSelfUpdate) {
      btnsHtml += `<button type="button" id="btn-install-upd" class="pill-btn sm pri" ${s.installing || s.restartPending ? 'disabled' : ''}>${s.installing ? tr('更新中…', 'Updating…') : tr('更新', 'Update')}</button>`;
    }
    pBtns.innerHTML = btnsHtml;

    const pNotes = [];
    if (inst.status && inst.status !== 'idle') {
      const map = {
        downloading: tr('正在下载安装包…', 'Downloading package…'),
        verifying: tr('正在校验 SHA256SUMS…', 'Verifying SHA256SUMS…'),
        installing: tr('正在备份并替换插件文件…', 'Backing up and installing plugin files…'),
        installed: inst.version === s.current
          ? (inst.auto
            ? tr(`已自动更新到 v${esc(inst.version)}（${mdHm(inst.at_ms)}）`, `Updated to v${esc(inst.version)} automatically (${mdHm(inst.at_ms)})`)
            : tr(`已更新到 v${esc(inst.version)}（${mdHm(inst.at_ms)}）`, `Updated to v${esc(inst.version)} (${mdHm(inst.at_ms)})`))
          : inst.auto
            ? tr(`已自动安装 v${esc(inst.version)}，没有对话在运行时插件会自动重启生效`, `Installed v${esc(inst.version)} automatically; the plugin restarts once no conversation is running`)
            : tr(`已安装 v${esc(inst.version)}，sidecar 将自动重启生效`, `Installed v${esc(inst.version)}; sidecar will restart automatically`),
        failed: tr(`更新失败：${esc(inst.error || '未知错误')}`, `Update failed: ${esc(inst.error || 'unknown error')}`),
      };
      pNotes.push(`<div class="${inst.status === 'failed' ? 'err' : 'ok'}">${map[inst.status] || esc(inst.status)}</div>`);
    }
    if (s.available && s.devCheckout) {
      pNotes.push(`<div class="bad">${tr('当前运行在开发仓库目录（含 .git），请用 git pull &amp;&amp; cargo build 更新', 'Running from a dev checkout (.git); update with git pull &amp;&amp; cargo build')}</div>`);
    }
    if (rel.error) {
      pNotes.push(`<div class="err">${tr('检查失败：', 'Check failed: ')}${esc(rel.error)}</div>`);
    }
    if (rel.html_url) {
      pNotes.push(`<div><a href="${esc(rel.html_url)}" target="_blank" rel="noreferrer">${tr('查看 GitHub Release Notes ↗', 'View GitHub Release Notes ↗')}</a></div>`);
    }
    pDet.innerHTML = pNotes.join('');
    pDet.classList.toggle('hidden', pNotes.length === 0);

    dSum.textContent = ds.synced_at
      ? tr(
          `词典 ${ds.dict_entries} 条 · 规则 ${ds.rule_entries} 条 · ${ds.prices_models || 0} 模型 · ${fmtAgo(ds.synced_at)}同步`,
          `${ds.dict_entries} dict · ${ds.rule_entries} rules · ${ds.prices_models || 0} models · synced ${fmtAgo(ds.synced_at)}`
        )
      : tr('尚未在线同步（当前使用内置词典与价格表）', 'Not synced online yet (using bundled dictionary & prices)');
    if (dBtn) {
      dBtn.disabled = !!s.syncingData;
      dBtn.textContent = s.syncingData ? tr('同步中…', 'Syncing…') : tr('同步', 'Sync');
    }
    const dNotes = [];
    if (ds.error) dNotes.push(`<div class="err">${tr('同步失败：', 'Sync failed: ')}${esc(ds.error)}</div>`);
    if (ds.synced_at) dNotes.push(`<div>${esc(ds.source_host)} @ ${esc(ds.commit)} · ${tr('价格表', 'Prices')} ${esc(ds.prices_updated || '—')}</div>`);
    dDet.innerHTML = dNotes.join('');
    dDet.classList.toggle('hidden', dNotes.length === 0);

    $('btn-check-upd')?.addEventListener('click', onCheckUpdateClick);
    $('btn-install-upd')?.addEventListener('click', onInstallUpdateClick);
    const autoSub = $('auto-update-summary');
    if (autoSub) autoSub.textContent = autoUpdateSub({ online_updates: s.onlineUpdates, auto_update: s.autoUpdate }, s);
  }

  // ---------------------------------------------------------------- confirm modal & debug relaunch
  let confirmResolver = null;
  function openConfirmModal({ title, bodyHtml, okText = tr('确认', 'Confirm'), cancelText = tr('取消', 'Cancel'), danger = false, focusCancel = true }) {
    const modal = $('confirm-modal');
    if (!modal) return Promise.resolve(false);
    if (confirmResolver) {
      confirmResolver(false);
      confirmResolver = null;
    }
    $('confirm-modal-title').textContent = title;
    $('confirm-modal-body').innerHTML = bodyHtml;
    const cancelBtn = $('confirm-modal-cancel');
    const okBtn = $('confirm-modal-ok');
    cancelBtn.textContent = cancelText;
    okBtn.textContent = okText;
    okBtn.className = 'pill-btn ' + (danger ? 'err-fill' : 'pri');
    modal.classList.remove('hidden');

    return new Promise((resolve) => {
      const finish = (accepted) => {
        if (!confirmResolver) return;
        confirmResolver = null;
        modal.classList.add('hidden');
        cancelBtn.removeEventListener('click', onCancel);
        okBtn.removeEventListener('click', onOk);
        modal.removeEventListener('click', onBackdrop);
        document.removeEventListener('keydown', onKey);
        resolve(accepted);
      };
      const onCancel = () => finish(false);
      const onOk = () => finish(true);
      const onBackdrop = (e) => { if (e.target === modal) finish(false); };
      const onKey = (e) => {
        if (e.key === 'Escape') {
          e.preventDefault();
          finish(false);
        }
      };
      confirmResolver = finish;
      cancelBtn.addEventListener('click', onCancel);
      okBtn.addEventListener('click', onOk);
      modal.addEventListener('click', onBackdrop);
      document.addEventListener('keydown', onKey);
      (focusCancel ? cancelBtn : okBtn).focus();
    });
  }

  let restartChecking = false;
  let restartPending = false;
  let restartTimeout = 0;
  function resetRestartUi(message = '', isErr = false) {
    clearTimeout(restartTimeout);
    restartTimeout = 0;
    restartPending = false;
    const btn = $('btn-restart');
    const diagBtn = $('btn-diag-restart');
    const hint = $('restart-hint');
    if (btn) { btn.disabled = false; btn.textContent = tr('重启', 'Restart'); }
    if (diagBtn) { diagBtn.disabled = false; diagBtn.textContent = tr('以调试模式重启', 'Restart in debug mode'); }
    if (hint) {
      hint.textContent = message || tr('关闭所有窗口并附带调试端口重新打开', 'Closes all windows and reopens with remote debugging enabled');
      hint.classList.toggle('err', !!isErr);
    }
  }

  async function onRestart() {
    if (restartPending || restartChecking) return;
    restartChecking = true;
    const btn = $('btn-restart');
    if (btn) btn.disabled = true;
    let running = 0;
    try {
      const status = await (await fetch('/api/live-status', { cache: 'no-store' })).json();
      running = Number(status.running) || 0;
    } catch (e) {} finally {
      restartChecking = false;
      const curBtn = $('btn-restart');
      if (curBtn && !restartPending) curBtn.disabled = false;
    }

    const bodyHtml =
      `<div>${tr('将关闭当前所有 Antigravity 窗口，并附带 <code>--remote-debugging-port=0</code> 重新打开。对话记录会保留。', 'This closes all Antigravity windows and reopens with <code>--remote-debugging-port=0</code>. Conversations are preserved.')}</div>` +
      (running > 0 ? `<div class="modal-warn">${tr(`当前有 ${running} 个对话正在运行，重启会中断正在进行的任务。`, `${running} conversation(s) currently running; restarting will interrupt active tasks.`)}</div>` : '');

    const ok = await openConfirmModal({
      title: tr('以调试模式重启 Antigravity？', 'Restart Antigravity in debug mode?'),
      bodyHtml,
      okText: tr('确认重启', 'Restart'),
      cancelText: tr('取消', 'Cancel'),
      danger: true,
      focusCancel: running > 0,
    });
    if (!ok) {
      $('btn-restart')?.focus();
      return;
    }

    restartPending = true;
    for (const id of ['btn-restart', 'btn-diag-restart']) {
      const b = $(id);
      if (b) { b.disabled = true; b.textContent = tr('重启中…', 'Restarting…'); }
    }
    const hint = $('restart-hint');
    if (hint) {
      hint.classList.remove('err');
      hint.textContent = tr('正在退出 Antigravity，稍后自动重新打开…', 'Quitting Antigravity and reopening shortly…');
    }
    try {
      const res = await postJson('/api/restart-debug', {});
      const j = await res.json().catch(() => ({}));
      if (!res.ok) throw new Error(j.error || 'HTTP ' + res.status);
      restartTimeout = setTimeout(() => {
        resetRestartUi(tr('重启超时：Antigravity 未退出，请检查是否有未保存确认窗或查看 relaunch.log', 'Restart timed out: Antigravity did not quit; check for unsaved dialogs or relaunch.log'), true);
      }, 20000);
    } catch (e) {
      resetRestartUi(tr('重启失败：', 'Restart failed: ') + e.message, true);
    }
  }

  async function updateLiveStatus() {
    const enBtn = $('btn-toggle-en');
    const wrap = $('health-banner-wrap');
    if (!enBtn && !wrap) return;
    try {
      const res = await fetch('/api/live-status', { cache: 'no-store' });
      if (!res.ok) throw new Error('HTTP ' + res.status);
      const j = await res.json();
      liveStatus = j;
      const zhNow = { ui_zh: $('cfg-zh') ? $('cfg-zh').checked : !!j.uiZh };
      renderEnToggle(zhNow, j);
      const zhSubEl = $('zh-sub');
      if (zhSubEl) zhSubEl.textContent = zhSub(zhNow, j);
      const offSub = $('official-sub');
      if (offSub) {
        offSub.textContent = officialSub({
          ui_zh: $('cfg-zh') ? $('cfg-zh').checked : !!j.uiZh,
          official_i18n: $('cfg-official') ? $('cfg-official').checked : j.official?.on !== false,
        }, j);
      }
      renderMarketRow({
        ...zhNow,
        online_data_sync: $('cfg-data-sync') ? $('cfg-data-sync').checked : true,
        market_i18n: $('cfg-market') ? $('cfg-market').checked : true,
      }, j);
      renderHealthBanner();
      renderMacLauncher();
    } catch (e) {
      if (wrap) wrap.innerHTML = `<div class="diag-card">${tr(`暂时无法读取运行状态（${esc(e.message || '连接失败')}），恢复后会自动刷新`, `Unable to read live status (${esc(e.message || 'connection failed')}); will retry automatically`)}</div>`;
    }
  }

  // ---------------------------------------------------------------- main poll loop
  const PANEL_ACTIVE_MS = 1500;
  const PANEL_IDLE_MS = 12000;
  const PANEL_ERR_MS = 5000;
  const PANEL_INTERACT_WINDOW_MS = 60000;
  let panelHover = false;
  let panelInteractedAt = Date.now();
  let lastPollAt = 0;
  let panelConnErr = null;

  function setConnError(msg) {
    if (msg) {
      panelConnErr = msg;
      livePill.classList.remove('running');
      livePill.classList.add('offline');
      liveLabel.textContent = tr('重连中', 'Reconnecting');
      if (connBanner) {
        connBanner.textContent = tr(`暂时连不上 sidecar（${msg}），正在自动重试…`, `Cannot reach sidecar (${msg}), retrying…`);
        connBanner.classList.remove('hidden');
      }
      return;
    }
    if (!panelConnErr) return;
    panelConnErr = null;
    livePill.classList.remove('offline');
    if (connBanner) {
      connBanner.textContent = '';
      connBanner.classList.add('hidden');
    }
    if (last) {
      const running = !!barView(last).main.running;
      livePill.classList.toggle('running', running);
      liveLabel.textContent = last.activity || (running ? tr('运行中', 'Running') : tr('空闲', 'Idle'));
    }
    if (activeTab === 'settings') updateLiveStatus();
  }

  function isPanelRunning() {
    return !!(last && barView(last).main.running);
  }

  function isPanelAttended() {
    return panelHover || (Date.now() - panelInteractedAt < PANEL_INTERACT_WINDOW_MS);
  }

  function nextPollDelay() {
    if (panelConnErr) return PANEL_ERR_MS;
    if (isPanelRunning() || isPanelAttended()) return PANEL_ACTIVE_MS;
    return PANEL_IDLE_MS;
  }

  function renderPanels(p, force = false) {
    const turnsTotal = p.turnsTotal ?? p.turns?.length ?? 0;
    turnsCountEl.textContent = turnsTotal ? String(turnsTotal) : '';
    if (activeTab === 'overview') renderOverview(p);
    else if (activeTab === 'turns') renderTurns(p);
    else if (activeTab === 'usage') {
      if (!usageData) loadUsage();
      else if (force) renderUsage();
    }
    else if (activeTab === 'theme') renderTheme(p, force);
    else if (activeTab === 'settings') renderSettings(p, force);
  }

  function renderEmpty(msg) {
    stripEl.replaceChildren();
    panelOverview.innerHTML = `<div class="empty-msg">${esc(msg)}</div>`;
  }

  async function pollOnce() {
    lastPollAt = Date.now();
    try {
      const convId = selectedConvId;
      const qs = new URLSearchParams();
      if (convId) qs.set('conversationId', convId);
      const res = await fetch(`/api/panel?${qs}`, { cache: 'no-store' });
      if (!res.ok) {
        setConnError('HTTP ' + res.status);
        return;
      }
      const text = await res.text();
      if (convId !== selectedConvId) return;
      // Clear any transient disconnect banner even if the recovered payload matches `lastJson`.
      setConnError(null);
      if (text === lastJson) return;
      lastJson = text;
      const p = JSON.parse(text);
      const prevLang = curLang;
      const prevHideAcct = last ? !!last.hideAccountInfo : null;
      const nextLang = effectiveLang(p);
      const langChanged = nextLang !== prevLang;
      if (!p.id) {
        last = p;
        if (langChanged) syncStaticLang();
        syncTabTitle(null);
        renderEmpty(p.error || tr('还没有对话', 'No conversations yet'));
        return;
      }
      last = p;
      if (langChanged) syncStaticLang();
      const hideAcctChanged = prevHideAcct !== null && prevHideAcct !== !!p.hideAccountInfo;

      syncHeaderDynamic(p);
      renderStrip(p);
      syncTabTitle(p);
      renderPanels(p, langChanged);
      if (hideAcctChanged) {
        if (activeTab === 'usage') {
          if (usageData) renderUsage();
          loadUsage();
        } else {
          usageData = null;
        }
      }
    } catch (err) {
      setConnError(err?.message || tr('连接中断', 'Connection lost'));
      console.error('statusline poll failed:', err);
    }
  }

  let pollRun = null;
  let pollQueued = null;
  let pollTimer = 0;
  function scheduleNextPoll() {
    clearTimeout(pollTimer);
    pollTimer = 0;
    if (document.hidden) return;
    pollTimer = setTimeout(() => {
      pollTimer = 0;
      if (!document.hidden) poll();
    }, nextPollDelay());
  }
  function poll() {
    if (pollRun) {
      pollQueued ??= pollRun.then(() => { pollQueued = null; return poll(); });
      return pollQueued;
    }
    clearTimeout(pollTimer);
    pollTimer = 0;
    pollRun = pollOnce().finally(() => {
      pollRun = null;
      scheduleNextPoll();
    });
    return pollRun;
  }
  function wakePanelPoll(forceNow = false) {
    panelInteractedAt = Date.now();
    if (document.hidden) return;
    if (forceNow || panelConnErr || Date.now() - lastPollAt >= PANEL_ACTIVE_MS) {
      poll();
    } else if (pollTimer) {
      scheduleNextPoll();
    }
  }
  document.addEventListener('mouseenter', () => {
    panelHover = true;
    wakePanelPoll(false);
  });
  document.addEventListener('mousemove', () => {
    panelHover = true;
    panelInteractedAt = Date.now();
    if (!document.hidden && (panelConnErr || Date.now() - lastPollAt >= PANEL_ACTIVE_MS)) {
      poll();
    }
  }, { passive: true });
  document.addEventListener('mouseleave', () => {
    panelHover = false;
  });
  document.addEventListener('pointerdown', () => wakePanelPoll(false));
  document.addEventListener('keydown', () => wakePanelPoll(false));
  window.addEventListener('focus', () => wakePanelPoll(false));
  document.addEventListener('visibilitychange', () => {
    if (document.hidden) {
      clearTimeout(pollTimer);
      pollTimer = 0;
    } else {
      wakePanelPoll(true);
    }
  });

  poll();
  refreshUpdateStatus();
  // Preload full history once in background so Overview gets weekly quota forecasts immediately
  // and Usage's standalone heatmap is ready without blocking initial paint.
  loadHeatmapData(true);
  setInterval(() => {
    if (!document.hidden) refreshUpdateStatus();
  }, 60000);
  setInterval(() => {
    if (!document.hidden && (isPanelRunning() || isPanelAttended())) {
      if (activeTab === 'usage' && !usageDayDate) {
        loadUsage(true);
        if (usageSpan !== 'all') loadHeatmapData(true);
      } else if (activeTab === 'overview') {
        loadHeatmapData(true);
      }
    }
  }, 30000);
})();
