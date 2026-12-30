// i18n/translator.js 跟着界面语言走、翻全菜单说明（v17）。参考 agy-zh-pack 的 tests/yield.test.mjs（MIT，见 i18n/LICENSE）。
// 不依赖任何包：node --test tests/translator.test.mjs
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

const read = (p) => readFileSync(new URL('../' + p, import.meta.url), 'utf8');
const SRC = read('i18n/translator.js');
const MAIN = { noMissing: true }; // 和 src/cdp.rs 的 MAIN_I18N_OPTS 一样
const FRAME = { noMissing: true, frame: true }; // SWARM_I18N_OPTS 里和语言有关的部分

const DICT = { Settings: '设置', Skill: '技能' };
const RULES = [['^(\\d+)h$', '$1小时'], ['^(\\d+) comments$', '$1 条评论']];
const TEXTS = ['Settings', 'Skill', '13h', '3 comments'];
const FULL = ['设置', '技能', '13小时', '3 条评论'];
const FILL = ['设置', 'Skill', '13小时', '3 条评论'];

// 假页面：几段文字 + 可以改的 <html lang>
function page(lang, texts, { opts = MAIN, dict = DICT } = {}) {
  let cb, onKey, filter;
  const el = { nodeType: 1, closest: () => null, matches: () => false, hasAttribute: () => false, getAttribute: () => null,
    setAttribute() {}, removeAttribute() {}, querySelectorAll: () => [] };
  const nodes = texts.map((s) => ({ nodeType: 3, nodeValue: s, parentElement: el, isConnected: true }));
  const asked = [];
  globalThis.window = { addEventListener(t, fn) { if (t === 'keydown') onKey = fn; }, removeEventListener() {}, __agyZhAsk: (x) => asked.push(x) };
  globalThis.NodeFilter = { SHOW_ELEMENT: 1, SHOW_TEXT: 4, FILTER_ACCEPT: 1, FILTER_REJECT: 2 };
  globalThis.MutationObserver = class { constructor(f) { cb = f; } observe(_, o) { filter = o.attributeFilter; } disconnect() {} };
  const html = { lang };
  globalThis.document = { documentElement: html, body: el, addEventListener() {},
    createTreeWalker: () => { let i = 0; return { nextNode: () => nodes[i++] || null }; } };
  const fn = new Function(SRC + '\nreturn agyI18n;')();
  fn(dict, RULES, opts);
  return {
    fn, asked, filter: () => filter, api: globalThis.window.__agyI18n,
    out: () => nodes.map((n) => n.nodeValue),
    setLang(l) { html.lang = l; cb([{ type: 'attributes', attributeName: 'lang', target: html }]); },
    press() { let stopped = false; onKey({ code: 'KeyE', ctrlKey: true, altKey: true, preventDefault() { stopped = true; }, stopPropagation() {} }); return stopped; },
  };
}

test('英文界面：和以前一样，整套翻译', () => {
  for (const l of ['en', 'en-US', '', undefined]) {
    const p = page(l, TEXTS);
    assert.equal(p.api.mode, 'full');
    assert.deepEqual(p.out(), FULL);
  }
});

test('官方中文界面：还是英文的用词典补，官方特意留英文的术语不翻；别的语言什么都不翻', () => {
  for (const l of ['zh-CN', 'zh-TW', 'zh']) {
    const p = page(l, TEXTS);
    assert.equal(p.api.mode, 'fill');
    assert.deepEqual(p.out(), FILL);
  }
  const ja = page('ja', TEXTS);
  assert.equal(ja.api.mode, 'none');
  assert.deepEqual(ja.out(), TEXTS);
});

test('内置词典有斜杠命令的说明，官方中文界面里也翻', () => {
  const dict = JSON.parse(read('i18n/zh-CN.json'));
  for (const t of ['Invoke a team of agents to autonomously tackle large projects.', 'Plan carefully before executing a task.', 'Run until the specified goal is completely finished.']) {
    assert.ok(dict[t], t);
    assert.equal(page('zh-CN', [t], { dict }).out()[0], dict[t]);
  }
});

test('在设置里换语言：不刷新页面，当场换；换回英文又整套翻译', () => {
  const p = page('en', TEXTS);
  assert.ok(p.filter().includes('lang'));
  p.setLang('zh-CN');
  assert.deepEqual(p.out(), FILL);
  p.setLang('ja');
  assert.deepEqual(p.out(), TEXTS, '恢复原文');
  p.setLang('en');
  assert.deepEqual(p.out(), FULL);
});

test('更新词典时保持当前语言的做法', () => {
  const p = page('zh-CN', TEXTS);
  p.fn({ Settings: '设定', Skill: '技能' }, [], MAIN);
  assert.deepEqual(p.out(), ['设定', 'Skill', '13h', '3 comments']);
});

test('临时切回英文：官方中文界面里不起作用、按键留给应用；临时英文时换成官方中文会取消暂停', () => {
  const p = page('zh-CN', TEXTS);
  assert.equal(p.press(), false);
  assert.equal(p.api.setPaused(true, true), false);
  assert.deepEqual(p.asked, []);
  assert.deepEqual(p.out(), FILL);
  const q = page('en', TEXTS);
  assert.equal(q.api.setPaused(true, true), true);
  assert.deepEqual(q.out(), TEXTS);
  q.setLang('zh-CN');
  assert.equal(q.api.paused, false);
  assert.deepEqual(q.out(), FILL);
});

test('Swarm 面板（frame）：官方没翻，一直整套翻译，不看界面语言', () => {
  for (const l of ['zh-CN', 'ja', 'en']) {
    const p = page(l, TEXTS, { opts: FRAME });
    assert.equal(p.api.mode, 'full');
    assert.deepEqual(p.out(), FULL);
  }
});

// ---------- 菜单说明：搜索时应用把说明截断、把匹配的字母单独高亮 ----------
function menu(parts, { lang = 'zh-CN', dict } = {}) {
  let cb;
  const attrs = {};
  const desc = { nodeType: 1, isConnected: true, matches: () => false, querySelectorAll: () => [], hasAttribute: (k) => k in attrs, getAttribute: (k) => attrs[k] ?? null,
    setAttribute(k, v) { attrs[k] = v; }, removeAttribute(k) { delete attrs[k]; }, closest: (q) => (q === '[data-testid="menu-option-description"]' ? desc : null) };
  let writes = [];
  const mk = (t) => { let v = t; return { nodeType: 3, parentElement: desc, isConnected: true, get nodeValue() { return v; }, set nodeValue(x) { v = x; writes.push(this); } }; };
  desc.nodes = parts.map(mk);
  const body = { nodeType: 1, closest: () => null, matches: () => false, hasAttribute: () => false, getAttribute: () => null, querySelectorAll: (q) => (/menu-option-desc|data-agy-desc/.test(q) ? [desc] : []) };
  globalThis.window = { addEventListener() {}, removeEventListener() {} };
  globalThis.NodeFilter = { SHOW_ELEMENT: 1, SHOW_TEXT: 4, FILTER_ACCEPT: 1, FILTER_REJECT: 2 };
  globalThis.MutationObserver = class { constructor(fn) { cb = fn; } observe() {} disconnect() {} };
  const styles = [];
  globalThis.document = { documentElement: { lang }, body, head: { appendChild: (x) => styles.push(x) }, addEventListener() {}, createElement: () => ({}), getElementById: (id) => styles.find((x) => x.id === id) || null,
    createTreeWalker: (root) => { let i = 0; return { nextNode: () => (root === desc ? desc.nodes[i++] : null) || null }; } };
  new Function(SRC + '\nreturn agyI18n;')()(dict, [], MAIN);
  const change = (p) => { desc.nodes = p.map(mk); cb([{ type: 'childList', target: desc, addedNodes: desc.nodes, removedNodes: [] }]); };
  change(parts);
  return { zh: () => attrs['data-agy-desc'] ?? null, texts: () => desc.nodes.map((n) => n.nodeValue), change, api: globalThis.window.__agyI18n, styles,
    settle: () => { const w = writes; writes = []; if (w.length) cb(w.map((n) => ({ type: 'characterData', target: n }))); return w.length; } };
}
const LONG = 'Scans for existing workflows, creates target SKILL.md files, and safely archives old workflow files.';
const MENU = { 'Invoke a team of agents to tackle large projects.': '调用一组智能体。', [LONG]: '扫描现有工作流。' };
const SPLIT = ['Invoke a team of agents to tackle large proje', 'c', 'ts.'];

test('菜单说明：高亮拆成几段、截断成后半句，都能找回整句；不动应用的文字节点', () => {
  const p = menu(SPLIT, { dict: MENU });
  assert.equal(p.zh(), '调用一组智能体。');
  assert.deepEqual(p.texts(), SPLIT);
  assert.equal(p.styles.length, 1);
  p.change(['\u2026' + LONG.slice(20, 30), LONG[30], LONG.slice(31)]);
  assert.equal(p.zh(), '扫描现有工作流。');
  p.change(['\u2026no such sentence in the dictionary at all.']);
  assert.equal(p.zh(), null, '查不到就去掉，不留上一条的译文');
  p.change(['\u2026files.']);
  assert.equal(p.zh(), null, '太短不猜');
});

test('菜单说明：没拆开的由普通翻译处理；搜索词删掉后盖上去的译文去掉', () => {
  const p = menu(SPLIT, { dict: MENU });
  p.change(['Invoke a team of agents to tackle large projects.']);
  assert.equal(p.zh(), null);
  assert.deepEqual(p.texts(), ['调用一组智能体。']);
});

// 假页面里改文字不会触发监听器，真页面会：把翻译器自己写的改动交回给它，看几轮之内能不能停下来
test('菜单说明：翻译器自己写的改动交回来以后会停下，不会来回改', () => {
  for (const parts of [['Invoke a team of agents to tackle large projects.'], SPLIT, ['Control a multiplexer. U', 's', 'e only when asked.']]) {
    const p = menu(parts, { dict: { ...MENU, s: '秒' } });
    let rounds = 0;
    while (p.settle()) assert.ok(++rounds < 5, '一直在改：' + parts.join('|'));
  }
});

test('菜单说明：高亮拆出来的一小段不单独翻', () => {
  const parts = ['Control a multiplexer. U', 's', 'e only when asked.'];
  const p = menu(parts, { dict: { ...MENU, s: '秒' } });
  assert.deepEqual(p.texts(), parts);
  assert.equal(p.zh(), null);
});

test('菜单说明：英文界面也翻；临时英文、别的语言时不盖', () => {
  const p = menu(SPLIT, { lang: 'en', dict: MENU });
  assert.equal(p.zh(), '调用一组智能体。');
  p.api.setPaused(true, true);
  assert.equal(p.zh(), null);
  p.api.setPaused(false, true);
  assert.equal(p.zh(), '调用一组智能体。');
  assert.equal(menu(SPLIT, { lang: 'ja', dict: MENU }).zh(), null);
});

// ---------- 插件市场（v18）：路径栏只在插件页里翻，超长的技能说明也翻 ----------
function crumb(pathname, text, dict = { Plugins: '插件', Gmail: '谷歌邮箱' }) {
  let cb;
  const mk = (tid) => {
    const el = { nodeType: 1, matches: () => false, hasAttribute: () => false, getAttribute: () => null, setAttribute() {}, removeAttribute() {}, querySelectorAll: () => [] };
    el.closest = (sel) => (tid && sel.includes(`[data-testid="${tid}"]`) ? el : null);
    return el;
  };
  globalThis.window = { addEventListener() {}, removeEventListener() {} };
  globalThis.NodeFilter = { SHOW_ELEMENT: 1, SHOW_TEXT: 4, FILTER_ACCEPT: 1, FILTER_REJECT: 2 };
  globalThis.MutationObserver = class { constructor(f) { cb = f; } observe() {} disconnect() {} };
  globalThis.document = { documentElement: {}, body: mk(null), addEventListener() {}, createTreeWalker: () => ({ nextNode: () => null }) };
  const loc = { pathname };
  new Function('location', SRC + '\nreturn agyI18n;')(loc)(dict, [], MAIN);
  const node = { nodeType: 3, nodeValue: text, parentElement: mk('breadcrumb-segment'), isConnected: true };
  const fire = () => cb([{ type: 'characterData', target: node }]);
  fire();
  return { node, loc, fire };
}

test('路径栏：插件页里翻，别的页面里的项目名、文件名不翻；换页面后马上按新地址判断', () => {
  assert.equal(crumb('/customizations/plugins', 'Plugins').node.nodeValue, '插件');
  const p = crumb('/c/1', 'Plugins');
  assert.equal(p.node.nodeValue, 'Plugins');
  p.loc.pathname = '/customizations/plugins/gmail';
  p.fire();
  assert.equal(p.node.nodeValue, '插件', '“不翻”的判断没有被记住 10 秒');
});

test('1000 到 1500 字的技能说明也翻，更长的不翻', () => {
  const long = 'Use this skill. ' + 'x'.repeat(1184);
  const tooLong = 'Use this skill. ' + 'x'.repeat(1584);
  const dict = { [long]: '使用此技能。', [tooLong]: '太长' };
  assert.equal(page('zh-CN', [long], { dict }).out()[0], '使用此技能。');
  assert.equal(page('zh-CN', [tooLong], { dict }).out()[0], tooLong);
});
