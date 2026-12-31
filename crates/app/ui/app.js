const $ = (id) => document.getElementById(id);
const send = (m) => window.ipc.postMessage(JSON.stringify(m));

/* ── 语言：简体中文和英文，由程序按系统语言定好 ── */
let EN = window.LANG === 'en';
let CHOICE = window.LANG_CHOICE || 'system';
let LOOK = window.LOOK || 'system';
const L = (zh, en) => (EN ? en : zh);
const nameOf = (x) => (EN ? x.name_en : x.name);
function applyLang() {
  document.documentElement.lang = EN ? 'en' : 'zh-CN';
  document.title = L('扫尾', 'Saowei');
}
applyLang();

/** 建一个元素。文字一律走 textContent，文件名里有什么都不会被当成网页代码。 */
function el(tag, props, ...kids) {
  const e = document.createElement(tag);
  for (const [k, v] of Object.entries(props || {})) {
    if (k.startsWith('on')) e.addEventListener(k.slice(2), v);
    else if (k in e && k !== 'role') e[k] = v;
    else e.setAttribute(k, v);
  }
  e.append(...kids.filter((x) => x !== null && x !== undefined));
  return e;
}

function size(b) {
  if (b >= 2 ** 30) return (b / 2 ** 30).toFixed(1) + 'G';
  if (b >= 2 ** 20) return Math.round(b / 2 ** 20) + 'M';
  return Math.round(b / 1024) + 'K';
}
function when(ts) {
  return new Date(ts * 1000).toLocaleString(EN ? 'en-US' : 'zh-CN', { month: 'numeric', day: 'numeric', hour: '2-digit', minute: '2-digit' });
}
function days(ts) {
  const h = (state.report.taken_at - ts) / 3600;
  if (h < 24) return L('今天', 'today');
  return L(`${Math.floor(h / 24)} 天`, `${Math.floor(h / 24)}d`);
}
const items = (n) => L(`${n} 项`, n === 1 ? '1 item' : `${n} items`);

const LEVEL = {
  get safe() { return L('放心清', 'Safe'); },
  get confirm() { return L('要你看', 'Review'); },
  get keep() { return L('只提示', 'Listed only'); },
};
const partName = (p) => ({ app: L('应用本身', 'The app'), data: L('数据', 'Data'), cache: L('缓存', 'Caches'), log: L('日志', 'Logs'), settings: L('设置', 'Settings'), startup: L('自动运行', 'Startup') })[p.kind];
const state = { report: null, growth: null, icons: {}, stash: [], log: [], auto: { on: false, allowed: false }, picked: new Set(), chosen: new Set(), apps: null, listed: new Map(), busy: true, stale: false, view: 'home' };

const describe = (r) => (EN ? `${r.why_en}${r.level === 'keep' ? ' ' : ' After cleaning: '}${r.effect_en}` : `${r.why}${r.level === 'keep' ? '' : '清掉后：'}${r.effect}`);
const idle = (i) => i.status.kind === 'ready' || i.status.kind === 'has_outcome';
/** 项目最近还在用、但能重新生成的：默认不勾，用户可以自己选。 */
const active = (i) => i.status.kind === 'active';
const cleanable = (i) => idle(i) || active(i);
const sum = (list, f) => list.reduce((n, i) => n + f(i), 0);
const free = (i) => i.reclaim;
const bytes = (i) => i.bytes;
const ruleOf = (i) => state.rules.get(i.rule);
const statusText = (s) => ({
  ready: L('可以清', 'Can be cleaned'), has_outcome: L('里面有成果', 'Holds your work'), active: L('最近用过', 'Used recently'), recent: L('最近还在用', 'Used recently'),
  in_use: L('有程序在用', 'In use by a program'), needs_quit: L(`退出 ${s.text} 后可清`, `Quit ${s.text} first`), protected: L(s.text?.zh, s.text?.en), keep: L('只提示', 'Listed only'), kept: L('你设了以后别清', 'You chose to never clean this'),
})[s.kind];

/** 上次的结果换成新的时，哪些带着勾。能不能放心清和上次一样的，留着用户的勾选；变了的，按新的默认。 */
function repick(items, before, kept) {
  const was = new Map(before.map((i) => [i.id, i.preselect]));
  return new Set(items.filter((i) => (was.get(i.id) === i.preselect ? kept.has(i.id) : i.preselect)).map((i) => i.id));
}

window.saowei = {
  receive(m) {
    if (m.type === 'report') {
      const fresh = m.growth !== undefined;
      const before = state.report?.items || [];
      // 原来是闲置的，后来变成在用：不能带着勾，要用户重新选。
      const chosen = new Set((state.report?.items || []).filter(active).map((i) => i.id));
      const were = new Set((state.report?.items || []).filter((i) => i.status.kind === 'kept').map((i) => i.id));
      state.report = m.data;
      state.rules = new Map(m.data.rules.map((r) => [r.id, r]));
      state.demo = m.demo;
      if (m.icons) Object.assign(state.icons, m.icons);
      if (fresh) {
        state.growth = m.growth;
        // 先看到的是上次的结果时，数字不再滚一遍，勾选也保留。
        state.count = !state.stale;
        state.picked = repick(m.data.items, state.stale ? before : [], state.picked);
        state.stale = !!m.old;
      }
      // 取消“以后别清”的，恢复成默认的勾选。
      m.data.items.filter((i) => were.has(i.id) && i.preselect).forEach((i) => state.picked.add(i.id));
      const alive = new Set(m.data.items.filter((i) => idle(i) || (active(i) && chosen.has(i.id))).map((i) => i.id));
      state.picked = new Set([...state.picked].filter((id) => alive.has(id)));
      state.busy = false;
      render();
      // 扫描完、清理完，占用跟着重新量。
      if (section() === 'agent' && !m.old) send({ cmd: 'usage' });
    } else if (m.type === 'stash') {
      state.stash = m.data;
      state.log = m.log;
      state.auto = m.auto;
      state.now = m.now;
      if (state.report || section() === 'settings') render();
    } else if (m.type === 'lang') {
      EN = m.lang === 'en';
      CHOICE = m.choice;
      applyLang();
      render();
    } else if (m.type === 'update') {
      state.checking = false;
      if (state.view === 'settings') render();
      showUpdate(m);
    } else if (m.type === 'autoupdate') {
      window.AUTO_UPDATE = m.on;
      if (section() === 'settings') render();
    } else if (m.type === 'updateready') {
      state.ready = m.latest;
      if (section() === 'settings') render();
    } else if (m.type === 'updating' || m.type === 'updatefailed') {
      state.step?.(m);
    } else if (m.type === 'look') {
      LOOK = m.value;
      render();
    } else if (m.type === 'toast') {
      toast(m.text);
    } else if (m.type === 'usage') {
      state.usage = m.data;
      if (section() === 'agent') render();
    } else if (m.type === 'apps') {
      state.apps = m.data;
      const have = new Set(m.data.flatMap((a) => ids(a.parts)));
      state.chosen = new Set([...state.chosen].filter((id) => have.has(id)));
      if (state.view === 'apps') render();
    } else if (m.type === 'appicons') {
      Object.assign(state.icons, m.data);
      if (state.view === 'apps') render();
    } else if (m.type === 'goto') {
      if (!$('dialog').open) go(m.view);
    } else if (m.type === 'progress') {
      state.step?.(m.data);
    } else if (m.type === 'cleaned') {
      // 让进度条走到头，再换成结果。
      setTimeout(() => showResult(m.data), 350);
    } else if (m.type === 'occupied') {
      askElsewhere(m.data);
    } else if (m.type === 'disk') {
      if (state.report) { state.report.disk_free = m.free; render(); }
    } else if (m.type === 'notice' || m.type === 'error') {
      state.busy = false;
      // 清理没能开始，把进度窗口收掉。
      if (state.step && m.type === 'error') { state.step = null; close(); }
      if (state.report) render();
      toast(m.text);
    }
  },
};
let toastTimer;
function toast(text) {
  $('toast').textContent = text;
  $('toast').classList.add('on');
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => $('toast').classList.remove('on'), 4500);
}
/** 已经有内容时照常显示，在后台更新；更新完才能清理，免得按旧的结果清错。 */
function scan() {
  if (state.report) state.stale = true; else state.busy = true;
  render();
  send({ cmd: 'scan' });
}

/* ── 图标和悬浮说明 ── */
/** 画一个图标。说明写在 tip 里，鼠标放上去或键盘选中时显示；第一行是名称。 */
function glyph(name, tip) {
  const ns = 'http://www.w3.org/2000/svg';
  const svg = document.createElementNS(ns, 'svg');
  svg.setAttribute('viewBox', '0 0 256 256');
  svg.setAttribute('class', 'glyph');
  for (const [tag, attrs] of ICONS[name]) {
    const n = document.createElementNS(ns, tag);
    Object.entries(attrs).forEach(([k, v]) => n.setAttribute(k, v));
    svg.append(n);
  }
  if (tip) {
    svg.dataset.tip = tip;
    svg.setAttribute('role', 'img');
    svg.setAttribute('aria-label', tip);
  } else svg.setAttribute('aria-hidden', 'true');
  return svg;
}
function button(name, tip, onclick, cls = '') {
  return el('button', { className: `ib ${cls}`, 'data-tip': tip, 'aria-label': tip, onclick }, glyph(name));
}
const tipBox = $('tip');
let tipTimer;
function showTip(t) {
  clearTimeout(tipTimer);
  tipTimer = setTimeout(() => {
    // 按钮已经收起来的，不再显示说明。
    if (!t.isConnected || !t.getClientRects().length) return;
    const [first, ...rest] = t.dataset.tip.split('\n');
    tipBox.replaceChildren(el('b', {}, first), ...rest.map((x) => el('span', {}, x)));
    // 弹窗打开时，说明要放进弹窗里才看得见。
    ($('dialog').open ? $('dialog') : document.body).append(tipBox);
    tipBox.classList.add('on');
    const r = t.getBoundingClientRect();
    const b = tipBox.getBoundingClientRect();
    const side = t.closest('aside');
    const x = side ? r.right + 8 : Math.min(Math.max(8, r.left + r.width / 2 - b.width / 2), innerWidth - b.width - 8);
    const below = r.bottom + 8 + b.height < innerHeight;
    const y = side ? Math.min(Math.max(8, r.top + r.height / 2 - b.height / 2), innerHeight - b.height - 8) : below ? r.bottom + 8 : r.top - b.height - 8;
    tipBox.style.transform = `translate(${x}px, ${y}px)`;
  }, 120);
}
function hideTip() {
  clearTimeout(tipTimer);
  tipBox.classList.remove('on');
}
for (const on of ['mouseover', 'focusin']) document.addEventListener(on, (e) => { const t = e.target.closest?.('[data-tip]'); t ? showTip(t) : hideTip(); });
for (const off of ['mouseleave', 'mousedown', 'focusout', 'scroll']) document.addEventListener(off, hideTip, true);

const RULE_ICON = [
  [/session|project$|-tmp/, 'file-clock'], [/transcript/, 'message-square'], [/history/, 'file-diff'], [/version|release|agent-old/, 'package'],
  [/log/, 'scroll-text'], [/upload/, 'paperclip'], [/image/, 'image'], [/audio/, 'mic'], [/worktree/, 'git-branch'], [/workspace/, 'folder-clock'],
  [/backup/, 'archive'], [/update|staging/, 'download'], [/trash/, 'trash-2'], [/index|cache|npm|npx|bun|pip|uv/, 'layers'],
  [/deps/, 'boxes'], [/test|playwright/, 'camera'], [/build/, 'hammer'], [/untracked/, 'folder-x'], [/data/, 'message-square'], [/runtime|vm|model/, 'cpu'],
];
const ruleIcon = (r) => (r.id === 'codex-session' ? 'message-square' : (RULE_ICON.find(([re]) => re.test(r.id)) || [0, 'folder'])[1]);
const STATUS_ICON = { has_outcome: 'star', active: 'clock', recent: 'clock', in_use: 'activity', needs_quit: 'power', protected: 'lock', keep: 'lock', kept: 'shield-check' };


/* ── 框架：左边选，右边看 ── */
const itemsOf = (agent) => state.report.items.filter((i) => ruleOf(i).agent === agent);
const agentSize = (id) => (id === 'workspace' ? sum(state.report.workspaces, bytes) : sum(itemsOf(id), bytes));
const agentName = (id) => { const a = state.report.agents.find((x) => x.id === id); return a ? nameOf(a) : id; };
const VIEW_ICON = { home: 'house', stash: 'archive', rules: 'book-open', settings: 'gear-six', workspace: 'folders', agent: 'robot', apps: 'squares-four', dev: 'terminal' };
/** 侧栏只有这几块，别的页面都属于其中一块。 */
const section = () => (state.view === 'log' ? 'settings' : ['home', 'apps', 'stash', 'rules', 'settings'].includes(state.view) ? state.view : 'agent');

function render() {
  hideTip();
  const at = $('main').dataset.view === state.view ? $('main').scrollTop : 0;
  renderSide();
  const v = state.view;
  const page = v === 'settings' ? settingsPage() : v === 'log' ? logPage() : v === 'apps' ? appsPage() : !state.report || state.busy ? waiting() : v === 'home' ? home() : v === 'stash' ? stashPage() : v === 'rules' ? rulesPage() : v === 'agent' ? agentsPage() : agentPage(v);
  $('main').replaceChildren(page);
  $('main').dataset.view = v;
  $('main').scrollTop = at;
  renderFoot();
  state.fresh = null;
}
function go(view) {
  state.view = view;
  // 每次打开都重新量，量好之前先显示上次的。
  if (view === 'agent' && state.report) send({ cmd: 'usage' });
  if (view === 'apps') send({ cmd: 'apps' });
  render();
}
function icon(id, tip) {
  const src = state.icons[id];
  if (!src) return glyph(VIEW_ICON[id] || 'code-xml', tip);
  const img = el('img', { className: 'app', src, alt: tip || '' });
  if (tip) img.dataset.tip = tip;
  return img;
}
function renderSide() {
  const row = (id, name) => el('button', { 'aria-current': section() === id ? 'page' : 'false', onclick: () => go(id) }, glyph(VIEW_ICON[id]), el('span', {}, name));
  $('side').replaceChildren(row('home', L('概览', 'Overview')), row('apps', L('应用', 'Apps')), row('agent', 'Agent'));
  $('side2').replaceChildren(row('stash', L('暂存', 'Held')), row('settings', L('设置', 'Settings')));
}
/** 从 Agent 页点进来的，标题左边有个返回。 */
const back = (to = 'agent') => button('chevron-left', L('返回', 'Back'), () => go(to));
function waiting() {
  return el('div', { className: 'empty', role: 'status', 'aria-label': L('正在扫描', 'Scanning') }, el('div', { className: 'wait' }, el('i')));
}

/** 正在更新，转着的图标。 */
const spinner = () => { const g = glyph('refresh-cw'); g.classList.add('spin'); return g; };

/* ── 概览：一个数字，一个按钮 ── */
function home() {
  const r = state.report;
  // 数字和弹窗用同一份名单：显示多少，点下去就清多少。
  const list = pickedHere();
  const sure = sum(list, free);
  const projects = sum(list.filter((i) => ruleOf(i).agent === 'workspace'), free);
  const used = r.disk_total - r.disk_free;
  const total = size(sure);
  const bar = (n) => { const i = el('i'); i.style.width = `${(n / (r.disk_total || 1)) * 100}%`; return i; };
  const chip = (name, value, tip) => el('span', { className: 'chip', 'data-tip': tip, tabIndex: 0, 'aria-label': `${tip} ${value}` }, glyph(name), value);
  const chips = [];
  if (r.blocked.length) {
    const text = L(`${r.blocked.length} 处没扫到`, `${r.blocked.length} not scanned`);
    chips.push(el('button', { className: 'chip warn', 'aria-label': text, 'data-tip': L('没有权限', 'No permission'), onclick: showBlocked }, glyph('lock'), text));
  }
  const link = (name, text, value, view) => el('button', { className: 'chip', onclick: () => go(view) }, glyph(name), `${text} ${size(value)}`);
  if (sure - projects > 0) chips.push(link('robot', 'Agent', sure - projects, 'agent'));
  if (projects > 0) chips.push(link('folders', L('项目', 'Projects'), projects, 'workspace'));
  const g = state.growth;
  if (g && Math.abs(g.free_change) > 100 * 2 ** 20) {
    const less = g.free_change < 0;
    chips.push(chip(less ? 'trending-down' : 'trending-up', size(Math.abs(g.free_change)),
      `${less ? L('可用空间少了', 'Less free space') : L('可用空间多了', 'More free space')}\n${L(`和 ${when(g.since)} 比`, `Compared with ${when(g.since)}`)}`));
  }
  const big = el('p', { className: 'big', 'data-tip': L('勾选的', 'Selected'), tabIndex: 0 }, total);
  if (state.count) {
    state.count = false;
    countUp(big, sure);
  }
  return el('div', { className: 'home' },
    r.inuse_unknown ? el('p', { className: 'soft' }, L('没查到哪些文件正在用，请重新扫描', 'Couldn\'t check which files are in use. Scan again')) : null,
    state.demo ? el('p', { className: 'soft' }, L('演示数据', 'Demo data')) : null,
    big,
    el('button', {
      className: 'round', disabled: !list.length || state.stale, onclick: confirmClean, 'aria-label': L(`清理 ${total}`, `Clean ${total}`),
      'data-tip': L(`清理 ${total}`, `Clean ${total}`),
    }, state.stale ? spinner() : glyph('brush-cleaning')),
    el('div', { className: 'meter', tabIndex: 0, 'data-tip': `${L(`磁盘可用 ${size(r.disk_free)}`, `${size(r.disk_free)} free`)}\n${L(`共 ${size(r.disk_total)}`, `of ${size(r.disk_total)}`)}` }, bar(Math.max(0, used - sure)), bar(sure)),
    el('div', { className: 'chips' }, ...chips),
    el('div', { className: 'tools' }, button('refresh-cw', L('重新扫描', 'Scan again'), scan)));
}
/** 没有权限、没扫到的位置，以及怎么打开。 */
function showBlocked() {
  const list = state.report.blocked;
  const privacy = list.some((b) => b.privacy);
  const name = (b) => ({ '~/Documents': L('文稿', 'Documents'), '~/Desktop': L('桌面', 'Desktop'), '~/Downloads': L('下载', 'Downloads') })[b.shown] || b.shown;
  dialog(el('h2', {}, L(`有 ${list.length} 个位置没有权限，没扫到`, `${list.length} ${list.length === 1 ? 'place' : 'places'} couldn't be scanned`)),
    el('ul', { className: 'places' }, ...list.map((b) => el('li', {}, glyph('folder'), el('span', { title: b.shown }, name(b)), el('span', { className: 'soft' }, b.privacy ? '' : L('文件夹自己不允许读取', "The folder's own permissions don't allow it"))))),
    privacy ? el('p', { className: 'soft' }, L('在系统设置里给扫尾打开权限，再重新打开扫尾。', 'Allow Saowei in System Settings, then reopen it.')) : null,
    el('div', { className: 'buttons' }, privacy ? el('button', { className: 'plain', onclick: close }, L('以后再说', 'Not now')) : null,
      privacy ? el('button', { className: 'main', onclick: () => { close(); send({ cmd: 'privacy' }); } }, L('打开系统设置', 'Open System Settings')) : el('button', { className: 'main', onclick: close }, L('好', 'OK'))));
}
/** 扫描完，数字从 0 滚到实际大小。 */
function countUp(node, to) {
  if (matchMedia('(prefers-reduced-motion: reduce)').matches) return;
  const start = performance.now();
  const step = (t) => {
    const k = Math.min(1, (t - start) / 700);
    node.textContent = size(to * (1 - (1 - k) ** 3));
    if (k < 1 && node.isConnected) requestAnimationFrame(step);
  };
  node.textContent = size(0);
  requestAnimationFrame(step);
}
/** 清理完成时画出来的对勾。 */
function doneMark() {
  const ns = 'http://www.w3.org/2000/svg';
  const svg = document.createElementNS(ns, 'svg');
  svg.setAttribute('viewBox', '0 0 52 52');
  svg.setAttribute('class', 'done');
  svg.setAttribute('aria-hidden', 'true');
  for (const [tag, attrs] of [['circle', { cx: 26, cy: 26, r: 23 }], ['path', { d: 'M15 27l8 8 14-16' }]]) {
    const n = document.createElementNS(ns, tag);
    Object.entries(attrs).forEach(([k, v]) => n.setAttribute(k, v));
    svg.append(n);
  }
  return svg;
}
function showUpdate(m) {
  if (!m.latest) return toast(L('没连上 GitHub，过一会儿再试', 'Couldn\'t reach GitHub. Try again later'));
  if (!m.newer) return toast(L(`已是最新版 ${m.now}`, `${m.now} is the latest version`));
  if ($('dialog').open) return toast(L(`有新版 ${m.latest}`, `Version ${m.latest} is available`));
  const note = el('p', { className: 'soft', role: 'status' }, L(`现在是 ${m.now}`, `You have ${m.now}`));
  const fill = el('i');
  const bar = el('div', { className: 'progress' }, fill);
  bar.style.visibility = 'hidden';
  const later = el('button', { className: 'plain', onclick: close }, L('以后再说', 'Not now'));
  const go = el('button', { className: 'main', onclick: () => {
    bar.style.visibility = '';
    later.disabled = go.disabled = true;
    note.textContent = L('正在下载…', 'Downloading…');
    // 有 step 时，按 Esc 关不掉窗口。
    state.step = (p) => {
      if (p.text !== undefined) {
        state.step = null;
        bar.style.visibility = 'hidden';
        note.textContent = p.text;
        later.disabled = false;
        go.replaceWith(el('button', { className: 'main', onclick: () => { close(); send({ cmd: 'download' }); } }, L('去下载页', 'Open download page')));
        return;
      }
      const all = p.part === undefined;
      note.textContent = all ? L('正在安装，马上重新打开…', 'Installing. Saowei will reopen…') : L(`正在下载 ${Math.round(p.part * 100)}%`, `Downloading ${Math.round(p.part * 100)}%`);
      fill.style.width = `${all ? 100 : p.part * 100}%`;
    };
    send({ cmd: 'install' });
  } }, L('更新', 'Update'));
  return dialog(el('h2', {}, L(`有新版 ${m.latest}`, `Version ${m.latest} is available`)), note, bar, el('div', { className: 'buttons' }, later, go));
}
/** 设置。语言的三个选项用各自的语言写，不管现在是什么语言都认得出。 */
function settingsPage() {
  const { on, allowed } = state.auto;
  const daily = L('每天自动清理', 'Daily cleaning');
  const lang = (value, text) => el('button', { 'aria-pressed': String(CHOICE === value), onclick: () => { if (CHOICE !== value) send({ cmd: 'lang', value }); } }, text);
  const look = (value, text) => el('button', { 'aria-pressed': String(LOOK === value), onclick: () => { if (LOOK !== value) send({ cmd: 'look', value }); } }, text);
  const row = (name, title, note, control) => el('div', { className: 'set' }, glyph(name), el('span', {}, title), el('span', { className: 'soft' }, note), control);
  return el('div', {},
    el('div', { className: 'head' }, glyph('gear-six'), el('h1', {}, L('设置', 'Settings'))),
    row('translate', EN ? 'Language 语言' : '语言 Language', '', el('span', { className: 'segments' }, lang('system', L('跟随系统', 'Follow macOS')), lang('zh', '简体中文'), lang('en', 'English'))),
    row('sun', L('外观', 'Appearance'), '', el('span', { className: 'segments' }, look('system', L('跟随系统', 'Follow macOS')), look('light', L('浅色', 'Light')), look('dark', L('深色', 'Dark')))),
    row('timer', daily, on || allowed ? '12:30' : L('先手动清理一次', 'Clean once by hand first'),
      el('button', { className: 'switch', role: 'switch', 'aria-checked': String(on), 'aria-label': daily, disabled: !allowed && !on, onclick: () => send({ cmd: 'auto', on: !on }) })),
    row('history', L('清理记录', 'Cleaning log'), state.log.length ? L(`上次 ${dayTime(state.log[0].at)}`, `Last: ${dayTime(state.log[0].at)}`) : L('还没有清理过', 'Nothing cleaned yet'),
      el('button', { className: 'plain', disabled: !state.log.length, onclick: () => go('log') }, L('查看', 'View'))),
    row('refresh-cw', L('自动更新', 'Automatic updates'), window.AUTO_UPDATE && state.ready ? L(`${state.ready} 已下好，退出后换上`, `${state.ready} will be installed when you quit`) : '',
      el('button', { className: 'switch', role: 'switch', 'aria-checked': String(!!window.AUTO_UPDATE), 'aria-label': L('自动更新', 'Automatic updates'), onclick: () => send({ cmd: 'autoupdate', on: !window.AUTO_UPDATE }) })),
    row('download', L('版本', 'Version'), window.VERSION || '',
      el('button', { className: 'plain', disabled: !!state.checking, onclick: () => { state.checking = true; render(); send({ cmd: 'update' }); } }, state.checking ? L('正在检查…', 'Checking…') : L('检查更新', 'Check for updates'))));
}
/* ── 一个 Agent、工作目录：都是一张列表。打勾就是清理，点一行就是展开看里面 ── */
/** 清单以外的占用：其他数据和应用本身。列出来，里面加起来才和外面的数字一样。 */
function restRows(id, u, mine) {
  const lock = () => glyph('lock', L('不清理', 'Not cleaned'));
  return [
    ['other', 'folder', L('其他数据', 'Other data'), L('设置、登录状态等还要用的', 'Settings, sign-ins and other things still needed'), u.data - sum(mine, bytes)],
    ['app', 'package', L('应用本身', 'The app'), L('要卸载，去“应用”页', 'To uninstall it, go to Apps'), u.app],
  ].filter(([, , , , n]) => n >= 2 ** 20)
    .map(([key, name, title, tip, n]) => branch(`${id}-${key}`, { list: [], icon: glyph(name), title, tip: `${title}\n${tip}`, total: n, marks: [lock()] }));
}
function agentPage(id) {
  const mine = itemsOf(id);
  const usage = state.usage?.find((u) => u.agent === id);
  const grew = state.growth?.agents[id] || 0;
  const projects = id === 'workspace';
  const rows = projects ? spaceRows(mySpaces(), mine, id)
    : state.report.rules.filter((r) => r.agent === id).map((rule) => ({ rule, list: mine.filter((i) => i.rule === rule.id) })).filter((g) => g.list.length)
      .sort(inOrder((g) => groupOf(g.list), (g) => shownSum(g.list), (g) => newestOf(g.list))).map(ruleRow);
  return el('div', {},
    el('div', { className: 'head' }, back(), icon(id), el('h1', {}, agentName(id)), el('span', { className: 'gap' }),
      grew > 100 * 2 ** 20 ? el('span', { className: 'chip', 'data-tip': `${L('新增', 'Added')}\n${L(`和 ${when(state.growth.since)} 比`, `Compared with ${when(state.growth.since)}`)}` }, glyph('trending-up'), size(grew)) : null,
      figure(L('能清', 'Cleanable'), sum(mine.filter(idle), free), 'can'),
      figure(L('一共', 'Total'), projects ? sum(mySpaces(), bytes) : usage ? usage.app + usage.data : sum(mine, bytes), '', projects ? L('包括你的代码', 'Including your code') : usage?.partial ? L('有的没权限读，实际更多', 'Some can\'t be read, so it\'s larger') : '')),
    hint(mine), ...rows, ...(usage ? restRows(id, usage, mine) : []));
}
const figure = (name, n, cls = '', tip = '') => el('span', tip ? { className: 'figure', 'data-tip': tip } : { className: 'figure' }, name, el('b', { className: cls }, size(n)));
/** 你自己的项目。Agent 自动建的工作区归那个 Agent，里面另有能清的才列在这里。 */
const mySpaces = () => { const has = new Set(itemsOf('workspace').map((i) => i.workspace)); return state.report.workspaces.filter((w) => !w.auto || has.has(w.path)); };
/* ── 排序：按大小或按时间，再点一次倒过来。所有列表共用一个选择 ── */
const sorting = { by: 'size', back: false };
/** 先比分组（能清的、最近用过的、不能清的），同组里再按选的方式排。 */
const inOrder = (group, amount, time) => (a, b) => {
  const bySize = amount(b) - amount(a);
  const byTime = time(a) - time(b);
  const main = sorting.by === 'time' ? byTime || bySize : bySize || byTime;
  return group(a) - group(b) || (sorting.back ? -main : main);
};
const groupOf = (list) => (list.some(idle) ? 0 : list.some(active) ? 1 : 2);
/** 一批内容最近一次改动。有能清的，只看能清的。 */
const newestOf = (list) => {
  const good = list.filter(idle);
  return (good.length ? good : list).reduce((n, i) => Math.max(n, i.newest), 0);
};
function sorter() {
  const one = (by, name, down, up) => {
    const on = sorting.by === by;
    const tip = `${name}\n${on && sorting.back ? up : down}`;
    return el('button', {
      className: 'sort', type: 'button', 'aria-pressed': String(on), 'aria-label': tip, 'data-tip': tip,
      onclick: (e) => { e.preventDefault(); if (on) sorting.back = !sorting.back; else { sorting.by = by; sorting.back = false; } render(); },
    }, name, on ? glyph(sorting.back ? 'arrow-up' : 'arrow-down') : null);
  };
  return el('span', { className: 'sorts', role: 'group', 'aria-label': L('排序', 'Sort') },
    one('time', L('时间', 'Time'), L('放得最久的在前', 'Longest untouched first'), L('最近动过的在前', 'Most recent first')),
    one('size', L('大小', 'Size'), L('大的在前', 'Largest first'), L('小的在前', 'Smallest first')));
}
/** 列表顶上的一行：全选和排序。 */
function hint(list) {
  const good = list.filter(idle);
  return el('div', { className: 'hint' }, good.length ? el('label', {}, check(good, L('全选', 'Select all'), list), L('全选', 'Select all')) : el('span'), el('span', { className: 'gap' }), sorter());
}
/**
 * 能展开的一行。左边打勾是清理，右边整行都是展开按钮。
 * 不能清的没有勾选框，颜色变淡，右边的小图标说明原因。
 */
/** 整行都不能清时，用文字写明最主要的原因。应用开着没有不写，只留小图标，悬停才说明。 */
function whyNot(list) {
  const by = new Map();
  list.forEach((i) => {
    const t = i.status.kind === 'protected' ? L('有要保留的内容', 'Has things to keep') : i.status.kind === 'kept' ? L('以后别清', 'Never clean') : ['in_use', 'needs_quit'].includes(i.status.kind) ? '' : statusText(i.status);
    by.set(t, (by.get(t) || 0) + i.bytes);
  });
  const top = [...by].sort((a, b) => b[1] - a[1])[0];
  return top && top[0] ? el('span', { className: 'why' }, top[0]) : null;
}
function branch(key, { list, guard, icon: lead, title, total, marks = [], date, tip, note, body }) {
  const open = state.listed.get(key);
  // 有闲置的，勾选框只管闲置的；整行都在用时，才管在用的。
  const rest = list.filter(idle);
  const good = rest.length ? rest : list.filter(active);
  const can = sum(good, free);
  const amount = `${L(`一共 ${size(total)}`, `${size(total)} in all`)}${good.length ? `\n${L(`能清 ${size(can)}`, `${size(can)} cleanable`)}` : ''}${good.length && !rest.length ? `\n${L('最近用过', 'Used recently')}` : ''}`;
  const empty = !list.length && !body;
  const label = typeof title === 'string' ? title : title.title;
  return el('div', { className: `space${open ? ' open' : ''}` },
    el('div', { className: `row${good.length ? '' : ' off'}` },
      good.length ? check(good, L(`清理 ${label}`, `Clean ${label}`), list) : el('span'),
      el('button', {
        className: 'fold', disabled: empty, 'aria-expanded': String(!!open), 'aria-label': `${label} ${amount}`,
        onclick: () => { state.listed.set(key, open ? 0 : 60); state.fresh = key; render(); },
      }, lead || el('span'), typeof title === 'string' ? el('span', tip ? { 'data-tip': tip } : {}, title) : title,
      el('span', { className: 'who' }, good.length ? null : whyNot(list), ...marks), el('span', { className: 'soft r' }, date || ''),
      el('span', { className: 'r', 'data-tip': amount }, good.length ? el('b', { className: rest.length ? 'can' : '' }, size(can)) : null),
      el('span', { className: 'r soft', 'data-tip': amount }, size(total)),
      empty ? el('span') : glyph(open ? 'chevron-down' : 'chevron-right')), guard || null),
    open && !empty ? el('div', { className: `inside${state.fresh === key ? ' fresh' : ''}` }, note ? el('p', { className: 'what' }, note) : null, ...[body ? body() : itemList(key, list)].flat()) : null);
}
/** “以后别清”的开关。id 是条目编号或工作目录的路径。 */
function shield(id, path) {
  const on = state.report.kept.includes(path);
  const above = !on && state.report.kept.some((k) => path.startsWith(`${k}/`));
  const tip = above ? L('所在的目录已设为别清', 'Its folder is set to never be cleaned')
    : on ? L('取消“以后别清”', 'Allow cleaning again') : L('以后别清', 'Never clean this');
  const b = button('shield-check', tip, () => (above ? toast(tip) : send({ cmd: 'keep', id, on: !on })), on || above ? 'on' : '');
  b.setAttribute('aria-pressed', String(on || above));
  return b;
}
/** 一类内容。 */
function ruleRow({ rule, list }) {
  const keep = rule.level === 'keep';
  const reasons = new Map();
  list.filter((i) => !cleanable(i) && i.status.kind !== 'keep').forEach((i) => {
    const t = i.status.kind === 'protected' ? L('有要保留的内容', 'Has things to keep') : statusText(i.status);
    if (!reasons.has(t)) reasons.set(t, { kind: i.status.kind, bytes: 0 });
    reasons.get(t).bytes += i.bytes;
  });
  const marks = [...reasons].filter(([, r]) => r.bytes >= 2 ** 20).map(([t, r]) => glyph(STATUS_ICON[r.kind], `${t}\n${size(r.bytes)}`));
  if (keep) marks.push(glyph('lock', L('只提示', 'Listed only')));
  if (rule.level === 'confirm') marks.unshift(glyph('eye', L('要你看', 'Review')));
  return branch(rule.id, { list, icon: glyph(ruleIcon(rule)), title: nameOf(rule), total: sum(list, bytes), marks, date: days(newestOf(list)), tip: `${nameOf(rule)}\n${describe(rule)}`, note: describe(rule) });
}
/** 勾上时选 list；取消时连 all 里别的也一起取消。 */
function check(list, label, all = list) {
  const on = list.filter((i) => state.picked.has(i.id)).length;
  const some = all.some((i) => state.picked.has(i.id));
  const c = el('input', {
    type: 'checkbox', checked: on > 0 && on === list.length, 'aria-label': label,
    onchange: (e) => {
      if (e.target.checked) list.forEach((i) => state.picked.add(i.id)); else all.forEach((i) => state.picked.delete(i.id));
      render();
    },
  });
  c.indeterminate = some && on < list.length;
  return c;
}
function more(key, n, rest) {
  const tip = `${L('再显示一些', 'Show more')}\n${L(`还有 ${rest} 项`, `${rest} more`)}`;
  return el('button', { className: 'more', 'data-tip': tip, 'aria-label': tip, onclick: () => { state.listed.set(key, n + 200); render(); } }, glyph('chevron-down'));
}
/** 列表里显示的大小：能清的显示能腾出多少，不能清的显示占多少。排序也按它。 */
const shownSize = (i) => (cleanable(i) ? i.reclaim : i.bytes);
/** 一整行显示的大小，和 branch 里写出来的数一致。 */
const shownSum = (list) => { const g = groupOf(list); return g === 2 ? sum(list, bytes) : sum(list.filter(g ? active : idle), free); };
/** root 是所在项目的路径，项目里面的条目只写项目之后的部分。 */
function itemList(key, list, root) {
  const n = state.listed.get(key) || 60;
  const sorted = [...list].sort(inOrder((i) => groupOf([i]), shownSize, (i) => i.newest));
  return el('div', { className: 'items' }, ...sorted.slice(0, n).map((i) => itemRow(i, root)), sorted.length > n ? more(key, n, sorted.length - n) : null);
}
/** 路径前半段淡，太长时从前半段省略；最后一段完整显示。 */
function pathText(shown, root) {
  const text = root && shown.startsWith(`${root}/`) ? shown.slice(root.length + 1) : shown;
  const cut = text.replace(/\/$/, '').lastIndexOf('/') + 1;
  return el('span', { className: 'path', title: shown }, el('span', { className: 'pre' }, text.slice(0, cut)), el('span', { className: 'name' }, text.slice(cut)));
}
function itemRow(i, root) {
  const s = STATUS_ICON[i.status.kind];
  const found = i.outcomes ? `\n${i.outcomes.sample.join('\n')}${i.outcomes.count > i.outcomes.sample.length ? `\n${L(`等 ${i.outcomes.count} 个`, `and more, ${i.outcomes.count} in all`)}` : ''}` : '';
  const shared = cleanable(i) && i.reclaim < i.bytes * 0.9
    ? L(`能腾出 ${size(i.reclaim)}\n占 ${size(i.bytes)}，有一部分和别处共享`, `Frees ${size(i.reclaim)}\nTakes ${size(i.bytes)}, partly shared with other files`) : '';
  const rule = ruleOf(i);
  return el('div', { className: `line${cleanable(i) ? '' : ' off'}` },
    cleanable(i) ? check([i], L(`清理 ${i.shown}`, `Clean ${i.shown}`)) : el('span'),
    pathText(i.shown, root),
    el('span', { className: 'who' }, root ? glyph(ruleIcon(rule), `${nameOf(rule)}\n${describe(rule)}`) : null, s && i.status.kind !== 'kept' ? glyph(s, statusText(i.status) + found) : null),
    el('span', { className: 'soft r', 'data-tip': L('多久没动', 'Last changed') }, days(i.newest)),
    el('span', shared ? { className: 'r', 'data-tip': shared } : { className: 'r' }, size(shownSize(i))),
    ruleOf(i).level === 'keep' ? el('span') : shield(i.id, i.path),
    button('folder-open', L('在访达中显示', 'Show in Finder'), () => send({ cmd: 'reveal', id: i.id })));
}

/* ── 工作目录：一个项目一行 ── */
function spaceRows(spaces, found, page) {
  const inside = new Map(spaces.map((w) => [w.path, []]));
  found.forEach((i) => inside.get(i.workspace)?.push(i));
  const rows = spaces.map((w) => ({ w, list: inside.get(w.path) }))
    .sort(inOrder((x) => groupOf(x.list), (x) => (groupOf(x.list) === 2 ? x.w.bytes : shownSum(x.list)), (x) => x.w.newest));
  const key = `spaces-${page}`;
  const n = state.listed.get(key) || 40;
  const out = rows.slice(0, n).map(({ w, list }) => {
    const id = `space-${w.path}`;
    const marks = w.agents.map((a) => icon(a, agentName(a)));
    if (w.auto) marks.unshift(glyph('folder-clock', L('自动建的工作区', 'Auto-created workspace')));
    return branch(id, { list, guard: shield(w.path, w.path), title: pathText(w.shown), total: w.bytes, marks, date: w.newest ? days(w.newest) : '', body: list.length ? () => itemList(id, list, w.shown) : null });
  });
  if (rows.length > n) out.push(more(key, n, rows.length - n));
  return out;
}

/* 当前页里选中的内容。概览页是全部，其他页只管自己这一页。 */
function pickedHere() {
  if (!state.report) return [];
  const all = state.report.items.filter((i) => state.picked.has(i.id) && cleanable(i));
  return ['home', 'agent'].includes(state.view) ? all : all.filter((i) => ruleOf(i).agent === state.view);
}
function renderFoot() {
  const apps = state.view === 'apps';
  const list = apps ? chosenParts() : !state.report || state.busy || ['home', 'stash', 'rules', 'settings', 'log'].includes(state.view) ? [] : pickedHere();
  $('clean').hidden = !list.length;
  $('clean').disabled = !apps && state.stale;
  if (!list.length) return;
  if (apps) {
    const text = size(sum(list, bytes));
    const whole = list.some((p) => p.kind === 'app');
    $('clean').replaceChildren(glyph(whole ? 'trash-2' : 'brush-cleaning'), `${whole ? L('卸载', 'Uninstall') : L('清数据', 'Clear data')} ${text}`);
    $('clean').dataset.tip = uninstallTitle();
    $('clean').setAttribute('aria-label', `${uninstallTitle()} ${text}`);
    return;
  }
  const total = size(sum(list, free));
  $('clean').replaceChildren(state.stale ? spinner() : glyph('brush-cleaning'), total);
  $('clean').dataset.tip = L(`清理 ${items(list.length)}`, `Clean ${items(list.length)}`);
  $('clean').setAttribute('aria-label', L(`清理勾选的 ${items(list.length)}，共 ${total}`, `Clean the ${items(list.length)} you checked, ${total}`));
}

/* ── 确认和结果 ── */
/**
 * 清理用的弹窗：确认、清理中、清完是同一个窗口，大小和位置都不变，只换内容。
 * 高度在确认时定下来，`first` 是清完后最多显示几行结果；不是确认时传 0。
 */
function cleanDialog(first, body, buttons) {
  dialog(el('div', { className: 'body' }, ...body.filter(Boolean)), buttons);
  const d = $('dialog');
  // 结果有几行，确认时就知道。按最多的情况留好高度，连同“没清掉的”三行。
  if (first) state.tall = Math.max(320 + 29 * Math.max(0, first - 2), d.offsetHeight);
  d.classList.add('steady');
  d.style.height = `${state.tall}px`;
}
function dialog(...kids) {
  $('dialog').classList.remove('steady');
  $('dialog').style.height = '';
  $('dialog').replaceChildren(...kids.filter(Boolean));
  if (!$('dialog').open) $('dialog').showModal();
  // 焦点放在“取消”上，不要一打开就圈住第一个勾选框。
  $('dialog').querySelector('.plain, .main')?.focus();
}
const close = () => $('dialog').close();

function confirmClean() {
  const list = pickedHere();
  const tree = (i) => i.rule.endsWith('worktree');
  const using = list.filter(active).length;
  const soon = list.filter((i) => !i.quarantine && !tree(i));
  const parts = [
    [L('暂存 3 天', 'Hold 3 days'), soon, L('可以放回', 'Can be put back')],
    [L('移除工作树', 'Remove worktrees'), list.filter(tree), L('分支保留', 'Branches are kept')],
    [L('移到暂存区', 'Hold until emptied'), list.filter((i) => i.quarantine), L('不会自动删除', 'Not deleted automatically')],
  ].filter(([, l]) => l.length);
  const found = sum(list, (i) => i.outcomes?.count || 0);
  const keep = el('input', { type: 'checkbox', checked: true });
  // 勾上"立刻删除"后，上面的说明和按钮跟着变。两种文字叠在同一格里，格子按大的算，窗口大小不会跳。
  const swaps = [];
  const swap = (a, b) => {
    const box = el('span', { className: 'swap' }, el('span', {}, a), el('span', { className: 'danger' }, b));
    swaps.push(box);
    return box;
  };
  const now = el('input', {
    type: 'checkbox', onchange: () => {
      swaps.forEach((x) => x.classList.toggle('on', now.checked));
      go.classList.toggle('bad', now.checked);
    },
  });
  const line = (l, d) => L(`${items(l.length)}，${size(sum(l, free))}，${d}`, `${items(l.length)}, ${size(sum(l, free))}. ${d}`);
  const rows = parts.map(([name, l, d]) => (l === soon
    ? [el('dt', {}, swap(name, L('立刻删除', 'Delete now'))), el('dd', {}, swap(line(l, d), line(l, L('不能放回', 'Can\'t be put back'))))]
    : [el('dt', {}, name), el('dd', {}, line(l, d))]));
  const total = size(sum(list, free));
  const go = el('button', {
        className: 'main', onclick: () => {
          showProgress(list.length, WORDS.clean());
          send({ cmd: 'clean', ids: list.map((i) => i.id), rescue: found > 0 && keep.checked, now: now.checked });
        },
      }, swap(L('清理', 'Clean'), L('删除', 'Delete')));
  cleanDialog(parts.length + 1 + (found ? 1 : 0), [
    el('h2', {}, L(`清理 ${items(list.length)}，共 ${total}`, `Clean ${items(list.length)}, ${total}`)),
    el('dl', {}, ...rows.flat()),
    using ? el('p', { className: 'note' }, L(`${using} 项最近用过，清掉要重新安装或打包`, `${items(using)} used recently. You will need to reinstall or rebuild`)) : null,
    found ? el('label', {}, keep, el('span', {}, L(`把 ${found} 个成果存到“扫尾存档”`, `Save ${found} files of your work to “Saowei Archive”`))) : null,
    soon.length ? el('label', {}, now, el('span', {}, L('立刻删除，不能恢复', 'Delete now. This can\'t be undone'))) : null,
  ], el('div', { className: 'buttons' },
      el('button', { className: 'plain', onclick: close }, L('取消', 'Cancel')),
      go));
}

/** 清理时的窗口：清到第几项、清了多少、正在清哪个。收到进度就更新，没收到时进度条上的光也一直在走。 */
/** 清理和卸载用同一套窗口，只有几个词不一样。 */
const WORDS = {
  clean: () => ({ icon: 'brush-cleaning', doing: L('正在清理', 'Cleaning'), so: L('已清 ', 'Cleaned '), done: L('清理完成', 'Cleaning finished'), none: L('这次没有清掉内容', 'Nothing was cleaned this time'), left: (n) => L(`有 ${n} 项没清`, `${items(n)} not cleaned`) }),
  uninstall: () => ({ icon: 'trash-2', doing: L('正在卸载', 'Uninstalling'), so: L('已移走 ', 'Removed '), done: L('卸载完成', 'Uninstalled'), none: L('没有卸载', 'Nothing was uninstalled'), left: (n) => L(`有 ${n} 项没移走`, `${items(n)} not removed`) }),
};
function showProgress(total, words) {
  state.words = words;
  const amount = el('b', {}, size(0));
  const count = el('span', { className: 'soft' }, L(`共 ${total} 项`, items(total)));
  const fill = el('i');
  const bar = el('div', { className: 'progress', role: 'progressbar', 'aria-label': L('清理进度', 'Cleaning progress'), 'aria-valuemin': '0', 'aria-valuemax': '100', 'aria-valuenow': '0' }, fill);
  const now = el('p', { className: 'at soft' }, L('正在检查文件是否被占用…', 'Checking for files in use…'));
  cleanDialog(0, [el('div', { className: 'working' }, glyph(words.icon), el('h2', {}, words.doing)),
    el('div', { className: 'tally' }, el('span', {}, words.so, amount), count), bar, now], null);
  state.step = (p) => {
    const percent = Math.round(p.part * 100);
    amount.textContent = size(p.cleaned);
    count.textContent = L(`${p.done} / ${p.total} 项`, `${p.done} of ${p.total}`);
    fill.style.width = `${percent}%`;
    bar.setAttribute('aria-valuenow', String(percent));
    now.replaceChildren(p.shown ? pathText(p.shown) : L('正在收尾…', 'Finishing…'));
  };
}
function showResult(s) {
  state.step = null;
  const words = state.words || WORDS.clean();
  const missed = s.lines.filter((l) => l.outcome.kind === 'skipped' || l.outcome.kind === 'failed');
  // 同一个原因的放在一起，原因只写一次。
  const whys = [...new Set(missed.map((l) => l.outcome.text))];
  const gained = s.free_after - s.free_before;
  const slow = s.deleted - gained > 200 * 2 ** 20 ? L('（空间可能过几分钟才全部放出来）', ' (it may take a few minutes to show)') : '';
  cleanDialog(0, [
    el('div', { className: 'working' }, missed.length < s.lines.length ? doneMark() : null, el('h2', {}, missed.length < s.lines.length ? words.done : words.none)),
    el('dl', {},
      ...(s.stashed ? [el('dt', {}, L('暂存 3 天', 'Held 3 days')), el('dd', {}, L(`${size(s.stashed)}`, `${size(s.stashed)}`))] : []),
      ...(s.quarantined ? [el('dt', {}, L('移到暂存区', 'Held until emptied')), el('dd', {}, L(`${size(s.quarantined)}`, `${size(s.quarantined)}`))] : []),
      ...(s.deleted ? [el('dt', {}, L('已删除', 'Deleted')), el('dd', {}, size(s.deleted))] : []),
      el('dt', {}, L('磁盘可用', 'Free space')), el('dd', {}, L(`${size(s.free_before)} 变为 ${size(s.free_after)}`, `${size(s.free_before)} to ${size(s.free_after)}`) + slow),
      ...(s.rescued ? [el('dt', {}, L('存出成果', 'Work saved')), el('dd', { className: 'row' }, L(`${s.rescued} 个`, `${s.rescued} files`), button('folder-open', L('在访达中显示', 'Show in Finder'), () => send({ cmd: 'reveal', id: 'archive' })))] : [])),
    missed.length ? el('p', { className: 'left' }, words.left(missed.length)) : null,
    missed.length ? el('ul', { className: 'missed', tabIndex: 0 }, ...whys.flatMap((w) => [el('li', { className: 'why' }, w), ...missed.filter((l) => l.outcome.text === w).slice(0, 100).map((l) => el('li', {}, pathText(l.shown)))])) : null,
  ], el('div', { className: 'buttons' }, el('button', { className: 'main', onclick: close }, L('好', 'OK'))));
}

/* ── 暂存区和清理记录 ── */
/** 同一次清理、同一类的放在一起。 */
function batches(list) {
  const map = new Map();
  list.forEach((e) => {
    const key = `${e.at}-${e.action || ''}-${e.rule}-${e.name}-${e.auto || ''}`;
    if (!map.has(key)) map.set(key, []);
    map.get(key).push(e);
  });
  return [...map].map(([key, all]) => ({ key, all, first: all[0], total: sum(all, bytes) }));
}
function left(e) {
  const h = Math.max(0, (e.expires - state.now) / 3600);
  if (h < 1) return L('即将删除', 'Deleted soon');
  return h < 24 ? L(`${Math.ceil(h)} 小时后删除`, `Deleted in ${Math.ceil(h)}h`) : L(`${Math.ceil(h / 24)} 天后删除`, `Deleted in ${Math.ceil(h / 24)}d`);
}
const ids = (list) => list.map((e) => e.id);
function pathList(key, list, tail) {
  const n = state.listed.get(key) || 0;
  if (!n) return null;
  return el('div', { className: `items${state.fresh === key ? ' fresh' : ''}` }, ...list.slice(0, n).map((e) => el('div', { className: 'line short' },
    el('span', { 'data-tip': e.biggest.length ? `${L('最大的文件', 'Largest files')}\n${e.biggest.join('\n')}` : L('没有文件', 'No files') }, glyph('folder')),
    pathText(e.from), el('span', { className: 'r' }, size(e.bytes)), tail(e))), list.length > n ? more(key, n, list.length - n) : null);
}
function group(key, g, middle, actions, tail) {
  const open = state.listed.get(key);
  const rule = state.rules.get(g.first.rule);
  return el('div', { className: `space${open ? ' open' : ''}` },
    el('div', { className: 'line batch' },
      glyph(rule ? ruleIcon(rule) : g.first.rule === 'app' ? 'squares-four' : 'folder', items(g.all.length)),
      el('span', { className: 'soft' }, when(g.first.at)), el('span', { className: 'what-it-is' }, el('span', {}, g.first.name), middle), el('span', { className: 'r' }, size(g.total)), ...actions,
      button(open ? 'chevron-down' : 'chevron-right', open ? L('收起', 'Collapse') : L(`展开 ${items(g.all.length)}`, `Show ${items(g.all.length)}`), () => { state.listed.set(key, open ? 0 : 60); state.fresh = key; render(); })),
    pathList(key, g.all, tail));
}
/** 空页面要写明是什么、什么时候会有内容，不能只放一个图标。 */
function nothing(name, text) {
  const [title, detail] = text.split('\n');
  return el('div', { className: 'blank' }, glyph(name), el('b', {}, title), el('span', {}, detail));
}
function confirmPurge(list, title) {
  dialog(el('h2', {}, title), el('p', {}, L('删除后不能恢复。', 'This can\'t be undone.')),
    el('div', { className: 'buttons' }, el('button', { className: 'plain', onclick: close }, L('取消', 'Cancel')),
      el('button', { className: 'main', onclick: () => { close(); send({ cmd: 'purge', ids: ids(list) }); } }, L('彻底删除', 'Delete for good'))));
}
/** 原来的位置已经有新内容，问要不要另存到别处。不会覆盖新的内容。 */
function askElsewhere(list) {
  dialog(el('h2', {}, L(`${items(list.length)}没放回，原位置已有新内容`, `${items(list.length)} not put back. Something new is there`)),
    el('ul', { className: 'places' }, ...list.map((x) => el('li', {}, glyph('folder'), pathText(x.from)))),
    el('div', { className: 'buttons' }, el('button', { className: 'plain', onclick: close }, L('留在暂存区', 'Keep in holding area')),
      el('button', { className: 'main', onclick: () => { close(); send({ cmd: 'saveas', ids: ids(list) }); } }, L('另存到…', 'Save to…'))));
}
function stashPage() {
  const list = state.stash;
  if (!list.length) return nothing('archive', L('暂存区是空的', 'The holding area is empty'));
  const soon = list.filter((e) => e.expires);
  const all = `${items(list.length)}${L('，', ', ')}${size(sum(list, bytes))}`;
  const some = `${items(soon.length)}${L('，', ', ')}${size(sum(soon, bytes))}`;
  const undo = L('放回原处', 'Put back');
  const gone = L('彻底删除', 'Delete for good');
  return el('div', {},
    el('div', { className: 'head' }, glyph('archive'), el('h1', {}, L('暂存区', 'Holding area')), el('span', { className: 'gap' }), el('span', { 'data-tip': L('占用空间', 'Size') }, size(sum(list, bytes))),
      soon.length ? button('timer', `${L('立刻删除', 'Delete now')}\n${L(`放心清的 ${some}`, `Safe items: ${some}`)}`, () => confirmPurge(soon, L(`立刻删除“放心清”的 ${some}`, `Delete the Safe items now: ${some}`)), 'danger') : null,
      button('trash-2', `${L('全部清空', 'Empty everything')}\n${all}`, () => confirmPurge(list, L(`彻底删除暂存区的全部 ${all}`, `Delete everything in the holding area: ${all}`)), 'danger')),
    ...batches(list).map((g) => group(`stash-${g.key}`, g,
      g.first.expires ? el('span', { className: 'soft' }, left(g.first)) : glyph('eye', L('不会自动删除', 'Not deleted automatically')),
      [button('undo-2', undo, () => send({ cmd: 'restore', ids: ids(g.all) })),
        button('trash-2', gone, () => confirmPurge(g.all, L(`彻底删除“${g.first.name}”${items(g.all.length)}，共 ${size(g.total)}`, `Delete “${g.first.name}” for good: ${items(g.all.length)}, ${size(g.total)}`)), 'danger')],
      (e) => button('undo-2', undo, () => send({ cmd: 'restore', ids: [e.id] })))));
}
const ACTION_ICON = { stashed: 'archive', restored: 'undo-2', deleted: 'trash-2', expired: 'timer', worktree_removed: 'git-branch' };
/** 今天、昨天写成字，更早的写日期。 */
function dayTime(ts) {
  const d = new Date(ts * 1000);
  const ago = Math.round((new Date().setHours(0, 0, 0, 0) - new Date(ts * 1000).setHours(0, 0, 0, 0)) / 864e5);
  const time = d.toLocaleTimeString(EN ? 'en-US' : 'zh-CN', { hour: '2-digit', minute: '2-digit' });
  return ago === 0 ? L(`今天 ${time}`, `Today ${time}`) : ago === 1 ? L(`昨天 ${time}`, `Yesterday ${time}`) : when(ts);
}
/** 点一行展开。 */
function foldRow(key, className, cells, body) {
  const open = state.listed.get(key);
  return el('div', { className: `space${open ? ' open' : ''}` },
    el('button', { className: `fold ${className}`, 'aria-expanded': String(!!open), onclick: () => { state.listed.set(key, open ? 0 : 60); state.fresh = key; render(); } },
      ...cells, glyph(open ? 'chevron-down' : 'chevron-right')),
    open ? body() : null);
}
/** 清理记录，从设置里进。一次操作一行，点开是哪几类，再点开是原来的位置。 */
function logPage() {
  const ops = new Map();
  state.log.forEach((e) => {
    const key = `log-${e.at}-${e.action}-${e.auto}`;
    if (!ops.has(key)) ops.set(key, []);
    ops.get(key).push(e);
  });
  const all = [...ops];
  const n = state.listed.get('log') || 40;
  const bySize = (list) => batches(list).sort((a, b) => b.total - a.total);
  const kinds = (key, list) => el('div', { className: `inside${state.fresh === key ? ' fresh' : ''}` }, ...bySize(list).map((g) => {
    const rule = state.rules?.get(g.first.rule);
    return foldRow(`${key}-${g.key}`, 'kind', [glyph(rule ? ruleIcon(rule) : g.first.rule === 'app' ? 'squares-four' : 'folder'), el('span', {}, g.first.name), el('span', { className: 'soft r' }, items(g.all.length)), el('span', { className: 'r' }, size(g.total))],
      () => pathList(`${key}-${g.key}`, g.all, (e) => el('span', { className: 'soft r' }, L(`${e.files} 个文件`, e.files === 1 ? '1 file' : `${e.files} files`))));
  }));
  return el('div', {},
    el('div', { className: 'head' }, back('settings'), glyph('history'), el('h1', {}, L('清理记录', 'Cleaning log'))),
    all.length ? null : el('p', { className: 'soft' }, L('还没有清理过', 'Nothing cleaned yet')),
    ...all.slice(0, n).map(([key, list]) => {
      const names = [...new Set(bySize(list).map((g) => g.first.name))];
      return foldRow(key, 'log', [glyph(ACTION_ICON[list[0].action] || 'check'), el('span', { className: 'soft' }, dayTime(list[0].at)),
        el('span', {}, list[0].label),
        el('span', { className: 'soft names' }, list[0].auto ? L('自动，', 'Automatic. ') : '', names.slice(0, 2).join(L('、', ', ')) + (names.length > 2 ? L(` 等 ${names.length} 类`, ` and ${names.length - 2} more`) : '')),
        el('span', { className: 'r' }, size(sum(list, bytes)))], () => kinds(key, list));
    }),
    all.length > n ? more('log', n, all.length - n) : null);
}

/* ── 应用：打勾就是卸载，点一行看它留下了什么 ── */
const chosenOf = (a) => a.parts.filter((p) => state.chosen.has(p.id));
const chosenParts = () => (state.apps || []).flatMap(chosenOf);
/** 上次用是多久以前。 */
function ago(ts) {
  if (!ts) return '';
  const d = Math.floor(((state.report?.taken_at ?? Date.now() / 1000) - ts) / 86400);
  if (d < 1) return L('今天', 'today');
  if (d < 60) return L(`${d} 天`, `${d}d`);
  return d < 365 ? L(`${Math.floor(d / 30)} 个月`, `${Math.floor(d / 30)}mo`) : L(`${Math.floor(d / 365)} 年`, `${Math.floor(d / 365)}y`);
}
function partCheck(list, label) {
  const on = list.filter((p) => state.chosen.has(p.id)).length;
  const c = el('input', { type: 'checkbox', checked: on === list.length, 'aria-label': label, onchange: () => { list.forEach((p) => (on ? state.chosen.delete(p.id) : state.chosen.add(p.id))); render(); } });
  c.indeterminate = on > 0 && on < list.length;
  return c;
}
function appsPage() {
  if (!state.apps) return waiting();
  if (!state.apps.length) return nothing('squares-four', L('没有找到应用', 'No apps found'));
  const hidden = state.apps.filter((a) => a.parts.some(sealed));
  const list = [...state.apps].sort(inOrder(() => 0, bytes, (a) => a.used || 0));
  return el('div', {},
    el('div', { className: 'head' }, glyph('squares-four'), el('h1', {}, L('应用', 'Apps')), el('span', { className: 'gap' }),
      hidden.length ? el('button', { className: 'chip warn', 'data-tip': L('没有权限', 'No permission'), onclick: () => showSealed(hidden) }, glyph('lock'), L(`${hidden.length} 个没读全`, `${hidden.length} not fully read`)) : null,
      figure(L('一共', 'Total'), sum(list, bytes))),
    el('div', { className: 'hint' }, el('span', { className: 'gap' }), sorter()), ...list.map(appRow));
}
/** 系统看管的数据，没有“完全磁盘访问权限”就读不到。 */
const sealed = (p) => p.partial && p.shown.startsWith('~/Library/Containers/');
function showSealed(list) {
  dialog(el('h2', {}, L(`有 ${list.length} 个应用的数据没有权限读`, `No permission to read the data of ${list.length === 1 ? '1 app' : `${list.length} apps`}`)),
    el('ul', { className: 'places' }, ...list.slice(0, 8).map((a) => el('li', {}, state.icons[a.id] ? el('img', { className: 'app', src: state.icons[a.id], alt: '' }) : glyph('squares-four'), el('span', {}, a.name)))),
    list.length > 8 ? el('p', { className: 'soft' }, L(`还有 ${list.length - 8} 个`, `${list.length - 8} more`)) : null,
    el('p', { className: 'soft' }, L('在系统设置里给扫尾打开“完全磁盘访问权限”，再重新打开扫尾。', 'Give Saowei Full Disk Access in System Settings, then reopen it.')),
    el('div', { className: 'buttons' }, el('button', { className: 'plain', onclick: close }, L('以后再说', 'Not now')),
      el('button', { className: 'main', onclick: () => { close(); send({ cmd: 'privacy', all: true }); } }, L('打开系统设置', 'Open System Settings'))));
}
function appRow(a) {
  const key = `app-${a.id}`;
  const open = state.listed.get(key);
  const less = a.parts.some((p) => p.partial);
  const src = state.icons[a.id];
  return el('div', { className: `space${open ? ' open' : ''}` },
    el('div', { className: 'row' },
      partCheck(a.parts, L(`卸载 ${a.name}`, `Uninstall ${a.name}`)),
      el('button', { className: 'fold apps', 'aria-expanded': String(!!open), 'aria-label': `${a.name} ${size(a.bytes)}`, onclick: () => { state.listed.set(key, open ? 0 : 1); state.fresh = key; render(); } },
        src ? el('img', { className: 'app', src, alt: '' }) : glyph('squares-four'), el('span', {}, a.name),
        el('span', { className: 'who' }, a.admin ? glyph('lock', L('卸载时要输入密码', 'Asks for your password')) : null),
        el('span', { className: 'soft r', 'data-tip': L('上次使用', 'Last used') }, ago(a.used)),
        el('b', less ? { className: 'r', 'data-tip': L('有的没权限读，实际更多', 'Some can\'t be read, so it\'s larger') } : { className: 'r' }, `${size(a.bytes)}${less ? '+' : ''}`), glyph(open ? 'chevron-down' : 'chevron-right'))),
    open ? el('div', { className: `inside${state.fresh === key ? ' fresh' : ''}` }, el('div', { className: 'items' }, ...a.parts.map((p) => el('div', { className: 'line part' },
      partCheck([p], `${partName(p)} ${p.shown}`), el('span', {}, partName(p)), pathText(p.shown), el('span', { className: 'r' }, `${size(p.bytes)}${p.partial ? '+' : ''}`),
      button('folder-open', L('在访达中显示', 'Show in Finder'), () => send({ cmd: 'reveal', id: p.id })))))) : null);
}
/** 连应用本身一起移走的才叫卸载；只勾了缓存、设置的，叫清理。 */
function uninstallTitle() {
  const picked = state.apps.filter((a) => chosenOf(a).length);
  const whole = picked.filter((a) => chosenOf(a).some((p) => p.kind === 'app')).length;
  const n = (k) => L(`${k} 个应用`, k === 1 ? '1 app' : `${k} apps`);
  if (!whole) return L(`清理 ${n(picked.length)}的数据`, `Clean the data of ${n(picked.length)}`);
  return L(`卸载 ${n(whole)}`, `Uninstall ${n(whole)}`) + (picked.length > whole ? L(`，清理 ${n(picked.length - whole)}的数据`, `, clean the data of ${n(picked.length - whole)}`) : '');
}
function confirmUninstall() {
  const picked = state.apps.filter((a) => chosenOf(a).length);
  const list = chosenParts();
  const now = el('input', { type: 'checkbox', onchange: () => { fate.classList.toggle('on', now.checked); verb.classList.toggle('on', now.checked); ok.classList.toggle('bad', now.checked); } });
  const swap = (a, b) => el('span', { className: 'swap' }, el('span', {}, a), el('span', { className: 'danger' }, b));
  const fate = swap(L('移到暂存区，可以放回', 'Moved to the holding area. Can be put back'), L('不能放回', 'Can\'t be put back'));
  const verb = swap(list.some((p) => p.kind === 'app') ? L('卸载', 'Uninstall') : L('清理', 'Clean'), L('删除', 'Delete'));
  const ok = el('button', { className: 'main', onclick: () => { showProgress(picked.length, WORDS.uninstall()); send({ cmd: 'uninstall', ids: ids(list), now: now.checked }); } }, verb);
  cleanDialog(2, [
    el('h2', {}, `${uninstallTitle()}${L('，共 ', ', ')}${size(sum(list, bytes))}`),
    el('dl', { className: 'apps' }, ...picked.slice(0, 8).flatMap((a) => [el('dt', {}, a.name), el('dd', {}, size(sum(chosenOf(a), bytes)))])),
    picked.length > 8 ? el('p', { className: 'soft' }, L(`还有 ${picked.length - 8} 个`, `${picked.length - 8} more`)) : null,
    el('p', { className: 'soft fate' }, fate),
    el('label', { className: 'plain-check' }, now, el('span', {}, L('立刻删除，不能恢复', 'Delete now. This can\'t be undone'))),
  ], el('div', { className: 'buttons' }, el('button', { className: 'plain', onclick: close }, L('取消', 'Cancel')), ok));
}

/* ── 清理清单：这一页是给人读的说明，保留文字 ── */
/** 占用页的勾选框：勾上时只选“放心清”的，“要你看”的要点进去自己选；取消时全部取消。 */
function safeCheck(agent, good) {
  const safe = good.filter((i) => i.preselect);
  const on = good.filter((i) => state.picked.has(i.id));
  if (!safe.length && !on.length) return el('span');
  const tip = L('只勾放心清的', 'Selects Safe items only');
  const c = el('input', {
    type: 'checkbox', checked: on.length > 0, 'aria-label': tip, 'data-tip': tip,
    onchange: () => {
      if (on.length) on.forEach((i) => state.picked.delete(i.id)); else safe.forEach((i) => state.picked.add(i.id));
      render();
    },
  });
  c.indeterminate = on.length > 0 && safe.some((i) => !state.picked.has(i.id));
  return c;
}
/** 这个 Agent 的数据最近一次改动。 */
const newestAll = (id) => itemsOf(id).reduce((n, i) => Math.max(n, i.newest), 0);
/** 每个 Agent 一行，项目和共用缓存也各是一行。条的长短可以互相比，点一行去看里面。 */
function agentsPage() {
  if (!state.usage) return waiting();
  const extra = [['workspace', sum(mySpaces(), bytes)], ['dev', agentSize('dev')]].filter(([, n]) => n > 0).map(([agent, data]) => ({ agent, app: 0, data, partial: false }));
  const list = [...state.usage, ...extra];
  const all = (u) => u.app + u.data;
  const most = Math.max(1, ...list.map(all));
  const canOf = (u) => Math.min(u.data, sum(itemsOf(u.agent).filter(idle), free));
  const time = (u) => (u.agent === 'workspace' ? Math.max(0, ...mySpaces().map((w) => w.newest)) : newestAll(u.agent));
  const rows = list.sort(inOrder(() => 0, all, time)).map((u) => {
    const good = itemsOf(u.agent).filter(cleanable);
    const can = canOf(u);
    const now = Math.min(u.data, sum(good.filter((i) => state.picked.has(i.id)), free));
    const part = (cls, n) => { const i = el('i', { className: cls }); i.style.width = `${(Math.max(0, n) / most) * 100}%`; return i; };
    const more = u.partial ? L('有的没权限读，实际更多', 'Some can\'t be read, so it\'s larger') : '';
    const text = can >= 2 ** 20 ? L(`能清 ${size(can)}`, `${size(can)} cleanable`) : '';
    const parts = [now ? L(`已选 ${size(now)}`, `${size(now)} selected`) : null, text, L(`数据 ${size(u.data)}`, `Data ${size(u.data)}`), u.app ? L(`应用 ${size(u.app)}`, `App ${size(u.app)}`) : null].filter(Boolean).join('\n');
    return el('div', { className: 'row' }, safeCheck(u.agent, good), el('button', { className: 'use', 'aria-label': `${agentName(u.agent)} ${size(all(u))} ${text}`, onclick: () => go(u.agent) },
      icon(u.agent), el('span', { className: 'about' }, el('span', { className: 'top' }, el('b', {}, agentName(u.agent)), el('span', { className: 'soft' }, text)),
        el('span', { className: 'bar', 'data-tip': parts }, part('now', now), part('can', can - now), part('data', u.data - Math.max(can, now)), part('app', u.app))),
      el('span', { className: 'soft when', 'data-tip': L('多久没动', 'Last changed') }, time(u) ? days(time(u)) : ''),
      el('span', more ? { className: 'r', 'data-tip': more } : { className: 'r' }, `${size(all(u))}${u.partial ? '+' : ''}`), glyph('chevron-right')));
  });
  return el('div', {},
    el('div', { className: 'head' }, glyph('robot'), el('h1', {}, 'Agent'), el('span', { className: 'gap' }), figure(L('能清', 'Cleanable'), sum(list, canOf), 'can'), figure(L('一共', 'Total'), sum(list, all))),
    el('div', { className: 'hint' }, el('span', { className: 'gap' }), sorter()),
    ...rows);
}
function rulesPage() {
  const { agents, rules } = state.report;
  const where = (r) => {
    if (r.kind === 'worktree') return L('各项目登记过的全部 Git 工作树', 'Every Git worktree registered in your projects');
    if (r.kind === 'untracked') return L('各项目里 50M 以上、没进 Git 的目录', 'Folders over 50M that are not in Git, in your projects');
    const paths = r.paths.join(L('、', ', '));
    if (r.kind === 'workspace') return L(`各项目里的 ${paths}`, `In each project: ${paths}`);
    const base = r.base.replace('{home}', '~').replace('{tmp}', '/private/tmp').replace('-{uid}', L('-用户编号', '-<user id>'));
    return L(`${base} 下的 ${paths}`, `In ${base}: ${paths}`);
  };
  return el('div', {}, el('div', { className: 'head' }, glyph('book-open'), el('h1', {}, L('清理清单', 'What gets cleaned'))),
    ...agents.map((a) => el('section', {}, el('h2', {}, nameOf(a)), ...rules.filter((r) => r.agent === a.id).map((r) =>
      el('div', { className: 'rule' }, el('h3', {}, nameOf(r), el('span', {}, LEVEL[r.level])), el('p', {}, describe(r)), el('p', {}, `${L('位置：', 'Where: ')}${where(r)}`))))));
}

/* ── 启动 ── */
document.querySelectorAll('.drag').forEach((d) => d.addEventListener('mousedown', (e) => { if (e.button === 0) send({ cmd: 'drag' }); }));
$('clean').addEventListener('click', () => (state.view === 'apps' ? confirmUninstall() : confirmClean()));
// 清理途中按 Esc 不关窗口，免得以为停了。
$('dialog').addEventListener('cancel', (e) => { if (state.step) e.preventDefault(); });
render();
if (window.UPDATED) toast(L(`已更新到 ${window.VERSION}`, `Updated to ${window.VERSION}`));
send({ cmd: 'scan' });
