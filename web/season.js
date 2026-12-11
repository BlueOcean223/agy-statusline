// Seasonal & holiday composer atmosphere overlay, injected on demand by `agy-statusline sidecar`
// over CDP and reused by the side panel's Theme tab for live animated previews.
// Pure rendering (zero network / data logic); re-injecting replaces any previous instance cleanly.
(function () {
  'use strict';
  if (window.__agySeason) { try { window.__agySeason.destroy(); } catch (e) {} }

  const LAYER = 'agy-season-layer';
  const STYLE_ID = 'agy-season-style';
  const HOST_ATTR = 'data-agy-season-rel';
  const HIDDEN_ATTR = 'data-agy-season-hidden';
  const INPUT = '[data-testid="agent-input-box"]';
  const FLOATING_COMPOSER = '[data-testid="aux-pane-floating-composer"]';
  const STOP_ANCESTOR = '[data-testid="conversation-view"], [data-testid="subagent-tab-conversation"], [data-testid="side-question-tab-conversation"], main';
  const HIDE_NATIVE_RE = /^(hide snow|隐藏雪花|hide seasonal touches|隐藏节日装饰|seasonal touches|节日装饰)$/i;
  const NATIVE_HINT_RE = /\b(snow|frost|seasonal|snowfall|snowdrift|winter|holiday|icicle|flake)\b|snowfall|snowdrift|seasonal[-_]?touch|frost[-_]?overlay/i;

  // Exact Gregorian dates (2025–2040): [month, day]
  const CNY_DATES = {
    2025: [1, 29], 2026: [2, 17], 2027: [2, 6],  2028: [1, 26], 2029: [2, 13],
    2030: [2, 3],  2031: [1, 23], 2032: [2, 11], 2033: [1, 31], 2034: [2, 19],
    2035: [2, 8],  2036: [1, 28], 2037: [2, 15], 2038: [2, 4],  2039: [1, 24],
    2040: [2, 12],
  };
  const DRAGON_BOAT_DATES = {
    2025: [5, 31], 2026: [6, 19], 2027: [6, 9],  2028: [5, 28], 2029: [6, 16],
    2030: [6, 5],  2031: [6, 24], 2032: [6, 12], 2033: [6, 1],  2034: [6, 20],
    2035: [6, 10], 2036: [5, 30], 2037: [6, 18], 2038: [6, 7],  2039: [5, 27],
    2040: [6, 14],
  };
  const MID_AUTUMN_DATES = {
    2025: [10, 6], 2026: [9, 25], 2027: [9, 15], 2028: [10, 3], 2029: [9, 22],
    2030: [9, 12], 2031: [10, 1], 2032: [9, 19], 2033: [9, 8],  2034: [9, 27],
    2035: [9, 16], 2036: [10, 4], 2037: [9, 24], 2038: [9, 13], 2039: [10, 2],
    2040: [9, 21],
  };

  const THEMES = [
    // Meta
    {
      id: 'off', category: 'meta', name: '关闭', nameEn: 'Off',
      tag: '保持原生界面', tagEn: 'Keep native UI',
      dotsLight: ['#cbd5e1', '#94a3b8', '#e2e8f0'],
      dotsDark: ['#475569', '#64748b', '#334155'],
    },
    {
      id: 'auto', category: 'meta', name: '自动随历', nameEn: 'Auto Calendar',
      tag: '按季节与节日切换', tagEn: 'Follows seasons & holidays',
      dotsLight: ['#f29cb8', '#65a30d', '#d97706', '#60a5fa'],
      dotsDark: ['#f9b8d0', '#bef264', '#fb923c', '#bae6fd'],
    },
    // Seasons (6)
    {
      id: 'spring', category: 'season', name: '春 · 落樱', nameEn: 'Spring Sakura',
      tag: '樱瓣细枝', tagEn: 'Sakura & twig',
      dotsLight: ['#f29cb8', '#e87ea1', '#fbcfe8', '#fda4af'],
      dotsDark: ['#f9b8d0', '#f48fb1', '#ffd6e5', '#fecdd3'],
    },
    {
      id: 'spring-rain', category: 'season', name: '春 · 细雨', nameEn: 'Spring Rain',
      tag: '斜雨微涟', tagEn: 'Rain & ripples',
      dotsLight: ['#38bdf8', '#0284c7', '#67e8f9', '#64748b'],
      dotsDark: ['#7dd3fc', '#38bdf8', '#a5f3fc', '#94a3b8'],
    },
    {
      id: 'summer', category: 'season', name: '夏 · 萤火', nameEn: 'Summer Fireflies',
      tag: '仲夏萤竹', tagEn: 'Fireflies & bamboo',
      dotsLight: ['#65a30d', '#ca8a04', '#0d9488', '#eab308'],
      dotsDark: ['#bef264', '#fde047', '#34d399', '#fef08a'],
    },
    {
      id: 'autumn', category: 'season', name: '秋 · 枫叶', nameEn: 'Autumn Maple',
      tag: '枫杏摇曳', tagEn: 'Maple & ginkgo',
      dotsLight: ['#c2410c', '#d97706', '#b91c1c', '#ca8a04'],
      dotsDark: ['#fb923c', '#f59e0b', '#f87171', '#fbbf24'],
    },
    {
      id: 'winter', category: 'season', name: '冬 · 初雪', nameEn: 'Winter Frost',
      tag: '飘雪冰封', tagEn: 'Snow & frost ferns',
      dotsLight: ['#60a5fa', '#93c5fd', '#38bdf8', '#cbd5e1'],
      dotsDark: ['#ffffff', '#e0f2fe', '#bae6fd', '#93c5fd'],
    },
    {
      id: 'aurora', category: 'season', name: '冬夜 · 极光', nameEn: 'Aurora Night',
      tag: '极光星尘', tagEn: 'Aurora & stardust',
      dotsLight: ['#0d9488', '#6366f1', '#0891b2', '#8b5cf6'],
      dotsDark: ['#2dd4bf', '#818cf8', '#34d399', '#c084fc'],
    },
    // Holidays (6)
    {
      id: 'spring-festival', category: 'holiday', name: '春节 · 瑞彩', nameEn: 'Lunar New Year',
      tag: '红梅灯笼', tagEn: 'Lanterns & plum',
      dotsLight: ['#dc2626', '#d97706', '#b91c1c', '#eab308'],
      dotsDark: ['#ef4444', '#fbbf24', '#fde68a', '#f87171'],
    },
    {
      id: 'dragon-boat', category: 'holiday', name: '端午 · 青粽', nameEn: 'Dragon Boat',
      tag: '艾叶碧波', tagEn: 'Bamboo & ripples',
      dotsLight: ['#15803d', '#0d9488', '#ca8a04', '#dc2626'],
      dotsDark: ['#4ade80', '#2dd4bf', '#fbbf24', '#f87171'],
    },
    {
      id: 'mid-autumn', category: 'holiday', name: '中秋 · 桂月', nameEn: 'Mid-Autumn',
      tag: '金桂天灯', tagEn: 'Moon & sky lanterns',
      dotsLight: ['#d97706', '#b45309', '#eab308', '#4f46e5'],
      dotsDark: ['#fde68a', '#fbbf24', '#fb923c', '#818cf8'],
    },
    {
      id: 'halloween', category: 'holiday', name: '万圣节 · 幽夜', nameEn: 'Halloween',
      tag: '夜蝠蛛网', tagEn: 'Bats & cobwebs',
      dotsLight: ['#7e22ce', '#ea580c', '#4338ca', '#c2410c'],
      dotsDark: ['#c084fc', '#fb923c', '#a855f7', '#fde68a'],
    },
    {
      id: 'christmas', category: 'holiday', name: '圣诞 · 暖冬', nameEn: 'Christmas',
      tag: '松枝彩灯', tagEn: 'Holly & fairy lights',
      dotsLight: ['#15803d', '#dc2626', '#d97706', '#60a5fa'],
      dotsDark: ['#4ade80', '#f87171', '#fde047', '#e0f2fe'],
    },
    {
      id: 'new-year', category: 'holiday', name: '元旦 · 烟火', nameEn: 'New Year',
      tag: '香槟星火', tagEn: 'Champagne fireworks',
      dotsLight: ['#b45309', '#d97706', '#6366f1', '#e11d48'],
      dotsDark: ['#fde68a', '#fbbf24', '#a5b4fc', '#fda4af'],
    },
  ];

  const VALID_THEMES = new Set(THEMES.map((t) => t.id));
  const VALID_NATIVE = new Set(['auto', 'hide', 'keep']);
  const INTENSITY = {
    subtle: { count: 0.56, alpha: 0.72, rim: 0.68 },
    normal: { count: 1.0, alpha: 1.0, rim: 1.0 },
    vivid: { count: 1.48, alpha: 1.2, rim: 1.22 },
  };

  const clamp = (v, lo, hi) => (v < lo ? lo : v > hi ? hi : v);
  const rand = (lo, hi) => lo + Math.random() * (hi - lo);
  const smoothstep = (e0, e1, x) => {
    const t = clamp((x - e0) / (e1 - e0 || 1), 0, 1);
    return t * t * (3 - 2 * t);
  };
  const easeOutCubic = (x) => 1 - Math.pow(1 - clamp(x, 0, 1), 3);
  const breeze = (t) => Math.sin(t * 0.42) * 0.65 + Math.sin(t * 1.07) * 0.35;

  function withinLunar(y, m, day, table, beforeDays, afterDays) {
    const entry = table[y];
    if (!entry) return false;
    const todayUtc = Date.UTC(y, m - 1, day);
    const targetUtc = Date.UTC(y, entry[0] - 1, entry[1]);
    const diff = Math.round((todayUtc - targetUtc) / 86400e3);
    return diff >= -beforeDays && diff <= afterDays;
  }

  function resolveTheme(id, now) {
    if (!VALID_THEMES.has(id)) return 'off';
    if (id !== 'auto') return id;
    const d = now instanceof Date ? now : new Date();
    const y = d.getFullYear(), m = d.getMonth() + 1, day = d.getDate();

    // 1. Holidays take precedence inside their festive windows.
    if ((m === 12 && day === 31) || (m === 1 && day <= 3)) return 'new-year';
    if (withinLunar(y, m, day, CNY_DATES, 7, 14)) return 'spring-festival';
    if (withinLunar(y, m, day, DRAGON_BOAT_DATES, 3, 2)) return 'dragon-boat';
    if (withinLunar(y, m, day, MID_AUTUMN_DATES, 3, 2)) return 'mid-autumn';
    if ((m === 10 && day >= 25) || (m === 11 && day <= 2)) return 'halloween';
    if (m === 12 && day >= 18 && day <= 26) return 'christmas';

    // 2. Seasonal progression.
    if (m === 3 || (m === 4 && day <= 25)) return 'spring';
    if ((m === 4 && day > 25) || m === 5) return 'spring-rain';
    if (m >= 6 && m <= 8) return 'summer';
    if (m >= 9 && m <= 11) return 'autumn';
    return 'winter';
  }

  function normCfg(raw) {
    const c = raw || {};
    const theme = VALID_THEMES.has(c.theme) ? c.theme : 'off';
    const intensity = INTENSITY[c.intensity] ? c.intensity : 'normal';
    const rawNative = c.native_effects != null ? c.native_effects : c.native_snow;
    const native_effects = VALID_NATIVE.has(rawNative) ? rawNative : 'auto';
    const particles = c.particles !== false;
    const rim = c.rim !== false;
    const idle_corners = c.idle_corners !== false;
    const pause_unfocused = !!c.pause_unfocused;
    return { theme, intensity, native_effects, particles, rim, idle_corners, pause_unfocused };
  }

  function wantsHideNative(c) {
    return !!c && (c.native_effects === 'hide' || (c.native_effects === 'auto' && c.theme !== 'off'));
  }

  function wantsActive(c) {
    return !!c && (c.theme !== 'off' || c.native_effects === 'hide');
  }

  function detectDark() {
    if (!document.body) return matchMedia('(prefers-color-scheme: dark)').matches;
    const c = getComputedStyle(document.body).backgroundColor.match(/\d+(\.\d+)?/g);
    if (!c || (c.length === 4 && Number(c[3]) === 0)) return matchMedia('(prefers-color-scheme: dark)').matches;
    const [r, g, b] = c.map(Number);
    return 0.2126 * r + 0.7152 * g + 0.0722 * b < 128;
  }

  function roundedRectPath(ctx, x, y, w, h, r) {
    const cr = Math.max(0, Math.min(r, w * 0.5, h * 0.5));
    ctx.beginPath();
    ctx.moveTo(x + cr, y);
    ctx.lineTo(x + w - cr, y);
    ctx.quadraticCurveTo(x + w, y, x + w, y + cr);
    ctx.lineTo(x + w, y + h - cr);
    ctx.quadraticCurveTo(x + w, y + h, x + w - cr, y + h);
    ctx.lineTo(x + cr, y + h);
    ctx.quadraticCurveTo(x, y + h, x, y + h - cr);
    ctx.lineTo(x, y + cr);
    ctx.quadraticCurveTo(x, y, x + cr, y);
    ctx.closePath();
  }

  // Deterministic pseudo-random helper for frost speckles & static twigs (never jitters across frames).
  function hash01(n) {
    const x = Math.sin(n * 127.1 + 311.7) * 43758.5453;
    return x - Math.floor(x);
  }

  // ---------------------------------------------------------------- particle factories & simulation
  const BASE_COUNT = {
    spring: 22,
    'spring-rain': 28,
    summer: 20,
    autumn: 18,
    winter: 34,
    aurora: 22,
    'spring-festival': 26,
    'dragon-boat': 20,
    'mid-autumn': 22,
    halloween: 22,
    christmas: 28,
    'new-year': 20,
  };

  function makeParticle(theme, w, h, by, initial) {
    const z = rand(0.4, 1.0); // Depth plane: far=0.4 (smaller/softer/slower), near=1.0 (crisp)
    const fallH = Math.min(h, by + 34);
    if (theme === 'spring') {
      const pollen = Math.random() < 0.24;
      return {
        kind: pollen ? 'pollen' : 'petal',
        z,
        x: rand(-10, w + 10),
        y: initial ? rand(0, fallH) : rand(-14, 2),
        vx: (pollen ? rand(4, 11) : rand(8, 20)) * (0.65 + 0.35 * z),
        vy: (pollen ? rand(6, 12) : rand(10, 21)) * (0.6 + 0.4 * z),
        size: (pollen ? rand(1.2, 2.2) : rand(3.2, 5.6)) * (0.65 + 0.35 * z),
        rot: rand(0, Math.PI * 2),
        vrot: rand(-1.3, 1.3),
        tumble: rand(0, Math.PI * 2),
        vtumble: rand(1.1, 2.2),
        sway: rand(0, Math.PI * 2),
        swayFreq: rand(0.9, 1.7),
        alpha: (pollen ? rand(0.35, 0.68) : rand(0.5, 0.88)) * (0.55 + 0.45 * z),
        ci: Math.floor(Math.random() * 4),
      };
    }
    if (theme === 'spring-rain') {
      return {
        kind: 'rain',
        z,
        x: rand(-16, w + 16),
        y: initial ? rand(0, by) : rand(-24, -4),
        vx: rand(16, 26) * (0.7 + 0.3 * z),
        vy: rand(135, 205) * (0.65 + 0.35 * z),
        len: rand(10, 18) * (0.65 + 0.35 * z),
        alpha: rand(0.32, 0.68) * (0.55 + 0.45 * z),
        ci: Math.floor(Math.random() * 3),
      };
    }
    if (theme === 'summer') {
      return {
        kind: 'firefly',
        z,
        x: rand(10, Math.max(20, w - 10)),
        y: initial ? rand(8, Math.max(18, by + 16)) : rand(by - 4, by + 16),
        vx: rand(-8, 8),
        vy: rand(-10, -3.5) * (0.65 + 0.35 * z),
        size: rand(1.3, 2.3) * (0.7 + 0.3 * z),
        phase: rand(0, Math.PI * 2),
        pulseFreq: rand(1.1, 2.4),
        wanderA: rand(0, Math.PI * 2),
        wanderFreq: rand(0.5, 1.2),
        alpha: rand(0.58, 0.96) * (0.6 + 0.4 * z),
        ci: Math.floor(Math.random() * 4),
      };
    }
    if (theme === 'autumn') {
      const ginkgo = Math.random() < 0.45;
      return {
        kind: ginkgo ? 'ginkgo' : 'maple',
        z,
        x: rand(-8, w + 8),
        y: initial ? rand(0, fallH) : rand(-16, 2),
        vx: rand(2, 10) * (0.65 + 0.35 * z),
        vy: rand(10, 19) * (0.6 + 0.4 * z),
        size: (ginkgo ? rand(4.0, 6.2) : rand(4.4, 6.8)) * (0.68 + 0.32 * z),
        sway: rand(0, Math.PI * 2),
        swayFreq: rand(1.1, 2.0),
        swayAmp: rand(12, 24),
        tumble: rand(0, Math.PI * 2),
        vtumble: rand(0.9, 1.9),
        alpha: rand(0.55, 0.9) * (0.55 + 0.45 * z),
        ci: Math.floor(Math.random() * 5),
      };
    }
    if (theme === 'winter') {
      const crystal = Math.random() < 0.22;
      return {
        kind: crystal ? 'crystal' : 'flake',
        z,
        x: rand(-8, w + 8),
        y: initial ? rand(0, fallH) : rand(-10, 2),
        vx: rand(-4, 7) * (0.65 + 0.35 * z),
        vy: (crystal ? rand(9, 16) : rand(10, 24)) * (0.55 + 0.45 * z),
        size: (crystal ? rand(3.0, 4.8) : rand(1.0, 2.3)) * (0.6 + 0.4 * z),
        rot: rand(0, Math.PI * 2),
        vrot: rand(-0.85, 0.85),
        sway: rand(0, Math.PI * 2),
        swayFreq: rand(0.7, 1.4),
        alpha: (crystal ? rand(0.5, 0.86) : rand(0.35, 0.82)) * (0.55 + 0.45 * z),
        ci: Math.floor(Math.random() * 3),
      };
    }
    if (theme === 'aurora') {
      const meteor = !initial && Math.random() < 0.08;
      if (meteor) {
        return {
          kind: 'meteor',
          z: 1,
          x: rand(w * 0.15, w * 0.85),
          y: rand(4, Math.max(12, by * 0.45)),
          vx: rand(95, 150),
          vy: rand(22, 42),
          len: rand(18, 32),
          life: 0,
          maxLife: rand(0.45, 0.75),
          alpha: 0.9,
          ci: 0,
        };
      }
      return {
        kind: 'stardust',
        z,
        x: rand(6, Math.max(16, w - 6)),
        y: rand(4, Math.max(14, by - 4)),
        vx: rand(-3, 5) * z,
        vy: rand(-2.5, 2.5) * z,
        size: rand(1.0, 2.4) * (0.65 + 0.35 * z),
        phase: rand(0, Math.PI * 2),
        pulseFreq: rand(1.3, 3.0),
        alpha: rand(0.35, 0.88) * (0.55 + 0.45 * z),
        ci: Math.floor(Math.random() * 4),
      };
    }
    if (theme === 'spring-festival') {
      const r = Math.random();
      if (r < 0.54) {
        return {
          kind: 'foil', z,
          x: rand(-8, w + 8), y: initial ? rand(0, fallH) : rand(-10, 2),
          vx: rand(-5, 9) * z, vy: rand(10, 19) * (0.65 + 0.35 * z),
          size: rand(2.4, 4.2) * (0.68 + 0.32 * z),
          rot: rand(0, Math.PI * 2), vrot: rand(-1.3, 1.3),
          tumble: rand(0, Math.PI * 2), vtumble: rand(2.4, 4.2),
          sway: rand(0, Math.PI * 2), swayFreq: rand(0.9, 1.6),
          alpha: rand(0.58, 0.92) * (0.6 + 0.4 * z), ci: Math.floor(Math.random() * 3),
        };
      }
      if (r < 0.78) {
        return {
          kind: 'plum', z,
          x: rand(-8, w + 8), y: initial ? rand(0, fallH) : rand(-12, 2),
          vx: rand(5, 14) * z, vy: rand(9, 17) * (0.65 + 0.35 * z),
          size: rand(3.0, 4.6) * (0.7 + 0.3 * z),
          rot: rand(0, Math.PI * 2), vrot: rand(-1.1, 1.1),
          tumble: rand(0, Math.PI * 2), vtumble: rand(1.0, 2.0),
          sway: rand(0, Math.PI * 2), swayFreq: rand(1.0, 1.8),
          alpha: rand(0.52, 0.84) * (0.6 + 0.4 * z), ci: Math.floor(Math.random() * 2),
        };
      }
      return {
        kind: 'spark', z,
        x: rand(10, Math.max(18, w - 10)), y: initial ? rand(6, Math.max(16, by + 10)) : rand(by - 2, by + 10),
        vx: rand(-5, 5), vy: rand(-12, -5.5),
        size: rand(2.0, 3.5), phase: rand(0, Math.PI * 2), pulseFreq: rand(2.2, 4.2),
        alpha: rand(0.52, 0.9), ci: Math.floor(Math.random() * 2),
      };
    }
    if (theme === 'dragon-boat') {
      const leaf = Math.random() < 0.65;
      return {
        kind: leaf ? 'bamboo' : 'silk',
        z,
        x: rand(-10, w + 10),
        y: initial ? rand(0, fallH) : rand(-12, 2),
        vx: (leaf ? rand(6, 16) : rand(-4, 8)) * (0.65 + 0.35 * z),
        vy: (leaf ? rand(10, 18) : rand(8, 15)) * (0.6 + 0.4 * z),
        size: (leaf ? rand(5.2, 8.0) : rand(1.5, 2.6)) * (0.68 + 0.32 * z),
        rot: rand(-0.6, 0.6),
        sway: rand(0, Math.PI * 2),
        swayFreq: rand(1.0, 1.8),
        tumble: rand(0, Math.PI * 2),
        vtumble: rand(1.2, 2.2),
        alpha: rand(0.52, 0.88) * (0.55 + 0.45 * z),
        ci: Math.floor(Math.random() * 4),
      };
    }
    if (theme === 'mid-autumn') {
      const lantern = Math.random() < 0.24;
      if (lantern) {
        return {
          kind: 'skylantern',
          z,
          x: rand(18, Math.max(26, w - 18)),
          y: initial ? rand(12, Math.max(20, by - 2)) : rand(by - 2, by + 10),
          vx: rand(-3.5, 4.5),
          vy: rand(-9.5, -5.5) * (0.7 + 0.3 * z),
          size: rand(3.8, 5.8) * (0.65 + 0.35 * z),
          phase: rand(0, Math.PI * 2),
          sway: rand(0, Math.PI * 2),
          alpha: rand(0.65, 0.95) * (0.6 + 0.4 * z),
          ci: 0,
        };
      }
      return {
        kind: 'osmanthus',
        z,
        x: rand(-8, w + 8),
        y: initial ? rand(0, fallH) : rand(-10, 2),
        vx: rand(4, 12) * z,
        vy: rand(8, 16) * (0.65 + 0.35 * z),
        size: rand(2.2, 3.6) * (0.7 + 0.3 * z),
        rot: rand(0, Math.PI * 2),
        vrot: rand(-1.5, 1.5),
        sway: rand(0, Math.PI * 2),
        swayFreq: rand(1.0, 1.9),
        alpha: rand(0.55, 0.9) * (0.6 + 0.4 * z),
        ci: Math.floor(Math.random() * 3),
      };
    }
    if (theme === 'halloween') {
      const r = Math.random();
      if (r < 0.28) {
        const dir = Math.random() < 0.5 ? 1 : -1;
        return {
          kind: 'bat', z,
          x: initial ? rand(10, Math.max(20, w - 10)) : (dir > 0 ? -14 : w + 14),
          y: rand(10, Math.max(18, by - 10)),
          vx: dir * rand(18, 32) * (0.7 + 0.3 * z), vy: rand(-2, 2),
          size: rand(4.2, 6.4) * (0.7 + 0.3 * z),
          phase: rand(0, Math.PI * 2), flapFreq: rand(7.5, 11.2), sway: rand(0, Math.PI * 2),
          alpha: rand(0.55, 0.86) * (0.6 + 0.4 * z), ci: 0,
        };
      }
      if (r < 0.42) {
        return {
          kind: 'wisp', z,
          x: rand(14, Math.max(20, w - 14)),
          y: initial ? rand(10, Math.max(18, by + 8)) : rand(by - 4, by + 12),
          vx: rand(-6, 6), vy: rand(-8.5, -4),
          size: rand(3.2, 4.6), phase: rand(0, Math.PI * 2),
          alpha: rand(0.36, 0.64), ci: 0,
        };
      }
      return {
        kind: 'ember', z,
        x: rand(8, Math.max(16, w - 8)),
        y: initial ? rand(6, Math.max(18, by + 12)) : rand(by - 2, by + 10),
        vx: rand(-5, 5), vy: rand(-14, -6.5),
        size: rand(1.3, 2.5), phase: rand(0, Math.PI * 2), pulseFreq: rand(2.2, 4.2),
        alpha: rand(0.52, 0.88), ci: Math.floor(Math.random() * 3),
      };
    }
    if (theme === 'christmas') {
      const r = Math.random();
      if (r < 0.25) {
        return {
          kind: 'xmasstar', z,
          x: rand(10, Math.max(18, w - 10)),
          y: initial ? rand(6, Math.max(18, by + 8)) : rand(-8, 4),
          vx: rand(-4, 6) * z, vy: rand(7, 14) * (0.65 + 0.35 * z),
          size: rand(2.4, 4.0) * (0.7 + 0.3 * z),
          phase: rand(0, Math.PI * 2), pulseFreq: rand(2.0, 3.8),
          sway: rand(0, Math.PI * 2), swayFreq: rand(0.8, 1.4),
          alpha: rand(0.55, 0.92) * (0.6 + 0.4 * z), ci: Math.floor(Math.random() * 3),
        };
      }
      const crystal = r < 0.42;
      return {
        kind: crystal ? 'crystal' : 'flake', z,
        x: rand(-8, w + 8), y: initial ? rand(0, fallH) : rand(-10, 2),
        vx: rand(-4, 7) * z, vy: (crystal ? rand(9, 15) : rand(10, 22)) * (0.6 + 0.4 * z),
        size: (crystal ? rand(3.0, 4.6) : rand(1.1, 2.4)) * (0.65 + 0.35 * z),
        rot: rand(0, Math.PI * 2), vrot: rand(-0.8, 0.8),
        sway: rand(0, Math.PI * 2), swayFreq: rand(0.7, 1.4),
        alpha: rand(0.42, 0.84) * (0.55 + 0.45 * z), ci: Math.floor(Math.random() * 3),
      };
    }
    // new-year: drifting champagne confetti & sparkling dust
    return {
      kind: Math.random() < 0.65 ? 'confetti' : 'spark',
      z,
      x: rand(-8, w + 8),
      y: initial ? rand(0, fallH) : rand(-10, 2),
      vx: rand(-7, 9) * z,
      vy: rand(9, 18) * (0.65 + 0.35 * z),
      size: rand(2.2, 4.0) * (0.7 + 0.3 * z),
      rot: rand(0, Math.PI * 2),
      vrot: rand(-1.8, 1.8),
      tumble: rand(0, Math.PI * 2),
      vtumble: rand(2.6, 4.8),
      sway: rand(0, Math.PI * 2),
      swayFreq: rand(0.9, 1.7),
      phase: rand(0, Math.PI * 2),
      pulseFreq: rand(2.4, 4.4),
      alpha: rand(0.55, 0.92) * (0.6 + 0.4 * z),
      ci: Math.floor(Math.random() * 4),
    };
  }

  function stepParticle(p, dt, t, theme, w, h, by, ripples) {
    const gust = breeze(t) * 8;
    const fallEnd = Math.min(h, by + 34);

    if (p.kind === 'rain') {
      p.x += (p.vx + gust * 0.4) * dt;
      p.y += p.vy * dt;
      if (p.y >= by + 1) {
        if (ripples && ripples.length < 18 && p.x > 12 && p.x < w - 12 && Math.random() < 0.55) {
          ripples.push({ x: p.x, y: by + 0.5, age: 0, maxAge: rand(0.45, 0.78), maxR: rand(5.5, 11.5) });
        }
        Object.assign(p, makeParticle(theme, w, h, by, false));
      }
      return;
    }
    if (p.kind === 'meteor') {
      p.life += dt;
      p.x += p.vx * dt;
      p.y += p.vy * dt;
      if (p.life >= p.maxLife || p.x > w + 30 || p.y > by) {
        Object.assign(p, makeParticle(theme, w, h, by, false));
      }
      return;
    }
    if (p.kind === 'stardust') {
      p.x += (p.vx + gust * 0.12) * dt;
      p.y += p.vy * dt;
      if (p.x < 2) p.x = w - 4;
      else if (p.x > w - 2) p.x = 4;
      if (p.y < 3) p.y = Math.max(8, by - 6);
      else if (p.y > by - 3) p.y = 4;
      if (Math.random() < 0.0018) {
        Object.assign(p, makeParticle(theme, w, h, by, false));
      }
      return;
    }
    if (p.kind === 'firefly') {
      const wx = Math.sin(t * p.wanderFreq + p.wanderA) * 12;
      const wy = Math.cos(t * p.wanderFreq * 0.73 + p.phase) * 4.5;
      p.x += (p.vx + wx + gust * 0.25) * dt;
      p.y += (p.vy + wy) * dt;
      if (p.y < -6 || p.x < -14 || p.x > w + 14) {
        Object.assign(p, makeParticle(theme, w, h, by, false));
      }
      return;
    }
    if (p.kind === 'skylantern') {
      p.x += (p.vx + Math.sin(t * 0.8 + p.sway) * 4 + gust * 0.25) * dt;
      p.y += p.vy * dt;
      if (p.y < -14 || p.x < -16 || p.x > w + 16) {
        Object.assign(p, makeParticle(theme, w, h, by, false));
      }
      return;
    }
    if (p.kind === 'bat') {
      p.x += p.vx * dt;
      p.y += Math.sin(t * 2.5 + p.sway) * 10 * dt;
      p.y = clamp(p.y, 7, Math.max(12, by - 7));
      if ((p.vx > 0 && p.x > w + 18) || (p.vx < 0 && p.x < -18)) {
        Object.assign(p, makeParticle(theme, w, h, by, false));
      }
      return;
    }
    if (p.kind === 'ember' || p.kind === 'wisp' || (p.kind === 'spark' && theme !== 'new-year')) {
      p.x += (p.vx + Math.sin(t * 1.5 + p.phase) * 6 + gust * 0.25) * dt;
      p.y += p.vy * dt;
      if (p.y < -8 || p.x < -12 || p.x > w + 12) {
        Object.assign(p, makeParticle(theme, w, h, by, false));
      }
      return;
    }
    if (p.kind === 'maple' || p.kind === 'ginkgo' || p.kind === 'bamboo') {
      p.sway += p.swayFreq * dt;
      p.tumble += p.vtumble * dt;
      p.x += (p.vx + Math.cos(p.sway) * (p.swayAmp || 16) + gust * 0.5) * dt;
      p.y += p.vy * dt;
      if (p.y > fallEnd + 10 || p.x > w + 24 || p.x < -24) {
        Object.assign(p, makeParticle(theme, w, h, by, false));
      }
      return;
    }
    // General falling particles
    p.sway += (p.swayFreq || 1) * dt;
    if (p.vrot) p.rot += p.vrot * dt;
    if (p.vtumble) p.tumble += p.vtumble * dt;
    p.x += (p.vx + Math.sin(p.sway) * 6.5 + gust * 0.55) * dt;
    p.y += p.vy * dt;
    if (p.y > fallEnd + 8 || p.x > w + 20 || p.x < -20) {
      Object.assign(p, makeParticle(theme, w, h, by, false));
    }
  }

  // ---------------------------------------------------------------- bespoke vector shapes
  function drawSakuraPetal(ctx, s, fill, blush) {
    ctx.beginPath();
    ctx.moveTo(0, s);
    ctx.bezierCurveTo(-s * 0.92, s * 0.35, -s * 0.78, -s * 0.75, -s * 0.16, -s * 0.92);
    ctx.lineTo(0, -s * 0.56);
    ctx.lineTo(s * 0.16, -s * 0.92);
    ctx.bezierCurveTo(s * 0.78, -s * 0.75, s * 0.92, s * 0.35, 0, s);
    ctx.closePath();
    ctx.fillStyle = fill;
    ctx.fill();
    if (blush) {
      ctx.beginPath();
      ctx.ellipse(0, s * 0.18, s * 0.24, s * 0.42, 0, 0, Math.PI * 2);
      ctx.fillStyle = blush;
      ctx.fill();
    }
  }

  function drawMapleLeaf(ctx, s, fill) {
    ctx.beginPath();
    ctx.moveTo(0, -s);
    ctx.lineTo(s * 0.16, -s * 0.56);
    ctx.lineTo(s * 0.34, -s * 0.64);
    ctx.lineTo(s * 0.3, -s * 0.28);
    ctx.lineTo(s * 0.92, -s * 0.38);
    ctx.lineTo(s * 0.62, -s * 0.04);
    ctx.lineTo(s * 0.84, s * 0.14);
    ctx.lineTo(s * 0.38, s * 0.22);
    ctx.lineTo(s * 0.52, s * 0.44);
    ctx.lineTo(s * 0.14, s * 0.36);
    ctx.lineTo(0, s * 0.54);
    ctx.lineTo(-s * 0.14, s * 0.36);
    ctx.lineTo(-s * 0.52, s * 0.44);
    ctx.lineTo(-s * 0.38, s * 0.22);
    ctx.lineTo(-s * 0.84, s * 0.14);
    ctx.lineTo(-s * 0.62, -s * 0.04);
    ctx.lineTo(-s * 0.92, -s * 0.38);
    ctx.lineTo(-s * 0.3, -s * 0.28);
    ctx.lineTo(-s * 0.34, -s * 0.64);
    ctx.lineTo(-s * 0.16, -s * 0.56);
    ctx.closePath();
    ctx.fillStyle = fill;
    ctx.fill();
    ctx.beginPath();
    ctx.moveTo(0, s * 0.48);
    ctx.lineTo(0, s * 0.98);
    ctx.strokeStyle = fill;
    ctx.lineWidth = Math.max(0.75, s * 0.13);
    ctx.lineCap = 'round';
    ctx.stroke();
  }

  function drawGinkgoLeaf(ctx, s, fill) {
    ctx.beginPath();
    ctx.moveTo(0, s * 0.55);
    ctx.quadraticCurveTo(-s * 0.95, s * 0.05, -s * 0.65, -s * 0.78);
    ctx.quadraticCurveTo(-s * 0.25, -s * 1.0, -s * 0.04, -s * 0.58);
    ctx.lineTo(s * 0.04, -s * 0.58);
    ctx.quadraticCurveTo(s * 0.25, -s * 1.0, s * 0.65, -s * 0.78);
    ctx.quadraticCurveTo(s * 0.95, s * 0.05, 0, s * 0.55);
    ctx.closePath();
    ctx.fillStyle = fill;
    ctx.fill();
    ctx.beginPath();
    ctx.moveTo(0, s * 0.5);
    ctx.lineTo(0, s * 0.98);
    ctx.strokeStyle = fill;
    ctx.lineWidth = Math.max(0.75, s * 0.13);
    ctx.lineCap = 'round';
    ctx.stroke();
  }

  function drawBambooLeaf(ctx, s, fill) {
    ctx.beginPath();
    ctx.moveTo(-s, 0);
    ctx.quadraticCurveTo(0, -s * 0.36, s, 0);
    ctx.quadraticCurveTo(0, s * 0.36, -s, 0);
    ctx.closePath();
    ctx.fillStyle = fill;
    ctx.fill();
    ctx.strokeStyle = 'rgba(255,255,255,0.22)';
    ctx.lineWidth = 0.6;
    ctx.beginPath();
    ctx.moveTo(-s * 0.82, 0);
    ctx.lineTo(s * 0.82, 0);
    ctx.stroke();
  }

  function drawOsmanthus(ctx, s, fill) {
    ctx.fillStyle = fill;
    for (let i = 0; i < 4; i++) {
      ctx.save();
      ctx.rotate((i * Math.PI) / 2);
      ctx.beginPath();
      ctx.ellipse(0, -s * 0.52, s * 0.34, s * 0.48, 0, 0, Math.PI * 2);
      ctx.fill();
      ctx.restore();
    }
  }

  function drawSnowCrystal(ctx, s, stroke) {
    ctx.strokeStyle = stroke;
    ctx.lineWidth = Math.max(0.75, s * 0.17);
    ctx.lineCap = 'round';
    for (let i = 0; i < 6; i++) {
      ctx.save();
      ctx.rotate((i * Math.PI) / 3);
      ctx.beginPath();
      ctx.moveTo(0, 0);
      ctx.lineTo(0, -s);
      ctx.moveTo(0, -s * 0.52);
      ctx.lineTo(s * 0.28, -s * 0.78);
      ctx.moveTo(0, -s * 0.52);
      ctx.lineTo(-s * 0.28, -s * 0.78);
      ctx.stroke();
      ctx.restore();
    }
  }

  function drawBat(ctx, s, flap, fill) {
    const wy = -s * 0.42 * flap;
    ctx.fillStyle = fill;
    ctx.beginPath();
    ctx.moveTo(0, -s * 0.15);
    ctx.quadraticCurveTo(s * 0.55, -s * 0.68 + wy, s * 1.15, wy * 0.7);
    ctx.quadraticCurveTo(s * 0.72, s * 0.22 + wy * 0.35, s * 0.42, s * 0.12);
    ctx.quadraticCurveTo(s * 0.22, s * 0.32, 0, s * 0.18);
    ctx.quadraticCurveTo(-s * 0.22, s * 0.32, -s * 0.42, s * 0.12);
    ctx.quadraticCurveTo(-s * 0.72, s * 0.22 + wy * 0.35, -s * 1.15, wy * 0.7);
    ctx.quadraticCurveTo(-s * 0.55, -s * 0.68 + wy, 0, -s * 0.15);
    ctx.closePath();
    ctx.fill();
  }

  function drawFourPointStar(ctx, s, fill) {
    ctx.beginPath();
    for (let i = 0; i < 8; i++) {
      const r = i % 2 === 0 ? s : s * 0.26;
      const a = (i * Math.PI) / 4;
      if (i === 0) ctx.moveTo(Math.cos(a) * r, Math.sin(a) * r);
      else ctx.lineTo(Math.cos(a) * r, Math.sin(a) * r);
    }
    ctx.closePath();
    ctx.fillStyle = fill;
    ctx.fill();
  }

  const COLORS = {
    spring: {
      light: ['#f29cb8', '#e87ea1', '#f7b7cd', '#f472b6'],
      dark: ['#f9b8d0', '#ffd6e5', '#f48fb1', '#fce7f3'],
    },
    'spring-rain': {
      light: ['#0369a1', '#0284c7', '#0ea5e9'],
      dark: ['#7dd3fc', '#bae6fd', '#38bdf8'],
    },
    summer: {
      light: ['#ca8a04', '#65a30d', '#0d9488', '#d97706'],
      dark: ['#d9f99d', '#fde047', '#bef264', '#fef08a'],
    },
    autumn: {
      light: ['#c2410c', '#d97706', '#b91c1c', '#ca8a04', '#ea580c'],
      dark: ['#fb923c', '#f59e0b', '#f87171', '#fbbf24', '#ea580c'],
    },
    winter: {
      light: ['#60a5fa', '#93c5fd', '#64748b'],
      dark: ['#ffffff', '#e0f2fe', '#bae6fd'],
    },
    aurora: {
      light: ['#0d9488', '#6366f1', '#0891b2', '#8b5cf6'],
      dark: ['#5eead4', '#a5b4fc', '#6ee7b7', '#d8b4fe'],
    },
    'spring-festival': {
      light: ['#b45309', '#d97706', '#ca8a04'],
      dark: ['#fde68a', '#fbbf24', '#f59e0b'],
    },
    'dragon-boat': {
      light: ['#15803d', '#16a34a', '#0d9488', '#ca8a04'],
      dark: ['#4ade80', '#34d399', '#2dd4bf', '#fde047'],
    },
    'mid-autumn': {
      light: ['#d97706', '#ca8a04', '#b45309'],
      dark: ['#fde68a', '#fbbf24', '#f59e0b'],
    },
    halloween: {
      light: ['#ea580c', '#7e22ce', '#d97706'],
      dark: ['#fb923c', '#c084fc', '#fde68a'],
    },
    christmas: {
      light: ['#60a5fa', '#dc2626', '#15803d'],
      dark: ['#ffffff', '#fde047', '#f87171'],
    },
    'new-year': {
      light: ['#b45309', '#d97706', '#6366f1', '#e11d48'],
      dark: ['#fde68a', '#fbbf24', '#c7d2fe', '#fda4af'],
    },
  };

  function drawParticle(ctx, p, t, theme, dark, alphaMul, w, h, by) {
    const topFade = smoothstep(0, 16, p.y);
    const botFade = 1 - smoothstep(by + 4, Math.min(h - 2, by + 30), p.y);
    const sideFade = smoothstep(0, 14, p.x) * (1 - smoothstep(w - 14, w, p.x));
    const a = clamp(p.alpha * alphaMul * topFade * botFade * sideFade, 0, 1);
    if (a <= 0.01) return;

    const pal = (COLORS[theme] && (dark ? COLORS[theme].dark : COLORS[theme].light)) || ['#ffffff'];
    const col = pal[p.ci % pal.length];

    ctx.save();
    ctx.globalAlpha = a;
    ctx.translate(p.x, p.y);

    if (p.kind === 'petal') {
      ctx.rotate(p.rot);
      ctx.scale(1, 0.36 + 0.64 * Math.abs(Math.cos(p.tumble)));
      drawSakuraPetal(ctx, p.size, col, dark ? 'rgba(255,255,255,0.22)' : 'rgba(225,29,72,0.16)');
    } else if (p.kind === 'pollen') {
      const g = ctx.createRadialGradient(0, 0, 0, 0, 0, p.size * 2.1);
      g.addColorStop(0, col);
      g.addColorStop(1, 'rgba(255,255,255,0)');
      ctx.fillStyle = g;
      ctx.beginPath();
      ctx.arc(0, 0, p.size * 2.1, 0, Math.PI * 2);
      ctx.fill();
    } else if (p.kind === 'rain') {
      const dx = (p.vx / (p.vy || 1)) * p.len;
      const lg = ctx.createLinearGradient(-dx, -p.len, 0, 0);
      lg.addColorStop(0, 'rgba(255,255,255,0)');
      lg.addColorStop(1, col);
      ctx.strokeStyle = lg;
      ctx.lineWidth = 0.85 * p.z + 0.35;
      ctx.lineCap = 'round';
      ctx.beginPath();
      ctx.moveTo(-dx, -p.len);
      ctx.lineTo(0, 0);
      ctx.stroke();
    } else if (p.kind === 'firefly') {
      const pulse = 0.22 + 0.78 * Math.pow(0.5 + 0.5 * Math.sin(t * p.pulseFreq + p.phase), 1.7);
      ctx.globalAlpha = clamp(a * pulse, 0, 1);
      const rHalo = p.size * (dark ? 3.2 : 2.3);
      const g = ctx.createRadialGradient(0, 0, 0, 0, 0, rHalo);
      g.addColorStop(0, dark ? '#ffffff' : col);
      g.addColorStop(0.28, col);
      g.addColorStop(1, 'rgba(255,255,255,0)');
      ctx.fillStyle = g;
      ctx.beginPath();
      ctx.arc(0, 0, rHalo, 0, Math.PI * 2);
      ctx.fill();
      ctx.fillStyle = dark ? '#fefce8' : '#ffffff';
      ctx.beginPath();
      ctx.arc(0, 0, p.size * 0.4, 0, Math.PI * 2);
      ctx.fill();
    } else if (p.kind === 'maple' || p.kind === 'ginkgo') {
      ctx.rotate(Math.sin(p.sway) * 0.56);
      ctx.scale(0.45 + 0.55 * Math.abs(Math.cos(p.tumble)), 1);
      if (p.kind === 'maple') drawMapleLeaf(ctx, p.size, col);
      else drawGinkgoLeaf(ctx, p.size, col);
    } else if (p.kind === 'bamboo') {
      ctx.rotate(p.rot + Math.sin(p.sway) * 0.45);
      ctx.scale(1, 0.42 + 0.58 * Math.abs(Math.cos(p.tumble)));
      drawBambooLeaf(ctx, p.size, col);
    } else if (p.kind === 'silk') {
      const silkCols = dark ? ['#4ade80', '#f87171', '#fde047', '#60a5fa'] : ['#15803d', '#dc2626', '#d97706', '#2563eb'];
      const sc = silkCols[p.ci % silkCols.length];
      ctx.fillStyle = sc;
      ctx.beginPath();
      ctx.arc(0, 0, p.size * 0.7, 0, Math.PI * 2);
      ctx.fill();
    } else if (p.kind === 'flake') {
      const r = p.size * 1.45;
      const g = ctx.createRadialGradient(0, 0, 0, 0, 0, r);
      g.addColorStop(0, dark ? '#ffffff' : col);
      g.addColorStop(0.55, col);
      g.addColorStop(1, 'rgba(255,255,255,0)');
      ctx.fillStyle = g;
      ctx.beginPath();
      ctx.arc(0, 0, r, 0, Math.PI * 2);
      ctx.fill();
    } else if (p.kind === 'crystal') {
      ctx.rotate(p.rot);
      drawSnowCrystal(ctx, p.size, col);
    } else if (p.kind === 'stardust') {
      const tw = 0.25 + 0.75 * Math.pow(0.5 + 0.5 * Math.sin(t * p.pulseFreq + p.phase), 2);
      ctx.globalAlpha = clamp(a * tw, 0, 1);
      drawFourPointStar(ctx, p.size * 1.4, col);
    } else if (p.kind === 'meteor') {
      const fade = Math.sin((p.life / p.maxLife) * Math.PI);
      ctx.globalAlpha = clamp(a * fade, 0, 1);
      const ang = Math.atan2(p.vy, p.vx);
      const tx = -Math.cos(ang) * p.len, ty = -Math.sin(ang) * p.len;
      const mg = ctx.createLinearGradient(tx, ty, 0, 0);
      mg.addColorStop(0, 'rgba(255,255,255,0)');
      mg.addColorStop(1, dark ? '#e0f2fe' : '#4f46e5');
      ctx.strokeStyle = mg;
      ctx.lineWidth = 1.4;
      ctx.lineCap = 'round';
      ctx.beginPath();
      ctx.moveTo(tx, ty);
      ctx.lineTo(0, 0);
      ctx.stroke();
    } else if (p.kind === 'skylantern') {
      const flick = 0.84 + 0.16 * Math.sin(t * 6.5 + p.phase);
      const s = p.size;
      const glow = ctx.createRadialGradient(0, 0, 0.5, 0, 0, s * 2.6);
      glow.addColorStop(0, dark ? `rgba(253,224,71,${0.55 * flick})` : `rgba(217,119,6,${0.28 * flick})`);
      glow.addColorStop(1, 'rgba(251,146,60,0)');
      ctx.fillStyle = glow;
      ctx.beginPath();
      ctx.arc(0, 0, s * 2.6, 0, Math.PI * 2);
      ctx.fill();
      ctx.fillStyle = dark ? '#fb923c' : '#d97706';
      ctx.beginPath();
      ctx.moveTo(-s * 0.55, -s * 0.72);
      ctx.quadraticCurveTo(0, -s * 0.95, s * 0.55, -s * 0.72);
      ctx.lineTo(s * 0.42, s * 0.55);
      ctx.lineTo(-s * 0.42, s * 0.55);
      ctx.closePath();
      ctx.fill();
      ctx.fillStyle = '#fef3c7';
      ctx.beginPath();
      ctx.arc(0, s * 0.25, s * 0.28 * flick, 0, Math.PI * 2);
      ctx.fill();
    } else if (p.kind === 'osmanthus') {
      ctx.rotate(p.rot);
      drawOsmanthus(ctx, p.size, col);
    } else if (p.kind === 'bat') {
      const flap = Math.sin(t * p.flapFreq + p.phase);
      if (p.vx < 0) ctx.scale(-1, 1);
      drawBat(ctx, p.size, flap, dark ? '#cbd5e1' : '#312e81');
    } else if (p.kind === 'wisp') {
      const bob = Math.sin(t * 2.2 + p.phase);
      const s = p.size;
      const g = ctx.createRadialGradient(0, 0, 0, 0, 0, s * 2.3);
      g.addColorStop(0, dark ? 'rgba(226,232,240,0.82)' : 'rgba(107,33,168,0.48)');
      g.addColorStop(1, 'rgba(168,85,247,0)');
      ctx.fillStyle = g;
      ctx.beginPath();
      ctx.arc(0, bob * 1.4, s * 2.3, 0, Math.PI * 2);
      ctx.fill();
      ctx.fillStyle = dark ? 'rgba(248,250,252,0.88)' : 'rgba(107,33,168,0.68)';
      ctx.beginPath();
      ctx.arc(0, -s * 0.12 + bob * 1.4, s * 0.6, Math.PI, 0);
      ctx.lineTo(s * 0.6, s * 0.52 + bob * 1.4);
      ctx.quadraticCurveTo(0, s * 0.28 + bob * 1.4, -s * 0.6, s * 0.52 + bob * 1.4);
      ctx.closePath();
      ctx.fill();
    } else if (p.kind === 'ember') {
      const pulse = 0.45 + 0.55 * Math.sin(t * p.pulseFreq + p.phase);
      ctx.globalAlpha = clamp(a * pulse, 0, 1);
      const r = p.size * 2.6;
      const g = ctx.createRadialGradient(0, 0, 0, 0, 0, r);
      g.addColorStop(0, dark ? '#fff7ed' : col);
      g.addColorStop(0.35, col);
      g.addColorStop(1, 'rgba(255,255,255,0)');
      ctx.fillStyle = g;
      ctx.beginPath();
      ctx.arc(0, 0, r, 0, Math.PI * 2);
      ctx.fill();
    } else if (p.kind === 'foil' || p.kind === 'confetti') {
      const glint = Math.abs(Math.cos(p.tumble));
      ctx.rotate(p.rot);
      ctx.scale(0.18 + 0.82 * glint, 1);
      const s = p.size;
      ctx.beginPath();
      ctx.moveTo(0, -s);
      ctx.lineTo(s * 0.68, 0);
      ctx.lineTo(0, s);
      ctx.lineTo(-s * 0.68, 0);
      ctx.closePath();
      ctx.fillStyle = glint > 0.86 ? (dark ? '#fffbeb' : '#f59e0b') : col;
      ctx.fill();
    } else if (p.kind === 'plum') {
      ctx.rotate(p.rot);
      ctx.scale(1, 0.45 + 0.55 * Math.abs(Math.cos(p.tumble)));
      const plumCol = dark ? (p.ci ? '#fca5a5' : '#f87171') : (p.ci ? '#e11d48' : '#dc2626');
      drawSakuraPetal(ctx, p.size, plumCol, 'rgba(254,240,138,0.22)');
    } else if (p.kind === 'spark' || p.kind === 'xmasstar') {
      const pulse = 0.35 + 0.65 * Math.sin(t * p.pulseFreq + p.phase);
      ctx.globalAlpha = clamp(a * pulse, 0, 1);
      const sc = theme === 'spring-festival'
        ? (dark ? (p.ci ? '#fde68a' : '#f87171') : (p.ci ? '#d97706' : '#dc2626'))
        : col;
      drawFourPointStar(ctx, p.size, sc);
    }

    ctx.restore();
  }

  // ---------------------------------------------------------------- ambient canopy extras (aurora curtains, ripples, fireworks)
  function drawCanopyAtmosphere(ctx, theme, dark, t, bx, by, bw, alphaMul, ripples, bursts, dt) {
    if (theme === 'aurora' && by >= 24) {
      ctx.save();
      const x0 = bx + 10, x1 = bx + bw - 10;
      const span = x1 - x0;
      if (span > 60) {
        const layers = dark
          ? [['rgba(45,212,191,0.16)', 'rgba(129,140,248,0.12)', 0.0], ['rgba(52,211,153,0.14)', 'rgba(192,132,252,0.1)', 2.1]]
          : [['rgba(13,148,136,0.12)', 'rgba(99,102,241,0.1)', 0.0], ['rgba(8,145,178,0.1)', 'rgba(139,92,246,0.08)', 2.1]];
        for (const [cA, cB, ph] of layers) {
          ctx.beginPath();
          const steps = 28;
          for (let i = 0; i <= steps; i++) {
            const u = i / steps;
            const env = Math.sin(u * Math.PI);
            const y = by - 14 - env * (24 + 9 * Math.sin(u * 5.2 + t * 0.55 + ph));
            if (i === 0) ctx.moveTo(x0 + span * u, y);
            else ctx.lineTo(x0 + span * u, y);
          }
          ctx.lineTo(x1, by);
          ctx.lineTo(x0, by);
          ctx.closePath();
          const g = ctx.createLinearGradient(x0, by - 46, x1, by);
          g.addColorStop(0, 'rgba(0,0,0,0)');
          g.addColorStop(0.3, cA);
          g.addColorStop(0.7, cB);
          g.addColorStop(1, 'rgba(0,0,0,0)');
          ctx.globalAlpha = clamp(alphaMul, 0, 1.15);
          ctx.fillStyle = g;
          ctx.fill();
        }
      }
      ctx.restore();
    }

    if (theme === 'spring-rain' && ripples.length) {
      ctx.save();
      for (let i = ripples.length - 1; i >= 0; i--) {
        const rp = ripples[i];
        if (dt > 0) rp.age += dt;
        if (rp.age >= rp.maxAge) { ripples.splice(i, 1); continue; }
        const prog = rp.age / rp.maxAge;
        const rad = rp.maxR * easeOutCubic(prog);
        ctx.globalAlpha = (1 - prog) * 0.55 * alphaMul;
        ctx.strokeStyle = dark ? '#7dd3fc' : '#0284c7';
        ctx.lineWidth = 0.9;
        ctx.beginPath();
        ctx.ellipse(rp.x, rp.y, rad, rad * 0.28, 0, 0, Math.PI * 2);
        ctx.stroke();
      }
      ctx.restore();
    }

    if (theme === 'new-year' && by >= 28 && bw >= 120) {
      if (bursts.length === 0 || (dt > 0 && bursts.length < 3 && Math.random() < dt * 0.72)) {
        const pal = dark ? ['#fde68a', '#fbbf24', '#fda4af', '#a5b4fc'] : ['#d97706', '#e11d48', '#6366f1', '#b45309'];
        const col = pal[Math.floor(Math.random() * pal.length)];
        const rays = 10 + Math.floor(Math.random() * 5);
        bursts.push({
          x: bx + rand(34, bw - 34),
          y: rand(12, Math.max(16, by - 16)),
          age: bursts.length === 0 ? 0.25 : 0,
          maxAge: rand(0.95, 1.35),
          maxR: rand(14, 22),
          rays,
          rot: rand(0, Math.PI),
          col,
        });
      }
      ctx.save();
      for (let i = bursts.length - 1; i >= 0; i--) {
        const b = bursts[i];
        if (dt > 0) b.age += dt;
        if (b.age >= b.maxAge) { bursts.splice(i, 1); continue; }
        const prog = b.age / b.maxAge;
        const r = b.maxR * easeOutCubic(prog);
        const fade = (1 - smoothstep(0.45, 1, prog)) * smoothstep(0, 0.12, prog);
        const drop = prog * prog * 6;
        ctx.globalAlpha = clamp(fade * 0.85 * alphaMul, 0, 1);
        for (let k = 0; k < b.rays; k++) {
          const ang = b.rot + (k / b.rays) * Math.PI * 2;
          const px = b.x + Math.cos(ang) * r;
          const py = b.y + Math.sin(ang) * r + drop;
          const tx = b.x + Math.cos(ang) * (r * 0.58);
          const ty = b.y + Math.sin(ang) * (r * 0.58) + drop * 0.6;
          ctx.strokeStyle = b.col;
          ctx.lineWidth = 1.05 * (1 - prog * 0.5);
          ctx.lineCap = 'round';
          ctx.beginPath();
          ctx.moveTo(tx, ty);
          ctx.lineTo(px, py);
          ctx.stroke();
          ctx.fillStyle = dark ? '#ffffff' : b.col;
          ctx.beginPath();
          ctx.arc(px, py, 1.05 * (1 - prog * 0.4), 0, Math.PI * 2);
          ctx.fill();
        }
      }
      ctx.restore();
    }
  }

  // ---------------------------------------------------------------- top-rim decorations
  function drawTopHairline(ctx, bx, by, bw, r, stops, alpha) {
    const x0 = bx + Math.max(8, r * 0.85);
    const x1 = bx + bw - Math.max(8, r * 0.85);
    if (x1 <= x0 + 8) return;
    ctx.save();
    ctx.globalAlpha = alpha;
    const g = ctx.createLinearGradient(x0, by, x1, by);
    for (const [pos, col] of stops) g.addColorStop(pos, col);
    ctx.strokeStyle = g;
    ctx.lineWidth = 1.4;
    ctx.lineCap = 'round';
    ctx.beginPath();
    ctx.moveTo(x0, by + 0.6);
    ctx.lineTo(x1, by + 0.6);
    ctx.stroke();
    ctx.restore();
  }

  function drawMiniLantern(ctx, anchorX, anchorY, len, swayAngle, dark, scale) {
    ctx.save();
    ctx.translate(anchorX, anchorY);
    ctx.rotate(swayAngle);
    ctx.scale(scale, scale);

    ctx.strokeStyle = dark ? 'rgba(253,230,138,0.7)' : 'rgba(180,83,9,0.65)';
    ctx.lineWidth = 0.9;
    ctx.beginPath();
    ctx.moveTo(0, 0);
    ctx.lineTo(0, len);
    ctx.stroke();

    const cy = len + 6.5;
    const glow = ctx.createRadialGradient(0, cy, 1, 0, cy, 14);
    glow.addColorStop(0, dark ? 'rgba(251,146,60,0.45)' : 'rgba(220,38,38,0.2)');
    glow.addColorStop(1, 'rgba(251,146,60,0)');
    ctx.fillStyle = glow;
    ctx.beginPath();
    ctx.arc(0, cy, 14, 0, Math.PI * 2);
    ctx.fill();

    const bodyG = ctx.createRadialGradient(-1.5, cy - 1.5, 0.8, 0, cy, 6.8);
    bodyG.addColorStop(0, dark ? '#fca5a5' : '#ef4444');
    bodyG.addColorStop(0.5, dark ? '#ef4444' : '#dc2626');
    bodyG.addColorStop(1, '#991b1b');
    ctx.fillStyle = bodyG;
    ctx.beginPath();
    ctx.ellipse(0, cy, 5.2, 6.2, 0, 0, Math.PI * 2);
    ctx.fill();

    ctx.strokeStyle = dark ? 'rgba(253,230,138,0.45)' : 'rgba(254,240,138,0.55)';
    ctx.lineWidth = 0.65;
    ctx.beginPath();
    ctx.ellipse(0, cy, 2.4, 5.9, 0, 0, Math.PI * 2);
    ctx.stroke();

    ctx.fillStyle = dark ? '#fbbf24' : '#d97706';
    ctx.fillRect(-2.6, cy - 6.8, 5.2, 1.5);
    ctx.fillRect(-2.2, cy + 5.5, 4.4, 1.4);

    ctx.strokeStyle = dark ? '#fde68a' : '#b45309';
    ctx.lineWidth = 0.9;
    ctx.beginPath();
    ctx.moveTo(0, cy + 6.9);
    ctx.lineTo(0, cy + 11.2);
    ctx.stroke();
    ctx.restore();
  }

  function drawSnowdriftRim(ctx, dark, t, bx, by, bw, r, a, rimScale) {
    const x0 = bx + Math.max(8, r * 0.9);
    const x1 = bx + bw - Math.max(8, r * 0.9);
    const span = x1 - x0;
    if (span <= 24) return;
    ctx.save();
    const drawWave = (peakH, seed, topCol, botCol, stroke, alpha) => {
      ctx.beginPath();
      ctx.moveTo(x0, by + 0.8);
      const steps = Math.max(28, Math.min(84, Math.round(span / 7)));
      for (let i = 0; i <= steps; i++) {
        const u = i / steps;
        const env = Math.sin(u * Math.PI);
        const wave = 0.54
          + 0.24 * Math.sin(u * Math.PI * 3.0 + seed)
          + 0.16 * Math.cos(u * Math.PI * 5.6 + seed * 1.7)
          + 0.08 * Math.sin(u * Math.PI * 9.0 + seed * 0.6);
        const h = peakH * Math.pow(env, 0.58) * clamp(wave, 0.15, 1.0);
        ctx.lineTo(x0 + span * u, by + 0.5 - h);
      }
      ctx.lineTo(x1, by + 0.8);
      ctx.closePath();
      const grad = ctx.createLinearGradient(0, by - peakH, 0, by + 1);
      grad.addColorStop(0, topCol);
      grad.addColorStop(1, botCol);
      ctx.globalAlpha = alpha;
      ctx.fillStyle = grad;
      ctx.fill();
      if (stroke) {
        ctx.strokeStyle = stroke;
        ctx.lineWidth = 0.75;
        ctx.stroke();
      }
    };
    const h1 = 5.4 * rimScale;
    const h2 = 3.5 * rimScale;
    if (dark) {
      drawWave(h1, 0.4, 'rgba(186,230,253,0.4)', 'rgba(147,197,253,0.18)', null, a);
      drawWave(h2, 2.2, 'rgba(255,255,255,0.88)', 'rgba(224,242,254,0.68)', 'rgba(255,255,255,0.45)', a);
    } else {
      drawWave(h1, 0.4, 'rgba(147,197,253,0.46)', 'rgba(96,165,250,0.22)', null, a);
      drawWave(h2, 2.2, 'rgba(248,252,255,0.96)', 'rgba(219,234,254,0.78)', 'rgba(96,165,250,0.45)', a);
    }
    for (let i = 0; i < 4; i++) {
      const u = 0.16 + i * 0.22;
      const glint = Math.pow(0.5 + 0.5 * Math.sin(t * 1.8 + i * 2.1), 3);
      ctx.save();
      ctx.globalAlpha = a * glint * 0.85;
      ctx.translate(x0 + span * u, by - 1.8);
      drawFourPointStar(ctx, 2.1, dark ? '#ffffff' : '#38bdf8');
      ctx.restore();
    }
    ctx.restore();
  }

  function drawRim(ctx, theme, dark, t, bx, by, bw, r, rimScale) {
    const a = clamp(0.86 * rimScale, 0, 1);
    const sway = breeze(t);

    if (theme === 'spring') {
      drawTopHairline(ctx, bx, by, bw, r,
        dark
          ? [[0, 'rgba(249,184,208,0)'], [0.22, 'rgba(249,184,208,0.6)'], [0.55, 'rgba(255,214,229,0.5)'], [0.85, 'rgba(244,143,177,0.55)'], [1, 'rgba(249,184,208,0)']]
          : [[0, 'rgba(232,126,161,0)'], [0.22, 'rgba(232,126,161,0.52)'], [0.55, 'rgba(242,156,184,0.46)'], [0.85, 'rgba(232,126,161,0.48)'], [1, 'rgba(232,126,161,0)']],
        a);
      [0.09, 0.16, 0.78, 0.86].forEach((f, idx) => {
        const x = bx + r + (bw - r * 2) * f;
        ctx.save();
        ctx.globalAlpha = a * 0.72;
        ctx.translate(x, by - 1.1);
        ctx.rotate((idx % 2 ? 0.55 : -0.65) + sway * 0.06);
        ctx.scale(1, 0.55);
        drawSakuraPetal(ctx, 3.8 + (idx % 2) * 0.8, dark ? '#f9b8d0' : '#ee8dad', null);
        ctx.restore();
      });
    } else if (theme === 'spring-rain') {
      drawTopHairline(ctx, bx, by, bw, r,
        dark
          ? [[0, 'rgba(125,211,252,0)'], [0.2, 'rgba(125,211,252,0.52)'], [0.5, 'rgba(165,243,252,0.58)'], [0.8, 'rgba(56,189,248,0.48)'], [1, 'rgba(125,211,252,0)']]
          : [[0, 'rgba(2,132,199,0)'], [0.2, 'rgba(2,132,199,0.42)'], [0.5, 'rgba(56,189,248,0.48)'], [0.8, 'rgba(14,165,233,0.42)'], [1, 'rgba(2,132,199,0)']],
        a);
    } else if (theme === 'summer') {
      drawTopHairline(ctx, bx, by, bw, r,
        dark
          ? [[0, 'rgba(190,242,100,0)'], [0.25, 'rgba(52,211,153,0.45)'], [0.6, 'rgba(253,224,71,0.55)'], [0.85, 'rgba(190,242,100,0.45)'], [1, 'rgba(190,242,100,0)']]
          : [[0, 'rgba(13,148,136,0)'], [0.25, 'rgba(13,148,136,0.42)'], [0.6, 'rgba(202,138,4,0.46)'], [0.85, 'rgba(101,163,13,0.4)'], [1, 'rgba(13,148,136,0)']],
        a);
      [0.12, 0.85].forEach((f, idx) => {
        const x = bx + r + (bw - r * 2) * f;
        const y = by - 5 - idx * 3 + Math.sin(t * 1.4 + idx * 2.1) * 2;
        const pulse = 0.25 + 0.75 * Math.pow(0.5 + 0.5 * Math.sin(t * 1.6 + idx * 1.9), 2);
        ctx.save();
        ctx.globalAlpha = a * pulse;
        const g = ctx.createRadialGradient(x, y, 0, x, y, 8);
        g.addColorStop(0, dark ? '#fefce8' : '#ca8a04');
        g.addColorStop(0.35, dark ? 'rgba(190,242,100,0.72)' : 'rgba(101,163,13,0.5)');
        g.addColorStop(1, 'rgba(190,242,100,0)');
        ctx.fillStyle = g;
        ctx.beginPath();
        ctx.arc(x, y, 8, 0, Math.PI * 2);
        ctx.fill();
        ctx.restore();
      });
    } else if (theme === 'autumn') {
      drawTopHairline(ctx, bx, by, bw, r,
        dark
          ? [[0, 'rgba(251,146,60,0)'], [0.2, 'rgba(248,113,113,0.52)'], [0.55, 'rgba(251,191,36,0.58)'], [0.85, 'rgba(251,146,60,0.52)'], [1, 'rgba(251,146,60,0)']]
          : [[0, 'rgba(194,65,12,0)'], [0.2, 'rgba(185,28,28,0.45)'], [0.55, 'rgba(217,119,6,0.52)'], [0.85, 'rgba(194,65,12,0.48)'], [1, 'rgba(194,65,12,0)']],
        a);
      const cols = dark ? ['#fb923c', '#fbbf24', '#f87171', '#f59e0b'] : ['#c2410c', '#ca8a04', '#b91c1c', '#d97706'];
      [0.08, 0.14, 0.83, 0.9].forEach((f, idx) => {
        const x = bx + r + (bw - r * 2) * f;
        ctx.save();
        ctx.globalAlpha = a * 0.78;
        ctx.translate(x, by - 1.5);
        ctx.rotate((idx % 2 ? 0.42 : -0.48) + sway * 0.05);
        ctx.scale(1, 0.62);
        if (idx % 2 === 0) drawMapleLeaf(ctx, 4.6, cols[idx]);
        else drawGinkgoLeaf(ctx, 4.4, cols[idx]);
        ctx.restore();
      });
    } else if (theme === 'winter') {
      drawSnowdriftRim(ctx, dark, t, bx, by, bw, r, a, rimScale);
    } else if (theme === 'aurora') {
      drawTopHairline(ctx, bx, by, bw, r,
        dark
          ? [[0, 'rgba(45,212,191,0)'], [0.22, 'rgba(45,212,191,0.62)'], [0.55, 'rgba(129,140,248,0.58)'], [0.82, 'rgba(192,132,252,0.52)'], [1, 'rgba(192,132,252,0)']]
          : [[0, 'rgba(13,148,136,0)'], [0.22, 'rgba(13,148,136,0.5)'], [0.55, 'rgba(99,102,241,0.5)'], [0.82, 'rgba(139,92,246,0.45)'], [1, 'rgba(139,92,246,0)']],
        a);
    } else if (theme === 'spring-festival') {
      drawTopHairline(ctx, bx, by, bw, r,
        dark
          ? [[0, 'rgba(239,68,68,0)'], [0.18, 'rgba(239,68,68,0.66)'], [0.5, 'rgba(251,191,36,0.72)'], [0.82, 'rgba(239,68,68,0.66)'], [1, 'rgba(239,68,68,0)']]
          : [[0, 'rgba(220,38,38,0)'], [0.18, 'rgba(220,38,38,0.58)'], [0.5, 'rgba(217,119,6,0.64)'], [0.82, 'rgba(220,38,38,0.58)'], [1, 'rgba(220,38,38,0)']],
        a);
      if (by >= 30 && bw >= 160) {
        const rightBase = bx + bw - Math.max(18, r + 8);
        ctx.save();
        ctx.globalAlpha = a;
        drawMiniLantern(ctx, rightBase, Math.max(4, by - 36), 8, sway * 0.09 + Math.sin(t * 1.45) * 0.04, dark, 0.9);
        if (bw >= 220) {
          drawMiniLantern(ctx, rightBase - 20, Math.max(4, by - 42), 11, sway * 0.075 + Math.sin(t * 1.25 + 1.1) * 0.04, dark, 0.76);
        }
        ctx.restore();
      }
    } else if (theme === 'dragon-boat') {
      drawTopHairline(ctx, bx, by, bw, r,
        dark
          ? [[0, 'rgba(45,212,191,0)'], [0.22, 'rgba(74,222,128,0.55)'], [0.55, 'rgba(45,212,191,0.58)'], [0.85, 'rgba(251,191,36,0.48)'], [1, 'rgba(45,212,191,0)']]
          : [[0, 'rgba(21,128,61,0)'], [0.22, 'rgba(21,128,61,0.46)'], [0.55, 'rgba(13,148,136,0.48)'], [0.85, 'rgba(202,138,4,0.44)'], [1, 'rgba(21,128,61,0)']],
        a);
      // Subtle animated jade water wave ribbon along top edge
      const x0 = bx + Math.max(14, r), x1 = bx + bw - Math.max(14, r);
      if (x1 > x0 + 30) {
        ctx.save();
        ctx.globalAlpha = a * 0.38;
        ctx.strokeStyle = dark ? '#2dd4bf' : '#0d9488';
        ctx.lineWidth = 0.9;
        ctx.beginPath();
        for (let x = x0; x <= x1; x += 6) {
          const u = (x - x0) / (x1 - x0);
          const wy = by - 2.2 - Math.sin(u * Math.PI * 10 - t * 2.2) * 1.3 * Math.sin(u * Math.PI);
          if (x === x0) ctx.moveTo(x, wy);
          else ctx.lineTo(x, wy);
        }
        ctx.stroke();
        ctx.restore();
      }
    } else if (theme === 'mid-autumn') {
      drawTopHairline(ctx, bx, by, bw, r,
        dark
          ? [[0, 'rgba(253,230,138,0)'], [0.22, 'rgba(251,191,36,0.56)'], [0.6, 'rgba(253,230,138,0.68)'], [0.88, 'rgba(129,140,248,0.45)'], [1, 'rgba(129,140,248,0)']]
          : [[0, 'rgba(217,119,6,0)'], [0.22, 'rgba(217,119,6,0.5)'], [0.6, 'rgba(234,179,8,0.56)'], [0.88, 'rgba(79,70,229,0.38)'], [1, 'rgba(79,70,229,0)']],
        a);
      if (by >= 26) {
        const mx = bx + bw - Math.max(26, r + 14);
        const my = Math.max(16, by - 22);
        ctx.save();
        ctx.globalAlpha = a * 0.92;
        const mg = ctx.createRadialGradient(mx, my, 3, mx, my, 20);
        mg.addColorStop(0, dark ? 'rgba(254,240,138,0.48)' : 'rgba(217,119,6,0.24)');
        mg.addColorStop(0.55, dark ? 'rgba(251,191,36,0.16)' : 'rgba(234,179,8,0.08)');
        mg.addColorStop(1, 'rgba(254,240,138,0)');
        ctx.fillStyle = mg;
        ctx.beginPath();
        ctx.arc(mx, my, 20, 0, Math.PI * 2);
        ctx.fill();
        ctx.fillStyle = dark ? '#fef3c7' : '#f59e0b';
        ctx.beginPath();
        ctx.arc(mx, my, 6.8, 0, Math.PI * 2);
        ctx.fill();
        ctx.restore();
      }
    } else if (theme === 'halloween') {
      drawTopHairline(ctx, bx, by, bw, r,
        dark
          ? [[0, 'rgba(168,85,247,0)'], [0.22, 'rgba(192,132,252,0.58)'], [0.6, 'rgba(251,146,60,0.58)'], [0.88, 'rgba(168,85,247,0.48)'], [1, 'rgba(168,85,247,0)']]
          : [[0, 'rgba(126,34,206,0)'], [0.22, 'rgba(126,34,206,0.5)'], [0.6, 'rgba(234,88,12,0.5)'], [0.88, 'rgba(126,34,206,0.42)'], [1, 'rgba(126,34,206,0)']],
        a);
      if (by >= 26) {
        const mx = bx + bw - Math.max(24, r + 14);
        const my = Math.max(15, by - 22);
        ctx.save();
        ctx.globalAlpha = a * 0.9;
        const mg = ctx.createRadialGradient(mx, my, 2, mx, my, 17);
        mg.addColorStop(0, dark ? 'rgba(253,230,138,0.34)' : 'rgba(217,119,6,0.2)');
        mg.addColorStop(1, 'rgba(253,230,138,0)');
        ctx.fillStyle = mg;
        ctx.beginPath();
        ctx.arc(mx, my, 17, 0, Math.PI * 2);
        ctx.fill();
        ctx.fillStyle = dark ? '#fef08a' : '#d97706';
        ctx.beginPath();
        ctx.arc(mx, my, 6.6, 0.35 * Math.PI, 1.65 * Math.PI);
        ctx.quadraticCurveTo(mx - 1.5, my, mx + Math.cos(0.35 * Math.PI) * 6.6, my + Math.sin(0.35 * Math.PI) * 6.6);
        ctx.closePath();
        ctx.fill();
        ctx.restore();
      }
    } else if (theme === 'christmas') {
      drawSnowdriftRim(ctx, dark, t, bx, by, bw, r, a * 0.65, rimScale * 0.72);
      // Subtle breathing micro fairy lights along the top rim
      const x0 = bx + Math.max(18, r + 8), x1 = bx + bw - Math.max(18, r + 8);
      const count = Math.max(4, Math.min(11, Math.floor((x1 - x0) / 54)));
      const bulbCols = dark ? ['#f87171', '#fde047', '#4ade80', '#93c5fd'] : ['#dc2626', '#d97706', '#15803d', '#2563eb'];
      if (x1 > x0 + 20) {
        ctx.save();
        ctx.globalAlpha = a * 0.35;
        ctx.strokeStyle = dark ? '#64748b' : '#94a3b8';
        ctx.lineWidth = 0.7;
        ctx.beginPath();
        for (let i = 0; i < count; i++) {
          const lx = x0 + ((x1 - x0) * i) / (count - 1);
          if (i === 0) ctx.moveTo(lx, by + 0.5);
          else {
            const px = x0 + ((x1 - x0) * (i - 1)) / (count - 1);
            ctx.quadraticCurveTo((px + lx) * 0.5, by + 3.2, lx, by + 0.5);
          }
        }
        ctx.stroke();
        for (let i = 0; i < count; i++) {
          const lx = x0 + ((x1 - x0) * i) / (count - 1);
          const col = bulbCols[i % bulbCols.length];
          const pulse = 0.5 + 0.5 * Math.sin(t * 2.0 + i * 1.4);
          ctx.globalAlpha = a * (0.45 + 0.5 * pulse);
          const g = ctx.createRadialGradient(lx, by + 1.4, 0, lx, by + 1.4, 6.5);
          g.addColorStop(0, col);
          g.addColorStop(1, 'rgba(255,255,255,0)');
          ctx.fillStyle = g;
          ctx.beginPath();
          ctx.arc(lx, by + 1.4, 6.5, 0, Math.PI * 2);
          ctx.fill();
          ctx.fillStyle = dark ? '#ffffff' : col;
          ctx.beginPath();
          ctx.arc(lx, by + 1.4, 1.35, 0, Math.PI * 2);
          ctx.fill();
        }
        ctx.restore();
      }
    } else if (theme === 'new-year') {
      drawTopHairline(ctx, bx, by, bw, r,
        dark
          ? [[0, 'rgba(253,230,138,0)'], [0.2, 'rgba(251,191,36,0.62)'], [0.5, 'rgba(254,243,199,0.75)'], [0.8, 'rgba(165,180,252,0.58)'], [1, 'rgba(165,180,252,0)']]
          : [[0, 'rgba(180,83,9,0)'], [0.2, 'rgba(217,119,6,0.52)'], [0.5, 'rgba(234,179,8,0.6)'], [0.8, 'rgba(99,102,241,0.46)'], [1, 'rgba(99,102,241,0)']],
        a);
    }
  }

  // ---------------------------------------------------------------- inner-box IDLE corner art (clipped to rounded box; blooms when empty, melts on typing!)
  function drawFrostFern(ctx, ox, oy, angle, length, depth, bloom, strokeCol, widthScale) {
    if (depth <= 0 || length < 3.5 || bloom <= 0.02) return;
    const segLen = length * clamp(bloom * 1.35, 0, 1);
    const ex = ox + Math.cos(angle) * segLen;
    const ey = oy + Math.sin(angle) * segLen;
    ctx.strokeStyle = strokeCol;
    ctx.lineWidth = Math.max(0.45, depth * 0.34 * widthScale);
    ctx.lineCap = 'round';
    ctx.beginPath();
    ctx.moveTo(ox, oy);
    ctx.lineTo(ex, ey);
    ctx.stroke();

    const subBloom = clamp((bloom - 0.14) / 0.86, 0, 1);
    if (subBloom <= 0 || depth <= 1) return;
    const fracs = depth >= 3 ? [0.32, 0.58, 0.82] : [0.42, 0.76];
    for (const f of fracs) {
      const mx = ox + Math.cos(angle) * (segLen * f);
      const my = oy + Math.sin(angle) * (segLen * f);
      const branchLen = length * (0.46 - f * 0.12);
      drawFrostFern(ctx, mx, my, angle - 0.62, branchLen, depth - 1, subBloom, strokeCol, widthScale);
      drawFrostFern(ctx, mx, my, angle + 0.62, branchLen, depth - 1, subBloom, strokeCol, widthScale);
    }
  }

  function drawWinterFrostCorners(ctx, dark, t, bx, by, bw, bh, bloom, a) {
    const rightX = bx + bw, topY = by;
    const spanR = Math.min(132, bw * 0.34);
    const spanH = Math.min(64, bh * 0.92);

    // 1. Soft frosted corner mist (dense at top-right & top-left inner corners, feathering smoothly inward)
    const mistCol = dark ? 'rgba(186,230,253,' : 'rgba(147,197,253,';
    const rg = ctx.createRadialGradient(rightX - 4, topY + 4, 2, rightX - 10, topY + 8, spanR * 1.05);
    rg.addColorStop(0, mistCol + (dark ? '0.24)' : '0.32)'));
    rg.addColorStop(0.55, mistCol + (dark ? '0.09)' : '0.13)'));
    rg.addColorStop(1, mistCol + '0)');
    ctx.globalAlpha = a * bloom;
    ctx.fillStyle = rg;
    ctx.fillRect(rightX - spanR * 1.15, topY, spanR * 1.15, spanH * 1.15);

    const lg = ctx.createRadialGradient(bx + 4, topY + 4, 2, bx + 10, topY + 8, spanR * 0.68);
    lg.addColorStop(0, mistCol + (dark ? '0.16)' : '0.22)'));
    lg.addColorStop(1, mistCol + '0)');
    ctx.fillStyle = lg;
    ctx.fillRect(bx, topY, spanR * 0.72, spanH * 0.85);

    // 2. Fine deterministic frost-dust stipple concentrated along the corner curve (like Google's Frost!)
    const speckCol = dark ? '#e0f2fe' : '#60a5fa';
    ctx.fillStyle = speckCol;
    for (let i = 0; i < 42; i++) {
      const u = Math.pow(hash01(i * 3.1 + 1), 1.65);
      const v = Math.pow(hash01(i * 5.7 + 2), 1.7);
      const px = rightX - 3 - u * spanR * bloom;
      const py = topY + 2 + v * spanH * bloom;
      const dist = Math.hypot(u, v);
      if (dist > 1.08) continue;
      const twinkle = 0.72 + 0.28 * Math.sin(t * 1.6 + i);
      ctx.globalAlpha = a * bloom * (1 - dist * 0.78) * (dark ? 0.5 : 0.42) * twinkle;
      ctx.beginPath();
      ctx.arc(px, py, 0.55 + hash01(i * 9.3) * 0.85, 0, Math.PI * 2);
      ctx.fill();
    }

    // 3. Recursive fractal ice-fern dendrites growing inward from top-right & top-left corners!
    const fernCol = dark ? 'rgba(224,242,254,0.62)' : 'rgba(96,165,250,0.58)';
    const fernFine = dark ? 'rgba(186,230,253,0.42)' : 'rgba(147,197,253,0.48)';
    ctx.globalAlpha = a * bloom;
    // Top-right main crystal fronds (mimics the delicate frost ferns inside the user's red box!)
    drawFrostFern(ctx, rightX - 3, topY + 3, Math.PI * 0.76, Math.min(44, spanR * 0.38), 3, bloom, fernCol, 1.0);
    drawFrostFern(ctx, rightX - 24, topY + 1, Math.PI * 0.62, Math.min(34, spanH * 0.56), 3, bloom, fernCol, 0.9);
    drawFrostFern(ctx, rightX - 58, topY + 1, Math.PI * 0.56, Math.min(24, spanH * 0.4), 2, bloom, fernFine, 0.85);
    drawFrostFern(ctx, rightX - 2, topY + 22, Math.PI * 0.92, Math.min(28, spanR * 0.26), 2, bloom, fernFine, 0.85);
    // Compact top-left corner frost sprig (hugs only the rounded curve so placeholder text stays spotless)
    drawFrostFern(ctx, bx + 2, topY + 2, Math.PI * 0.22, Math.min(18, spanR * 0.16), 2, bloom, fernFine, 0.8);
    drawFrostFern(ctx, bx + 15, topY + 1, Math.PI * 0.34, Math.min(13, spanH * 0.22), 2, bloom, fernFine, 0.72);
  }

  function drawIdleCorners(ctx, theme, dark, t, bx, by, bw, bh, r, idleFade, rimScale) {
    if (idleFade <= 0.01 || bw < 100 || bh < 26) return;
    const bloom = easeOutCubic(idleFade);
    const a = clamp(0.92 * rimScale, 0, 1);
    const sway = breeze(t);

    ctx.save();
    // Clip strictly to the interior rounded contour of the composer box!
    roundedRectPath(ctx, bx + 1, by + 1, bw - 2, bh - 2, Math.max(2, r - 1));
    ctx.clip();

    if (theme === 'winter') {
      drawWinterFrostCorners(ctx, dark, t, bx, by, bw, bh, bloom, a);
    } else if (theme === 'christmas') {
      drawWinterFrostCorners(ctx, dark, t, bx, by, bw, bh, bloom * 0.62, a * 0.55);
      // Pine-needle sprigs & crimson holly berries tucked into top-right inner corner
      const rx = bx + bw - 4, ry = by + 4;
      ctx.save();
      ctx.globalAlpha = a * bloom * 0.85;
      const pineCol = dark ? '#4ade80' : '#15803d';
      ctx.strokeStyle = pineCol;
      ctx.lineWidth = 1.1;
      ctx.lineCap = 'round';
      for (const [ang, len] of [[Math.PI * 0.84, 34], [Math.PI * 0.68, 28]]) {
        const L = len * bloom;
        const ex = rx + Math.cos(ang) * L, ey = ry + Math.sin(ang) * L;
        ctx.beginPath();
        ctx.moveTo(rx, ry);
        ctx.lineTo(ex, ey);
        ctx.stroke();
        for (let k = 1; k <= 5; k++) {
          const f = k / 6;
          const mx = rx + Math.cos(ang) * L * f;
          const my = ry + Math.sin(ang) * L * f;
          ctx.beginPath();
          ctx.moveTo(mx, my);
          ctx.lineTo(mx + Math.cos(ang - 0.55) * 6.5, my + Math.sin(ang - 0.55) * 6.5);
          ctx.moveTo(mx, my);
          ctx.lineTo(mx + Math.cos(ang + 0.55) * 6.5, my + Math.sin(ang + 0.55) * 6.5);
          ctx.stroke();
        }
      }
      ctx.fillStyle = dark ? '#f87171' : '#dc2626';
      for (const [dx, dy] of [[-7, 6], [-11, 9], [-6, 11]]) {
        ctx.beginPath();
        ctx.arc(rx + dx * bloom, ry + dy * bloom, 2.0, 0, Math.PI * 2);
        ctx.fill();
      }
      ctx.restore();
    } else if (theme === 'spring') {
      // Delicate cherry-blossom twig unfurling from top-right inner corner
      const rx = bx + bw + 2, ry = by + 6;
      const twigCol = dark ? 'rgba(214,174,188,0.58)' : 'rgba(136,80,98,0.48)';
      ctx.save();
      ctx.globalAlpha = a * bloom;
      const lg = ctx.createRadialGradient(rx - 14, ry, 2, rx - 14, ry + 6, 86);
      lg.addColorStop(0, dark ? 'rgba(249,184,208,0.16)' : 'rgba(244,114,182,0.14)');
      lg.addColorStop(1, 'rgba(249,184,208,0)');
      ctx.fillStyle = lg;
      ctx.fillRect(bx + bw - 96, by, 96, Math.min(bh, 60));

      ctx.strokeStyle = twigCol;
      ctx.lineWidth = 1.25;
      ctx.lineCap = 'round';
      ctx.beginPath();
      ctx.moveTo(rx, ry);
      ctx.quadraticCurveTo(rx - 28 * bloom, ry + (8 + sway * 1.2) * bloom, rx - 58 * bloom, ry + (16 + sway * 2) * bloom);
      ctx.moveTo(rx - 22 * bloom, ry + 6 * bloom);
      ctx.quadraticCurveTo(rx - 30 * bloom, ry + 18 * bloom, rx - 40 * bloom, ry + 24 * bloom);
      ctx.stroke();

      const buds = [[-16, 5, 4.4], [-34, 11, 5.0], [-52, 16, 4.0], [-36, 22, 3.8]];
      for (const [dx, dy, s] of buds) {
        ctx.save();
        ctx.translate(rx + dx * bloom, ry + (dy + sway * 1.1) * bloom);
        for (let k = 0; k < 5; k++) {
          ctx.save();
          ctx.rotate((k * Math.PI * 2) / 5 + 0.2);
          ctx.translate(0, -s * 0.55);
          drawSakuraPetal(ctx, s * 0.55 * bloom, dark ? '#f9b8d0' : '#f29cb8', null);
          ctx.restore();
        }
        ctx.fillStyle = dark ? '#fef08a' : '#f59e0b';
        ctx.beginPath();
        ctx.arc(0, 0, 1.1 * bloom, 0, Math.PI * 2);
        ctx.fill();
        ctx.restore();
      }
      ctx.restore();
    } else if (theme === 'spring-rain') {
      // Soft cool glass condensation mist + glistening miniature raindrops inside top corners
      const rx = bx + bw, ty = by;
      ctx.save();
      const mg = ctx.createRadialGradient(rx - 8, ty + 6, 4, rx - 14, ty + 10, 96);
      mg.addColorStop(0, dark ? 'rgba(125,211,252,0.18)' : 'rgba(56,189,248,0.16)');
      mg.addColorStop(1, 'rgba(56,189,248,0)');
      ctx.globalAlpha = a * bloom;
      ctx.fillStyle = mg;
      ctx.fillRect(rx - 104, ty, 104, Math.min(bh, 60));

      const drops = [[-14, 11, 2.8], [-28, 8, 2.0], [-42, 16, 2.4], [-19, 25, 1.8], [-58, 9, 1.6], [-33, 29, 1.5]];
      for (const [dx, dy, rad] of drops) {
        const x = rx + dx, y = ty + dy + (1 - bloom) * 6;
        ctx.globalAlpha = a * bloom * (dark ? 0.55 : 0.45);
        ctx.fillStyle = dark ? 'rgba(186,230,253,0.45)' : 'rgba(14,165,233,0.22)';
        ctx.strokeStyle = dark ? 'rgba(224,242,254,0.72)' : 'rgba(2,132,199,0.48)';
        ctx.lineWidth = 0.7;
        ctx.beginPath();
        ctx.ellipse(x, y, rad * 0.85, rad * 1.05, 0, 0, Math.PI * 2);
        ctx.fill();
        ctx.stroke();
        ctx.fillStyle = '#ffffff';
        ctx.beginPath();
        ctx.arc(x - rad * 0.28, y - rad * 0.32, rad * 0.28, 0, Math.PI * 2);
        ctx.fill();
      }
      ctx.restore();
    } else if (theme === 'summer') {
      // Ink-wash summer bamboo blades swaying gently in top-right inner corner
      const rx = bx + bw + 2, ry = by + 4;
      ctx.save();
      ctx.globalAlpha = a * bloom;
      const g = ctx.createRadialGradient(rx - 14, ry + 8, 2, rx - 14, ry + 8, 84);
      g.addColorStop(0, dark ? 'rgba(190,242,100,0.14)' : 'rgba(13,148,136,0.12)');
      g.addColorStop(1, 'rgba(190,242,100,0)');
      ctx.fillStyle = g;
      ctx.fillRect(rx - 90, by, 90, Math.min(bh, 58));

      const leafCol = dark ? 'rgba(134,239,172,0.42)' : 'rgba(13,148,136,0.34)';
      const blades = [[-22, 9, -0.25, 16], [-34, 17, -0.52, 13], [-15, 22, -0.82, 12], [-44, 8, -0.14, 11]];
      for (const [dx, dy, ang, sz] of blades) {
        ctx.save();
        ctx.translate(rx + dx * bloom, ry + dy * bloom);
        ctx.rotate(ang + sway * 0.06);
        drawBambooLeaf(ctx, sz * bloom, leafCol);
        ctx.restore();
      }
      ctx.restore();
    } else if (theme === 'autumn') {
      // Slender autumn twig with tiny maple & ginkgo cluster in top-right inner corner
      const rx = bx + bw + 2, ry = by + 6;
      ctx.save();
      ctx.globalAlpha = a * bloom;
      const g = ctx.createRadialGradient(rx - 14, ry + 8, 2, rx - 14, ry + 8, 86);
      g.addColorStop(0, dark ? 'rgba(251,146,60,0.15)' : 'rgba(217,119,6,0.14)');
      g.addColorStop(1, 'rgba(251,146,60,0)');
      ctx.fillStyle = g;
      ctx.fillRect(rx - 94, by, 94, Math.min(bh, 58));

      ctx.strokeStyle = dark ? 'rgba(217,119,6,0.5)' : 'rgba(146,64,14,0.42)';
      ctx.lineWidth = 1.15;
      ctx.beginPath();
      ctx.moveTo(rx, ry);
      ctx.quadraticCurveTo(rx - 26 * bloom, ry + 8 * bloom, rx - 52 * bloom, ry + 15 * bloom);
      ctx.stroke();

      const items = [[-16, 8, true, '#ea580c', -0.4], [-34, 13, false, '#eab308', 0.3], [-48, 16, true, '#dc2626', -0.6], [-24, 21, false, '#f59e0b', 0.5]];
      for (const [dx, dy, isM, col, rot] of items) {
        ctx.save();
        ctx.translate(rx + dx * bloom, ry + dy * bloom);
        ctx.rotate(rot + sway * 0.05);
        ctx.globalAlpha = a * bloom * 0.72;
        if (isM) drawMapleLeaf(ctx, 5.4 * bloom, col);
        else drawGinkgoLeaf(ctx, 5.2 * bloom, col);
        ctx.restore();
      }
      ctx.restore();
    } else if (theme === 'aurora') {
      // Delicate corner constellation lines + micro-stars inside top-right corner
      const rx = bx + bw - 10, ry = by + 10;
      const pts = [[-4, 4], [-22, 12], [-40, 7], [-56, 18], [-28, 26]];
      ctx.save();
      const g = ctx.createRadialGradient(rx - 18, ry + 6, 2, rx - 18, ry + 6, 86);
      g.addColorStop(0, dark ? 'rgba(45,212,191,0.16)' : 'rgba(99,102,241,0.12)');
      g.addColorStop(1, 'rgba(45,212,191,0)');
      ctx.globalAlpha = a * bloom;
      ctx.fillStyle = g;
      ctx.fillRect(rx - 90, by, 100, Math.min(bh, 58));

      ctx.strokeStyle = dark ? 'rgba(165,180,252,0.34)' : 'rgba(99,102,241,0.28)';
      ctx.lineWidth = 0.75;
      ctx.beginPath();
      for (let i = 0; i < 4; i++) {
        const px = rx + pts[i][0] * bloom, py = ry + pts[i][1] * bloom;
        if (i === 0) ctx.moveTo(px, py);
        else ctx.lineTo(px, py);
      }
      ctx.moveTo(rx + pts[1][0] * bloom, ry + pts[1][1] * bloom);
      ctx.lineTo(rx + pts[4][0] * bloom, ry + pts[4][1] * bloom);
      ctx.stroke();

      pts.forEach(([dx, dy], idx) => {
        const tw = 0.45 + 0.55 * Math.sin(t * 2.2 + idx * 1.5);
        ctx.save();
        ctx.globalAlpha = a * bloom * tw;
        ctx.translate(rx + dx * bloom, ry + dy * bloom);
        drawFourPointStar(ctx, idx === 1 ? 3.2 : 2.3, dark ? '#a5f3fc' : '#6366f1');
        ctx.restore();
      });
      ctx.restore();
    } else if (theme === 'spring-festival') {
      // Crimson plum-blossom branch + refined champagne-gold Chinese corner fretwork (回纹)
      const rx = bx + bw, ty = by;
      ctx.save();
      const g = ctx.createRadialGradient(rx - 12, ty + 6, 2, rx - 12, ty + 6, 88);
      g.addColorStop(0, dark ? 'rgba(239,68,68,0.16)' : 'rgba(220,38,38,0.12)');
      g.addColorStop(1, 'rgba(239,68,68,0)');
      ctx.globalAlpha = a * bloom;
      ctx.fillStyle = g;
      ctx.fillRect(rx - 94, ty, 94, Math.min(bh, 58));

      // Delicate geometric gold corner bracket inside top-left & top-right corners
      const fretCol = dark ? 'rgba(251,191,36,0.45)' : 'rgba(180,83,9,0.36)';
      ctx.strokeStyle = fretCol;
      ctx.lineWidth = 0.9;
      const fl = 18 * bloom;
      // Top-left fret
      ctx.beginPath();
      ctx.moveTo(bx + 7, ty + 7 + fl * 0.72);
      ctx.lineTo(bx + 7, ty + 7);
      ctx.lineTo(bx + 7 + fl, ty + 7);
      ctx.moveTo(bx + 11, ty + 11 + fl * 0.42);
      ctx.lineTo(bx + 11, ty + 11);
      ctx.lineTo(bx + 11 + fl * 0.62, ty + 11);
      ctx.stroke();

      // Top-right red plum-blossom sprig
      ctx.strokeStyle = dark ? 'rgba(251,191,36,0.5)' : 'rgba(153,27,27,0.46)';
      ctx.lineWidth = 1.2;
      ctx.beginPath();
      ctx.moveTo(rx + 2, ty + 7);
      ctx.quadraticCurveTo(rx - 26 * bloom, ty + 12 * bloom, rx - 54 * bloom, ty + 18 * bloom);
      ctx.stroke();
      const plumCol = dark ? '#f87171' : '#dc2626';
      for (const [dx, dy, s] of [[-16, 10, 4.0], [-34, 15, 4.4], [-49, 18, 3.6]]) {
        ctx.save();
        ctx.translate(rx + dx * bloom, ty + dy * bloom);
        for (let k = 0; k < 5; k++) {
          ctx.save();
          ctx.rotate((k * Math.PI * 2) / 5);
          ctx.fillStyle = plumCol;
          ctx.beginPath();
          ctx.arc(0, -s * 0.46 * bloom, s * 0.34 * bloom, 0, Math.PI * 2);
          ctx.fill();
          ctx.restore();
        }
        ctx.fillStyle = '#fde047';
        ctx.beginPath();
        ctx.arc(0, 0, 1.05 * bloom, 0, Math.PI * 2);
        ctx.fill();
        ctx.restore();
      }
      ctx.restore();
    } else if (theme === 'dragon-boat') {
      const rx = bx + bw + 2, ry = by + 5;
      ctx.save();
      ctx.globalAlpha = a * bloom;
      const leafCol = dark ? 'rgba(74,222,128,0.44)' : 'rgba(21,128,61,0.36)';
      for (const [dx, dy, ang, sz] of [[-20, 10, -0.3, 18], [-32, 18, -0.58, 15], [-16, 24, -0.88, 13]]) {
        ctx.save();
        ctx.translate(rx + dx * bloom, ry + dy * bloom);
        ctx.rotate(ang + sway * 0.05);
        drawBambooLeaf(ctx, sz * bloom, leafCol);
        ctx.restore();
      }
      ctx.restore();
    } else if (theme === 'mid-autumn') {
      // Golden osmanthus twig + soft moonlight haze in top-right inner corner
      const rx = bx + bw + 2, ry = by + 6;
      ctx.save();
      ctx.globalAlpha = a * bloom;
      const g = ctx.createRadialGradient(rx - 14, ry + 6, 2, rx - 14, ry + 6, 86);
      g.addColorStop(0, dark ? 'rgba(253,230,138,0.16)' : 'rgba(234,179,8,0.14)');
      g.addColorStop(1, 'rgba(253,230,138,0)');
      ctx.fillStyle = g;
      ctx.fillRect(rx - 92, by, 92, Math.min(bh, 58));

      ctx.strokeStyle = dark ? 'rgba(217,119,6,0.48)' : 'rgba(146,64,14,0.42)';
      ctx.lineWidth = 1.1;
      ctx.beginPath();
      ctx.moveTo(rx, ry);
      ctx.quadraticCurveTo(rx - 26 * bloom, ry + 9 * bloom, rx - 50 * bloom, ry + 16 * bloom);
      ctx.stroke();
      const osCol = dark ? '#fde047' : '#d97706';
      for (const [dx, dy, sz] of [[-14, 8, 2.8], [-22, 12, 2.4], [-34, 13, 3.0], [-42, 16, 2.3], [-48, 14, 2.6]]) {
        ctx.save();
        ctx.translate(rx + dx * bloom, ry + dy * bloom);
        drawOsmanthus(ctx, sz * bloom, osCol);
        ctx.restore();
      }
      ctx.restore();
    } else if (theme === 'halloween') {
      // Intricate concentric corner cobweb + tiny spider that drops when idle and reels up on typing!
      const drawWeb = (wx, wy, dirX, radMax) => {
        ctx.save();
        ctx.globalAlpha = a * bloom * (dark ? 0.42 : 0.34);
        ctx.strokeStyle = dark ? '#cbd5e1' : '#4338ca';
        ctx.lineWidth = 0.72;
        const spokes = [0.08, 0.38, 0.72, 1.08, 1.45];
        const R = radMax * bloom;
        for (const ang of spokes) {
          ctx.beginPath();
          ctx.moveTo(wx, wy);
          ctx.lineTo(wx + dirX * Math.cos(ang) * R, wy + Math.sin(ang) * R);
          ctx.stroke();
        }
        for (const frac of [0.34, 0.62, 0.9]) {
          ctx.beginPath();
          const rr = R * frac;
          spokes.forEach((ang, idx) => {
            const px = wx + dirX * Math.cos(ang) * rr;
            const py = wy + Math.sin(ang) * rr;
            if (idx === 0) ctx.moveTo(px, py);
            else {
              const pa = spokes[idx - 1];
              const ma = (pa + ang) * 0.5;
              ctx.quadraticCurveTo(wx + dirX * Math.cos(ma) * rr * 0.86, wy + Math.sin(ma) * rr * 0.86, px, py);
            }
          });
          ctx.stroke();
        }
        ctx.restore();
      };
      drawWeb(bx + 2, by + 2, 1, 24);
      drawWeb(bx + bw - 2, by + 2, -1, 34);
      // Tiny dangling spider on silk thread from top-right corner
      const sx = bx + bw - 22;
      const dropY = by + 6 + 24 * bloom + Math.sin(t * 2.1) * 1.4 * bloom;
      ctx.save();
      ctx.globalAlpha = a * bloom * 0.82;
      ctx.strokeStyle = dark ? 'rgba(203,213,225,0.45)' : 'rgba(67,56,202,0.35)';
      ctx.lineWidth = 0.65;
      ctx.beginPath();
      ctx.moveTo(sx, by);
      ctx.lineTo(sx, dropY);
      ctx.stroke();
      ctx.fillStyle = dark ? '#e2e8f0' : '#312e81';
      ctx.beginPath();
      ctx.arc(sx, dropY, 2.2, 0, Math.PI * 2);
      ctx.arc(sx, dropY - 2.3, 1.3, 0, Math.PI * 2);
      ctx.fill();
      ctx.restore();
    } else if (theme === 'new-year') {
      // Champagne-gold corner starburst filigree & subtle stardust stipple
      const rx = bx + bw - 14, ty = by + 12;
      ctx.save();
      const g = ctx.createRadialGradient(rx, ty, 2, rx, ty, 78);
      g.addColorStop(0, dark ? 'rgba(253,230,138,0.18)' : 'rgba(217,119,6,0.14)');
      g.addColorStop(1, 'rgba(253,230,138,0)');
      ctx.globalAlpha = a * bloom;
      ctx.fillStyle = g;
      ctx.fillRect(bx + bw - 92, by, 92, Math.min(bh, 56));
      for (const [dx, dy, sz, ph] of [[0, 0, 4.4, 0], [-18, 8, 3.0, 1.4], [-34, 4, 2.4, 2.8], [-10, 18, 2.6, 3.9]]) {
        const tw = 0.45 + 0.55 * Math.sin(t * 2.6 + ph);
        ctx.save();
        ctx.globalAlpha = a * bloom * tw;
        ctx.translate(rx + dx * bloom, ty + dy * bloom);
        drawFourPointStar(ctx, sz * bloom, dark ? '#fde68a' : '#d97706');
        ctx.restore();
      }
      ctx.restore();
    }

    ctx.restore();
  }

  // ---------------------------------------------------------------- stage renderer (shared by live & preview)
  function createStage(canvas) {
    const ctx = canvas.getContext('2d');
    const st = {
      canvas,
      ctx,
      w: 0,
      h: 0,
      bx: 0,
      by: 0,
      bw: 0,
      bh: 44,
      radius: 12,
      theme: 'off',
      intensity: 'normal',
      dark: true,
      showParticles: true,
      showRim: true,
      showIdleCorners: true,
      idleTarget: 1,
      idleFade: 1,
      particles: [],
      ripples: [],
      bursts: [],
    };

    function resize(w, h, bx, by, bw, bh, radius) {
      const iw = Math.max(1, Math.round(w));
      const ih = Math.max(1, Math.round(h));
      const dpr = Math.min(window.devicePixelRatio || 1, 2);
      if (st.w !== iw || st.h !== ih || canvas.width !== Math.round(iw * dpr) || canvas.height !== Math.round(ih * dpr)) {
        st.w = iw;
        st.h = ih;
        canvas.width = Math.round(iw * dpr);
        canvas.height = Math.round(ih * dpr);
        canvas.style.width = iw + 'px';
        canvas.style.height = ih + 'px';
        ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      }
      st.bx = bx;
      st.by = by;
      st.bw = bw;
      st.bh = bh || 44;
      st.radius = radius;
      syncCount();
    }

    function targetCount() {
      if (!st.showParticles) return 0;
      const base = BASE_COUNT[st.theme] || 0;
      if (!base || st.bw <= 0) return 0;
      const mult = (INTENSITY[st.intensity] || INTENSITY.normal).count;
      const widthScale = clamp(st.bw / 580, 0.55, 1.35);
      return Math.max(6, Math.round(base * mult * widthScale));
    }

    function syncCount() {
      const want = targetCount();
      if (!want) { st.particles.length = 0; return; }
      while (st.particles.length < want) {
        st.particles.push(makeParticle(st.theme, st.w, st.h, st.by, true));
      }
      if (st.particles.length > want) st.particles.length = want;
    }

    function setLook(resolvedTheme, intensity, dark, showParticles, showRim, showIdleCorners) {
      const changedTheme = st.theme !== resolvedTheme;
      st.theme = resolvedTheme;
      st.intensity = intensity;
      st.dark = dark;
      st.showParticles = showParticles !== false;
      st.showRim = showRim !== false;
      st.showIdleCorners = showIdleCorners !== false;
      if (changedTheme || !st.showParticles) {
        st.particles.length = 0;
        st.ripples.length = 0;
        st.bursts.length = 0;
      }
      syncCount();
    }

    function setIdleTarget(val, snap) {
      st.idleTarget = val ? 1 : 0;
      if (snap) st.idleFade = st.idleTarget;
    }

    function isTransitioning() {
      return Math.abs(st.idleFade - st.idleTarget) > 0.005;
    }

    function clear() {
      if (st.w > 0 && st.h > 0) ctx.clearRect(0, 0, st.w, st.h);
    }

    function drawFrame(dt, t) {
      if (!st.w || !st.h) return;
      ctx.clearRect(0, 0, st.w, st.h);
      if (st.theme === 'off' || (!st.showParticles && !st.showRim && !st.showIdleCorners)) return;

      // Smooth asymmetric fade: melts briskly on typing (~0.32s), blooms gently when empty (~0.65s).
      if (dt > 0 && Math.abs(st.idleFade - st.idleTarget) > 0.002) {
        const rate = st.idleTarget < st.idleFade ? 3.2 : 1.55;
        if (st.idleFade < st.idleTarget) st.idleFade = Math.min(st.idleTarget, st.idleFade + dt * rate);
        else st.idleFade = Math.max(st.idleTarget, st.idleFade - dt * rate);
      }

      const spec = INTENSITY[st.intensity] || INTENSITY.normal;
      if (st.showParticles) {
        drawCanopyAtmosphere(ctx, st.theme, st.dark, t, st.bx, st.by, st.bw, spec.alpha, st.ripples, st.bursts, dt);
      }
      if (st.showIdleCorners && st.idleFade > 0.01) {
        drawIdleCorners(ctx, st.theme, st.dark, t, st.bx, st.by, st.bw, st.bh, st.radius, st.idleFade, spec.rim);
      }
      if (st.showRim) {
        drawRim(ctx, st.theme, st.dark, t, st.bx, st.by, st.bw, st.radius, spec.rim);
      }
      if (st.showParticles) {
        for (let i = 0; i < st.particles.length; i++) {
          const p = st.particles[i];
          if (dt > 0) stepParticle(p, dt, t, st.theme, st.w, st.h, st.by, st.ripples);
          drawParticle(ctx, p, t, st.theme, st.dark, spec.alpha, st.w, st.h, st.by);
        }
      }
    }

    return { st, resize, setLook, setIdleTarget, isTransitioning, clear, drawFrame };
  }

  // ---------------------------------------------------------------- composer empty-state detection
  function isBoxEmpty(box) {
    if (!box) return true;
    const ta = box.querySelector('textarea');
    if (ta) return (ta.value || '').trim().length === 0;
    const ce = box.querySelector('[contenteditable="true"], [role="textbox"]');
    if (!ce) return true;
    // Strip zero-width spaces / BOM / line breaks left by rich-text editors when cleared.
    const txt = (ce.textContent || '').replace(/[\u200b\u200c\u200d\ufeff\u00a0\s]+/g, '');
    if (txt.length > 0) return false;
    // Mention chips or embedded pills count as non-empty.
    if (ce.querySelector('[data-mention], [data-testid*="chip"], img')) return false;
    return true;
  }

  // ---------------------------------------------------------------- native effect suppression (reversible & safe)
  const hiddenNative = new Set();

  function isHideNativeLabel(el) {
    if (!el || el.nodeType !== 1) return false;
    const aria = (el.getAttribute('aria-label') || '').trim();
    const title = (el.getAttribute('title') || '').trim();
    const text = (el.textContent || '').trim();
    return HIDE_NATIVE_RE.test(aria) || HIDE_NATIVE_RE.test(title) || HIDE_NATIVE_RE.test(text);
  }

  function isProtectedNode(el, box) {
    if (!el || el.nodeType !== 1) return true;
    if (el === box || el.contains(box)) return true;
    if (el.classList.contains(LAYER) || el.closest('.' + LAYER)) return true;
    if (el.classList.contains('agy-statusline-bar') || el.closest('.agy-statusline-bar')) return true;
    if (el.closest('button, a, [role="button"]') && !isHideNativeLabel(el)) return true;
    if (el.matches('textarea, input, select, [contenteditable], [role="textbox"]')) return true;
    if (el.querySelector('textarea, input, select, [contenteditable], [role="textbox"], [data-testid="model-selector-trigger"]')) return true;
    return false;
  }

  function isPureDecorContainer(el, box) {
    if (isProtectedNode(el, box)) return false;
    const controls = el.querySelectorAll('button, a, [role="button"]');
    for (const c of controls) {
      if (!isHideNativeLabel(c)) return false;
    }
    const rawText = (el.textContent || '').trim();
    if (rawText && !HIDE_NATIVE_RE.test(rawText)) return false;
    return true;
  }

  function hasNativeHintAttr(el) {
    const tid = el.getAttribute('data-testid') || '';
    const id = el.id || '';
    const cls = typeof el.className === 'string' ? el.className : '';
    const aria = el.getAttribute('aria-label') || '';
    return NATIVE_HINT_RE.test(tid) || NATIVE_HINT_RE.test(id) || NATIVE_HINT_RE.test(cls) || NATIVE_HINT_RE.test(aria);
  }

  function hasDecorOverlayStyle(cs) {
    if (!cs) return false;
    const shadow = cs.boxShadow || '';
    const bg = cs.backgroundImage || '';
    const mask = cs.maskImage || cs.webkitMaskImage || '';
    const bf = cs.backdropFilter || cs.webkitBackdropFilter || '';
    if (shadow !== 'none' && /inset/i.test(shadow)) return true;
    if (bg !== 'none' && (/gradient|url\(/i.test(bg))) return true;
    if (mask && mask !== 'none') return true;
    if (bf && bf !== 'none') return true;
    return false;
  }

  function collectNativeEffectsForBox(box, out) {
    const bw = box.offsetWidth;
    if (bw < 60) return;

    // Collect composer wrapper levels up to 3 ancestors (stopping before conversation-view / main).
    const roots = [box];
    let cur = box.parentElement;
    for (let depth = 0; depth < 3 && cur && cur !== document.body; depth++, cur = cur.parentElement) {
      if (cur.matches && cur.matches(STOP_ANCESTOR)) break;
      roots.push(cur);
    }
    const topScope = roots[roots.length - 1];

    // 1. Anchor on Antigravity's hover-reveal "Hide snow" / "隐藏雪花" / "Seasonal touches" button.
    topScope.querySelectorAll('button, [role="button"], [aria-label], [title]').forEach((el) => {
      if (!isHideNativeLabel(el) || isProtectedNode(el, box)) return;
      let target = el;
      let p = el.parentElement;
      for (let d = 0; d < 4 && p && p !== topScope; d++, p = p.parentElement) {
        if (isPureDecorContainer(p, box)) target = p;
        else break;
      }
      out.add(target);
    });

    // 2. Decorative canvases, corner frost SVGs/overlays, snowdrift SVGs, and explicitly named nodes.
    const candidates = new Set();
    for (const r of roots) {
      for (const ch of r.children) {
        if (!isProtectedNode(ch, box)) candidates.add(ch);
      }
    }
    topScope.querySelectorAll('canvas, svg, [aria-hidden="true"], [data-testid], [class]').forEach((el) => {
      const tag = el.tagName.toLowerCase();
      if (tag === 'canvas' || tag === 'svg' || el.getAttribute('aria-hidden') === 'true' || hasNativeHintAttr(el)) {
        if (!isProtectedNode(el, box)) candidates.add(el);
      }
    });

    for (const el of candidates) {
      if (out.has(el) || !isPureDecorContainer(el, box)) continue;
      if (hiddenNative.has(el)) {
        out.add(el);
        continue;
      }
      const tag = el.tagName.toLowerCase();
      if (tag === 'canvas' || hasNativeHintAttr(el)) {
        out.add(el);
        continue;
      }
      const cs = getComputedStyle(el);
      const isPositioned = cs.position === 'absolute' || cs.position === 'fixed';
      const isPassive = cs.pointerEvents === 'none' || el.getAttribute('aria-hidden') === 'true';
      if (!isPositioned) continue;
      const rect = el.getBoundingClientRect();
      // Skip tiny icons; corner frost ferns (~80–160px) and full-width snowdrifts (~600px) both pass >= 36px.
      if (rect.width < 36 && rect.height < 36) continue;
      const hasGraphic = tag === 'svg' || !!el.querySelector('canvas, svg');
      if (hasGraphic || (isPassive && hasDecorOverlayStyle(cs))) {
        out.add(el);
      }
    }
  }

  function restoreNativeEffects() {
    for (const el of hiddenNative) {
      try { el.removeAttribute(HIDDEN_ATTR); } catch (e) {}
    }
    hiddenNative.clear();
  }

  function syncNativeEffects(boxes, shouldHide) {
    if (!shouldHide) {
      restoreNativeEffects();
      return;
    }
    const next = new Set();
    for (const box of boxes) collectNativeEffectsForBox(box, next);
    for (const el of [...hiddenNative]) {
      if (!next.has(el) || !el.isConnected) {
        try { el.removeAttribute(HIDDEN_ATTR); } catch (e) {}
        hiddenNative.delete(el);
      }
    }
    for (const el of next) {
      if (!hiddenNative.has(el)) {
        el.setAttribute(HIDDEN_ATTR, '1');
        hiddenNative.add(el);
      }
    }
  }

  // ---------------------------------------------------------------- main-page mount manager
  let cfg = null;
  let hasConfigured = false;
  const mounts = new Map(); // box element -> { layer, host, stage, ro, onInput }
  const relHosts = new Map(); // host element -> refCount
  let styleEl = null;
  let rafId = 0;
  let scanTimer = 0;
  let lastTs = 0;
  let elapsedSec = 0;
  let reducedMotion = false;
  let mqMotion = null;

  function ensureStyle() {
    if (!styleEl) {
      styleEl = document.createElement('style');
      styleEl.id = STYLE_ID;
      styleEl.textContent = `
[${HOST_ATTR}="1"]{position:relative!important}
[${HIDDEN_ATTR}="1"]{display:none!important}
.${LAYER}{position:absolute;pointer-events:none;user-select:none;z-index:2;overflow:visible}
.${LAYER} canvas{display:block;width:100%;height:100%}
`;
    }
    if (!styleEl.isConnected && (document.head || document.documentElement)) {
      (document.head || document.documentElement).appendChild(styleEl);
    }
  }

  function retainHost(host) {
    if (!host) return;
    const prev = relHosts.get(host) || 0;
    if (prev === 0 && getComputedStyle(host).position === 'static') {
      host.setAttribute(HOST_ATTR, '1');
    }
    relHosts.set(host, prev + 1);
  }

  function releaseHost(host) {
    if (!host) return;
    const next = (relHosts.get(host) || 1) - 1;
    if (next <= 0) {
      relHosts.delete(host);
      host.removeAttribute(HOST_ATTR);
    } else {
      relHosts.set(host, next);
    }
  }

  function layoutMount(box, m) {
    const host = m.host;
    if (!box.isConnected || !host || !host.isConnected) return false;
    const bw = box.offsetWidth;
    const bh = box.offsetHeight;
    if (bw < 60 || bh < 20) return true;
    const hostStyle = getComputedStyle(host);
    const clipY = hostStyle.overflowY === 'hidden' || hostStyle.overflowY === 'clip';
    const clipX = hostStyle.overflowX === 'hidden' || hostStyle.overflowX === 'clip';
    const bleedX = clipX ? 0 : 10;
    const canopyH = clipY ? Math.max(20, Math.min(62, Math.floor(box.offsetTop))) : 62;
    const overlapH = Math.min(bh, 84);
    const w = bw + bleedX * 2;
    const h = canopyH + overlapH;
    const left = box.offsetLeft - bleedX;
    const top = box.offsetTop - canopyH;
    const r = Math.min(20, parseFloat(getComputedStyle(box).borderTopLeftRadius) || 12);

    m.layer.style.left = left + 'px';
    m.layer.style.top = top + 'px';
    m.layer.style.width = w + 'px';
    m.layer.style.height = h + 'px';
    m.stage.resize(w, h, bleedX, canopyH, bw, bh, r);
    return true;
  }

  function unmountBox(box) {
    const m = mounts.get(box);
    if (!m) return;
    if (m.ro) { try { m.ro.disconnect(); } catch (e) {} }
    if (m.onInput) {
      box.removeEventListener('input', m.onInput, true);
      box.removeEventListener('keyup', m.onInput, true);
      box.removeEventListener('paste', m.onInput, true);
      box.removeEventListener('cut', m.onInput, true);
      box.removeEventListener('compositionend', m.onInput, true);
    }
    if (m.layer) m.layer.remove();
    releaseHost(m.host);
    mounts.delete(box);
  }

  function unmountAllBoxes() {
    if (rafId) { cancelAnimationFrame(rafId); rafId = 0; }
    for (const box of [...mounts.keys()]) unmountBox(box);
    lastTs = 0;
  }

  function teardownLive() {
    unmountAllBoxes();
    restoreNativeEffects();
    if (scanTimer) { clearInterval(scanTimer); scanTimer = 0; }
    if (styleEl && styleEl.isConnected) styleEl.remove();
  }

  function anyTransitioning() {
    for (const m of mounts.values()) {
      if (m.stage.isTransitioning()) return true;
    }
    return false;
  }

  function needsAnimation() {
    if (!cfg || cfg.theme === 'off') return false;
    if (!cfg.particles && !cfg.rim && !cfg.idle_corners) return false;
    if (document.hidden || reducedMotion) return false;
    if (cfg.pause_unfocused && !document.hasFocus()) return false;
    // If particles & rim are off and only idle_corners is on, only run rAF while melting/blooming.
    if (!cfg.particles && !cfg.rim && !anyTransitioning()) return false;
    return true;
  }

  function syncBoxes() {
    if (!wantsActive(cfg) || !document.body) {
      teardownLive();
      return;
    }
    ensureStyle();
    const boxes = new Set(
      Array.from(document.querySelectorAll(INPUT)).filter((box) => !box.closest(FLOATING_COMPOSER))
    );
    syncNativeEffects(boxes, wantsHideNative(cfg));

    if (cfg.theme === 'off' || (!cfg.particles && !cfg.rim && !cfg.idle_corners)) {
      unmountAllBoxes();
      return;
    }

    const resolved = resolveTheme(cfg.theme);
    const dark = detectDark();

    for (const box of [...mounts.keys()]) {
      if (!boxes.has(box) || !box.isConnected) unmountBox(box);
    }

    for (const box of boxes) {
      let m = mounts.get(box);
      const host = box.parentElement;
      if (!host) continue;
      if (m && m.host !== host) {
        unmountBox(box);
        m = null;
      }
      if (!m) {
        retainHost(host);
        const layer = document.createElement('div');
        layer.className = LAYER;
        layer.setAttribute('data-agy-no-i18n', '');
        layer.setAttribute('aria-hidden', 'true');
        const canvas = document.createElement('canvas');
        layer.appendChild(canvas);
        // Append after box so bar.js's `box.previousElementSibling` check stays intact.
        host.appendChild(layer);
        const stage = createStage(canvas);
        stage.setIdleTarget(isBoxEmpty(box) ? 1 : 0, true);
        const onInput = () => {
          const empty = isBoxEmpty(box);
          stage.setIdleTarget(empty ? 1 : 0, reducedMotion);
          if (reducedMotion) stage.drawFrame(0, elapsedSec);
          else startLoop();
        };
        box.addEventListener('input', onInput, true);
        box.addEventListener('keyup', onInput, true);
        box.addEventListener('paste', onInput, true);
        box.addEventListener('cut', onInput, true);
        box.addEventListener('compositionend', onInput, true);

        const entry = { layer, host, stage, ro: null, onInput };
        if (typeof ResizeObserver === 'function') {
          entry.ro = new ResizeObserver(() => {
            layoutMount(box, entry);
            if (!needsAnimation()) entry.stage.drawFrame(0, elapsedSec);
          });
          entry.ro.observe(box);
          entry.ro.observe(host);
        }
        mounts.set(box, entry);
        m = entry;
      }
      m.stage.setLook(resolved, cfg.intensity, dark, cfg.particles, cfg.rim, cfg.idle_corners);
      m.stage.setIdleTarget(isBoxEmpty(box) ? 1 : 0, reducedMotion);
      layoutMount(box, m);
      if (!needsAnimation()) m.stage.drawFrame(0, elapsedSec);
    }
    if (needsAnimation()) startLoop();
    else if (rafId) { cancelAnimationFrame(rafId); rafId = 0; lastTs = 0; }
  }

  function tickLoop(ts) {
    rafId = 0;
    if (!needsAnimation()) return;

    const minFrameMs = (document.hasFocus() || anyTransitioning()) ? 1000 / 30 : 1000 / 12;
    if (lastTs && ts - lastTs < minFrameMs) {
      rafId = requestAnimationFrame(tickLoop);
      return;
    }
    const dt = lastTs ? Math.min(0.08, (ts - lastTs) / 1000) : 1 / 30;
    lastTs = ts;
    elapsedSec += dt;

    for (const m of mounts.values()) {
      m.stage.drawFrame(dt, elapsedSec);
    }
    if (needsAnimation()) {
      rafId = requestAnimationFrame(tickLoop);
    }
  }

  function startLoop() {
    if (!needsAnimation()) return;
    if (!rafId) {
      lastTs = 0;
      rafId = requestAnimationFrame(tickLoop);
    }
  }

  function onVisibility() {
    if (!needsAnimation()) {
      if (rafId) { cancelAnimationFrame(rafId); rafId = 0; }
      lastTs = 0;
    } else {
      startLoop();
    }
  }

  function onFocusChange() {
    if (!cfg || !cfg.pause_unfocused) return;
    if (needsAnimation()) {
      startLoop();
    } else if (rafId) {
      cancelAnimationFrame(rafId);
      rafId = 0;
      lastTs = 0;
    }
  }

  function onMotionChange(ev) {
    reducedMotion = !!(ev && ev.matches);
    if (reducedMotion) {
      if (rafId) { cancelAnimationFrame(rafId); rafId = 0; }
      for (const [box, m] of mounts.entries()) {
        m.stage.setIdleTarget(isBoxEmpty(box) ? 1 : 0, true);
        m.stage.drawFrame(0, elapsedSec);
      }
    } else {
      startLoop();
    }
  }

  let listenersBound = false;
  function bindLiveListeners() {
    if (listenersBound) return;
    listenersBound = true;
    document.addEventListener('visibilitychange', onVisibility);
    window.addEventListener('focus', onFocusChange);
    window.addEventListener('blur', onFocusChange);
    if (typeof matchMedia === 'function') {
      mqMotion = matchMedia('(prefers-reduced-motion: reduce)');
      reducedMotion = mqMotion.matches;
      if (mqMotion.addEventListener) mqMotion.addEventListener('change', onMotionChange);
    }
  }
  function unbindLiveListeners() {
    if (!listenersBound) return;
    listenersBound = false;
    document.removeEventListener('visibilitychange', onVisibility);
    window.removeEventListener('focus', onFocusChange);
    window.removeEventListener('blur', onFocusChange);
    if (mqMotion && mqMotion.removeEventListener) mqMotion.removeEventListener('change', onMotionChange);
    mqMotion = null;
  }

  function configure(raw) {
    hasConfigured = true;
    cfg = normCfg(raw);
    if (!wantsActive(cfg)) {
      teardownLive();
      return;
    }
    bindLiveListeners();
    if (document.body) {
      syncBoxes();
      startLoop();
    } else {
      document.addEventListener('DOMContentLoaded', () => { syncBoxes(); startLoop(); }, { once: true });
    }
    if (!scanTimer) {
      scanTimer = setInterval(syncBoxes, 1200);
    }
  }

  // ---------------------------------------------------------------- side-panel miniature preview
  const previews = new WeakMap();

  function previewInto(container, rawCfg, dark, opts) {
    if (!container) return { update() {}, setTyping() {}, resume() {}, pause() {}, destroy() {} };
    const existing = previews.get(container);
    if (existing) {
      existing.update(rawCfg, dark, opts);
      return existing;
    }

    const canvas = document.createElement('canvas');
    canvas.className = 'season-preview-canvas';
    container.replaceChildren(canvas);
    const stage = createStage(canvas);

    let pCfg = normCfg(rawCfg);
    let pDark = !!dark;
    let pTyping = !!(opts && opts.typing);
    let pRaf = 0;
    let pLast = 0;
    let pElapsed = 0;
    let destroyed = false;

    stage.setIdleTarget(pTyping ? 0 : 1, true);

    const getBoxGeom = () => {
      const box = (opts && opts.boxEl) || container.parentElement?.querySelector('.season-mock-box');
      const w = container.clientWidth || 300;
      const h = container.clientHeight || 118;
      if (box && box.offsetWidth > 20) {
        const cr = container.getBoundingClientRect();
        const br = box.getBoundingClientRect();
        const bx = br.left - cr.left;
        const by = br.top - cr.top;
        const bw = br.width;
        const bh = br.height;
        const r = Math.min(18, parseFloat(getComputedStyle(box).borderTopLeftRadius) || 12);
        return { w, h, bx, by, bw, bh, r };
      }
      return { w, h, bx: 14, by: Math.round(h * 0.52), bw: Math.max(80, w - 28), bh: 52, r: 12 };
    };

    const syncSize = () => {
      const g = getBoxGeom();
      stage.resize(g.w, g.h, g.bx, g.by, g.bw, g.bh, g.r);
    };

    const ro = typeof ResizeObserver === 'function' ? new ResizeObserver(() => {
      if (destroyed) return;
      syncSize();
      stage.drawFrame(0, pElapsed);
    }) : null;
    if (ro) ro.observe(container);

    const step = (ts) => {
      pRaf = 0;
      if (destroyed || pCfg.theme === 'off') return;
      if (document.hidden || container.offsetWidth === 0) {
        pLast = 0;
        return;
      }
      if (pLast && ts - pLast < 1000 / 30) {
        pRaf = requestAnimationFrame(step);
        return;
      }
      const dt = pLast ? Math.min(0.08, (ts - pLast) / 1000) : 1 / 30;
      pLast = ts;
      pElapsed += dt;
      stage.drawFrame(dt, pElapsed);
      if (pCfg.particles || pCfg.rim || stage.isTransitioning()) {
        pRaf = requestAnimationFrame(step);
      }
    };

    const kick = () => {
      const reduce = typeof matchMedia === 'function' && matchMedia('(prefers-reduced-motion: reduce)').matches;
      stage.drawFrame(0, pElapsed);
      if (!reduce && !pRaf && pCfg.theme !== 'off' && (pCfg.particles || pCfg.rim || stage.isTransitioning())) {
        pLast = 0;
        pRaf = requestAnimationFrame(step);
      }
    };

    const apply = (nextCfg, nextDark, nextOpts) => {
      pCfg = normCfg(nextCfg);
      pDark = !!nextDark;
      if (nextOpts && typeof nextOpts.typing === 'boolean') {
        pTyping = nextOpts.typing;
        stage.setIdleTarget(pTyping ? 0 : 1, false);
      }
      const resolved = resolveTheme(pCfg.theme);
      syncSize();
      stage.setLook(resolved, pCfg.intensity, pDark, pCfg.particles, pCfg.rim, pCfg.idle_corners);
      if (resolved === 'off' || (!pCfg.particles && !pCfg.rim && !pCfg.idle_corners)) {
        if (pRaf) { cancelAnimationFrame(pRaf); pRaf = 0; }
        stage.clear();
        return;
      }
      kick();
    };

    const onPreviewVis = () => {
      if (document.hidden) {
        if (pRaf) { cancelAnimationFrame(pRaf); pRaf = 0; }
        pLast = 0;
      } else if (!destroyed && pCfg.theme !== 'off' && container.offsetWidth > 0 && !pRaf) {
        kick();
      }
    };
    document.addEventListener('visibilitychange', onPreviewVis);

    const api = {
      update(nextCfg, nextDark, nextOpts) { if (!destroyed) apply(nextCfg, nextDark, nextOpts); },
      setTyping(isTyping) {
        if (destroyed) return;
        pTyping = !!isTyping;
        const reduce = typeof matchMedia === 'function' && matchMedia('(prefers-reduced-motion: reduce)').matches;
        stage.setIdleTarget(pTyping ? 0 : 1, reduce);
        kick();
      },
      resume() {
        if (!destroyed && pCfg.theme !== 'off' && !pRaf) {
          syncSize();
          kick();
        }
      },
      pause() {
        if (pRaf) { cancelAnimationFrame(pRaf); pRaf = 0; }
        pLast = 0;
      },
      destroy() {
        if (destroyed) return;
        destroyed = true;
        document.removeEventListener('visibilitychange', onPreviewVis);
        if (pRaf) { cancelAnimationFrame(pRaf); pRaf = 0; }
        if (ro) { try { ro.disconnect(); } catch (e) {} }
        canvas.remove();
        previews.delete(container);
      },
    };

    previews.set(container, api);
    apply(rawCfg, dark, opts);
    return api;
  }

  window.__agySeason = {
    THEMES,
    resolveTheme,
    configure,
    configured() { return hasConfigured; },
    previewInto,
    destroy() {
      teardownLive();
      unbindLiveListeners();
      hasConfigured = false;
      cfg = null;
      delete window.__agySeason;
    },
  };
})();
