const $ = (id) => document.getElementById(id);
const send = (m) => window.ipc.postMessage(JSON.stringify(m));

/* ── 语言：简体中文和英文，由程序按系统语言定好 ── */
let EN = window.LANG === 'en';
let CHOICE = window.LANG_CHOICE || 'system';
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
const state = { report: null, growth: null, icons: {}, stash: [], log: [], auto: { on: false, allowed: false }, picked: new Set(), listed: new Map(), busy: true, view: 'home' };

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
  ready: L('可以清', 'Can be cleaned'), has_outcome: L('里面有成果', 'Holds your work'), active: L('最近用过，默认不勾\n清完要重新安装或打包才能接着用', 'Used recently, not checked by default\nReinstall or rebuild afterwards to keep working'), recent: L('最近还在用', 'Used recently'),
  in_use: L('有程序在用', 'In use by a program'), needs_quit: L(`退出 ${s.text} 后可清`, `Quit ${s.text} first`), protected: s.text, keep: L('只提示', 'Listed only'), kept: L('你设了以后别清', 'You chose to never clean this'),
})[s.kind];

window.saowei = {
  receive(m) {
    if (m.type === 'report') {
      const fresh = m.growth !== undefined;
      // 原来是闲置的，后来变成在用：不能带着勾，要用户重新选。
      const chosen = new Set((state.report?.items || []).filter(active).map((i) => i.id));
      const were = new Set((state.report?.items || []).filter((i) => i.status.kind === 'kept').map((i) => i.id));
      state.report = m.data;
      state.rules = new Map(m.data.rules.map((r) => [r.id, r]));
      state.demo = m.demo;
      if (m.icons) state.icons = m.icons;
      if (fresh) {
        state.growth = m.growth;
        state.count = true;
        state.picked = new Set(m.data.items.filter((i) => i.preselect).map((i) => i.id));
      }
      // 取消“以后别清”的，恢复成默认的勾选。
      m.data.items.filter((i) => were.has(i.id) && i.preselect).forEach((i) => state.picked.add(i.id));
      const alive = new Set(m.data.items.filter((i) => idle(i) || (active(i) && chosen.has(i.id))).map((i) => i.id));
      state.picked = new Set([...state.picked].filter((id) => alive.has(id)));
      state.busy = false;
      render();
      // 扫描完、清理完，占用跟着重新量。
      if (state.view === 'usage') send({ cmd: 'usage' });
    } else if (m.type === 'stash') {
      state.stash = m.data;
      state.log = m.log;
      state.auto = m.auto;
      state.now = m.now;
      if (state.report) render();
    } else if (m.type === 'lang') {
      EN = m.lang === 'en';
      CHOICE = m.choice;
      applyLang();
      // 不能清的原因是内核按当时的语言写的，换语言后重新扫一遍。
      scan();
    } else if (m.type === 'toast') {
      toast(m.text);
    } else if (m.type === 'usage') {
      state.usage = m.data;
      if (state.view === 'usage') render();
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
function scan() {
  state.busy = true;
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
const VIEW_ICON = { home: 'house', stash: 'archive', log: 'history', rules: 'book-open', workspace: 'folders', usage: 'chart', dev: 'terminal' };

function render() {
  hideTip();
  const at = $('main').dataset.view === state.view ? $('main').scrollTop : 0;
  renderSide();
  const v = state.view;
  const page = !state.report || state.busy ? waiting() : v === 'home' ? home() : v === 'stash' ? stashPage() : v === 'log' ? logPage() : v === 'rules' ? rulesPage() : v === 'usage' ? usagePage() : agentPage(v);
  $('main').replaceChildren(page);
  $('main').dataset.view = v;
  $('main').scrollTop = at;
  renderFoot();
  state.fresh = null;
}
function go(view) {
  state.view = view;
  // 占用每次打开都重新量，量好之前先显示上次的。
  if (view === 'usage' && state.report) send({ cmd: 'usage' });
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
  const row = (id, tip) => el('button', { 'aria-current': state.view === id ? 'page' : 'false', 'data-tip': tip, 'aria-label': tip, onclick: () => go(id) }, icon(id));
  const kids = [row('home', L('概览', 'Overview'))];
  if (state.report) {
    const agents = state.report.agents.map((a) => ({ ...a, n: agentSize(a.id) })).filter((a) => a.n > 0);
    const line = (a) => row(a.id, `${nameOf(a)}\n${size(a.n)}`);
    const projects = agents.find((a) => a.id === 'workspace');
    if (projects) kids.push(line(projects));
    kids.push(row('usage', L('占用\n每个 Agent 一共占多少', 'Usage\nHow much each agent takes')));
    kids.push(el('hr'), ...agents.filter((a) => !['workspace', 'dev'].includes(a.id)).sort((a, b) => b.n - a.n).map(line));
    kids.push(...agents.filter((a) => a.id === 'dev').map(line));
  }
  const holding = L('暂存区', 'Holding area');
  $('side2').replaceChildren(
    row('stash', state.stash.length ? `${holding}\n${size(sum(state.stash, bytes))}` : holding),
    row('log', L('清理记录', 'Cleaning log')), row('rules', L('清理清单', 'What gets cleaned')));
  $('side').replaceChildren(...kids);
}
function waiting() {
  return el('div', { className: 'empty', role: 'status', 'aria-label': L('正在扫描', 'Scanning') }, el('div', { className: 'wait' }, el('i')));
}

/* ── 概览：一个数字，一个按钮 ── */
function home() {
  const r = state.report;
  const safe = sum(r.items.filter((i) => i.preselect), free);
  const look = sum(r.items.filter((i) => idle(i) && !i.preselect), free);
  const busy = sum(r.items.filter(active), free);
  const quit = r.items.filter((i) => i.status.kind === 'needs_quit');
  const apps = [...new Set(quit.map((i) => i.status.text))];
  const used = r.disk_total - r.disk_free;
  const list = pickedHere();
  const total = size(sum(list, free));
  const bar = (n) => { const i = el('i'); i.style.width = `${(n / (r.disk_total || 1)) * 100}%`; return i; };
  const chip = (name, value, tip) => el('span', { className: 'chip', 'data-tip': tip, tabIndex: 0, 'aria-label': `${tip} ${value}` }, glyph(name), value);
  const chips = [];
  if (r.blocked.length) {
    const text = L(`${r.blocked.length} 处没扫到`, `${r.blocked.length} not scanned`);
    chips.push(el('button', { className: 'chip warn', 'aria-label': text, 'data-tip': L('没有权限，里面的内容没算进来\n点一下看是哪里、怎么打开', 'No permission, so what is inside is not counted\nClick to see where and how to allow it'), onclick: showBlocked }, glyph('lock'), text));
  }
  if (look >= 2 ** 20) chips.push(chip('eye', size(look), L('要你看过再决定\n旧对话、旧图片等，默认不勾选', 'For you to review\nOld conversations, old images and the like. Not selected by default')));
  if (busy >= 2 ** 20) {
    const tip = L('最近还在用的项目里，能重新生成的依赖和缓存\n磁盘不够时，点进去自己勾', 'Dependencies and caches in projects you are using\nShort on space? Click to choose what to clean');
    chips.push(el('button', { className: 'chip', 'data-tip': tip, 'aria-label': `${tip} ${size(busy)}`, onclick: () => go('workspace') }, glyph('clock'), size(busy)));
  }
  if (quit.length) chips.push(chip('power', size(sum(quit, free)), `${L('退出应用后还能清', 'Cleanable after quitting apps')}\n${apps.join(L('、', ', '))}`));
  const g = state.growth;
  if (g && Math.abs(g.free_change) > 100 * 2 ** 20) {
    const less = g.free_change < 0;
    chips.push(chip(less ? 'trending-down' : 'trending-up', size(Math.abs(g.free_change)),
      `${less ? L('可用空间少了', 'Less free space') : L('可用空间多了', 'More free space')}\n${L(`和 ${when(g.since)} 比`, `Compared with ${when(g.since)}`)}`));
  }
  const { on, allowed } = state.auto;
  const big = el('p', { className: 'big', 'data-tip': L('现在可以放心清\n会重新生成，或已经没用的内容', 'Safe to clean now\nThings that rebuild themselves or are no longer used'), tabIndex: 0 }, size(safe));
  if (state.count) {
    state.count = false;
    countUp(big, safe);
  }
  const daily = L('每天自动清理', 'Daily cleaning');
  const dailyTip = allowed || on
    ? `${daily}${L('：', ': ')}${on ? L('已打开', 'on') : L('已关闭', 'off')}\n${L('中午 12:30 运行，只清放心清的内容，先暂存 3 天', 'Runs at 12:30. Cleans Safe items only and holds them for 3 days')}`
    : `${daily}${L('：还不能打开', ': not available yet')}\n${L('先手动清理一次，确认没有误删', 'Clean once by hand first and check nothing was removed by mistake')}`;
  return el('div', { className: 'home' },
    r.inuse_unknown ? el('p', { className: 'soft' }, L('没查到哪些文件正在用，这次都不能清，请重新扫描', "Couldn't tell which files are in use, so nothing can be cleaned. Scan again.")) : null,
    state.demo ? el('p', { className: 'soft' }, L('演示数据', 'Demo data')) : null,
    big,
    el('button', {
      className: 'round', disabled: !list.length, onclick: confirmClean, 'aria-label': L(`清理 ${total}`, `Clean ${total}`),
      'data-tip': `${L(`清理 ${total}`, `Clean ${total}`)}\n${L('点了先给你确认，不会马上清', 'You confirm first. Nothing is cleaned right away')}\n${L('清掉的在暂存区放 3 天，期间能放回原处', 'Cleaned items are held for 3 days and can be put back')}`,
    }, glyph('brush-cleaning')),
    el('div', { className: 'meter', tabIndex: 0, 'data-tip': `${L(`磁盘可用 ${size(r.disk_free)}`, `${size(r.disk_free)} free`)}\n${L(`共 ${size(r.disk_total)}，蓝色是可以放心清的部分`, `of ${size(r.disk_total)}. Blue is what's safe to clean`)}` }, bar(Math.max(0, used - safe)), bar(safe)),
    el('div', { className: 'chips' }, ...chips),
    el('div', { className: 'tools' }, button('refresh-cw', L('重新扫描', 'Scan again'), scan), button('translate', '语言\nLanguage', chooseLang),
      el('button', {
        className: 'ib toggle', 'aria-pressed': String(on), 'aria-label': daily, 'aria-disabled': String(!allowed && !on), 'data-tip': dailyTip,
        onclick: () => (allowed || on ? send({ cmd: 'auto', on: !on }) : toast(L('先手动清理一次，确认没有误删，再打开自动清理', 'Clean once by hand first and check nothing was removed by mistake. Then you can turn this on.'))),
      }, glyph('timer'))));
}
/** 没有权限、没扫到的位置，以及怎么打开。 */
function showBlocked() {
  const list = state.report.blocked;
  const privacy = list.some((b) => b.privacy);
  const name = (b) => ({ '~/Documents': L('文稿', 'Documents'), '~/Desktop': L('桌面', 'Desktop'), '~/Downloads': L('下载', 'Downloads') })[b.shown] || b.shown;
  dialog(el('h2', {}, L(`有 ${list.length} 个位置没有权限，没扫到`, `${list.length} ${list.length === 1 ? 'place' : 'places'} couldn't be scanned`)),
    el('ul', { className: 'places' }, ...list.map((b) => el('li', {}, glyph('folder'), el('span', { title: b.shown }, name(b)), el('span', { className: 'soft' }, b.privacy ? '' : L('文件夹自己不允许读取', "The folder's own permissions don't allow it"))))),
    privacy ? el('p', { className: 'soft' }, L('在系统设置里找到“扫尾”，打开这些文件夹的开关，然后退出扫尾再打开。', 'In System Settings, find Saowei and turn on these folders. Then quit Saowei and open it again.')) : null,
    el('div', { className: 'buttons' }, privacy ? el('button', { className: 'plain', onclick: close }, L('以后再说', 'Not now')) : null,
      privacy ? el('button', { className: 'main', onclick: () => { close(); send({ cmd: 'privacy' }); } }, L('打开系统设置', 'Open System Settings')) : el('button', { className: 'main', onclick: close }, L('好', 'OK'))));
}
/** 选语言。三个选项用各自的语言写，不管现在是什么语言都认得出。 */
function chooseLang() {
  const row = (value, text) => el('button', { className: 'choice', 'aria-pressed': String(CHOICE === value), onclick: () => { close(); if (CHOICE !== value) send({ cmd: 'lang', value }); } },
    el('span', {}, text), CHOICE === value ? glyph('check') : null);
  dialog(el('h2', {}, '语言 Language'), row('system', L('跟随系统', 'Follow macOS')), row('zh', '简体中文'), row('en', 'English'),
    el('div', { className: 'buttons' }, el('button', { className: 'plain', onclick: close }, L('取消', 'Cancel'))));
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

/* ── 一个 Agent、工作目录：都是一张列表。打勾就是清理，点一行就是展开看里面 ── */
function agentPage(id) {
  const spaces = state.report.workspaces.filter((w) => id === 'workspace' || w.agents.includes(id));
  const grew = state.growth?.agents[id] || 0;
  const mine = itemsOf(id);
  const inSpaces = (list) => { const paths = new Set(list.map((w) => w.path)); return state.report.items.filter((i) => paths.has(i.workspace)); };
  let all;
  let rows;
  let projects = null;
  let inside = 0;
  if (id === 'workspace') {
    all = inSpaces(spaces);
    rows = spaceRows(spaces, all, id);
  } else {
    rows = state.report.rules.filter((r) => r.agent === id).map((rule) => ({ rule, list: mine.filter((i) => i.rule === rule.id) })).filter((g) => g.list.length)
      .map((g) => ({ list: g.list, time: newestOf(g.list), node: () => ruleRow(g) }));
    // 自动建的工作区上面已经单独有一行，这里只列你自己的项目，同一项不出现两次。
    const own = spaces.filter((w) => !w.auto);
    const extra = inSpaces(own).filter((i) => ruleOf(i).agent !== id);
    if (own.length) {
      inside = sum(extra.filter(idle), free);
      projects = el('section', { className: 'apart' }, el('h2', {}, L('用过的项目', 'Projects it worked in')), el('p', { className: 'soft' }, L('这些是你的项目，不算在上面的总数里', 'These are your projects and are not part of the total above')), branch(`projects-${id}`, {
        date: days(newestOf(extra) || Math.max(...own.map((w) => w.newest))),
        list: extra, icon: glyph('folders'), title: L(`${own.length} 个项目`, own.length === 1 ? '1 project' : `${own.length} projects`), total: sum(own, bytes),
        note: L('这个 Agent 干过活的项目，里面能清的依赖、缓存、测试产物。', 'Projects this agent worked in, and the dependencies, caches and test output that can be cleaned there.'),
        body: () => spaceRows(own, extra, id),
      }));
    }
    rows = rows.sort(inOrder((g) => groupOf(g.list), (g) => shownSum(g.list), (g) => g.time)).map((g) => g.node());
    all = mine;
  }
  return el('div', {},
    el('div', { className: 'head' }, icon(id), el('h1', {}, agentName(id)), el('span', { className: 'gap' }),
      grew > 100 * 2 ** 20 ? el('span', { className: 'chip', 'data-tip': `${L('新增', 'Added')}\n${L(`和 ${when(state.growth.since)} 比`, `Compared with ${when(state.growth.since)}`)}` }, glyph('trending-up'), size(grew)) : null,
      inside >= 2 ** 20 ? el('button', {
        className: 'chip', 'data-tip': L('用过的项目里还能清这么多\n点一下去看', 'Also cleanable in the projects it worked in\nClick to see them'), 'aria-label': L(`用过的项目里还能清 ${size(inside)}`, `${size(inside)} cleanable in its projects`),
        onclick: () => { state.listed.set(`projects-${id}`, 60); render(); document.querySelector('.apart')?.scrollIntoView({ behavior: 'smooth', block: 'start' }); },
      }, glyph('folders'), size(inside)) : null,
      el('span', { className: 'figure' }, L('能清', 'Cleanable'), el('b', { className: 'can' }, size(sum(all.filter(idle), free)))),
      el('span', { className: 'figure', 'data-tip': id === 'workspace' ? L('下面每个项目加起来，包括你的代码', 'All the projects below added up, including your code') : L('下面每一行加起来\n加上应用本身和其他数据，在“占用”页', 'All the rows below added up\nThe app itself and other data are on the Usage page') }, L('一共', 'Total'), el('b', {}, size(id === 'workspace' ? agentSize(id) : sum(all, bytes))))),
    hint(all), ...rows, projects);
}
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
    const tip = `${name}\n${on && sorting.back ? up : down}${on ? `\n${L('再点一次倒过来', 'Click again to reverse')}` : ''}`;
    return el('button', {
      className: 'sort', type: 'button', 'aria-pressed': String(on), 'aria-label': tip, 'data-tip': tip,
      onclick: (e) => { e.preventDefault(); if (on) sorting.back = !sorting.back; else { sorting.by = by; sorting.back = false; } render(); },
    }, name, on ? glyph(sorting.back ? 'arrow-up' : 'arrow-down') : null);
  };
  return el('span', { className: 'sorts', role: 'group', 'aria-label': L('排序', 'Sort') },
    one('time', L('时间', 'Time'), L('放得最久的在前', 'Longest untouched first'), L('最近动过的在前', 'Most recent first')),
    one('size', L('大小', 'Size'), L('大的在前', 'Largest first'), L('小的在前', 'Smallest first')));
}
/** 列表顶上的一行：全选框，加一句话说明怎么用。 */
function hint(list) {
  const good = list.filter(idle);
  const picked = size(sum(pickedHere(), free));
  if (!good.length && list.some(active)) return el('div', { className: 'hint' }, el('span'), L('这些项目最近都用过，默认不勾', 'All of these were used recently, so none are checked'), el('span', { className: 'gap' }), L(`已选 ${picked}`, `${picked} selected`), sorter());
  if (!good.length) return el('div', { className: 'hint' }, el('span'), L('现在没有能清的，点一行可以看里面', 'Nothing can be cleaned right now. Click a row to look inside'), el('span', { className: 'gap' }), sorter());
  return el('div', { className: 'hint' }, el('label', {}, check(good, L('全选\n不包括最近用过的项目', 'Select all\nExcept recently used projects'), list), L('打勾的会被清理，点一行看里面有什么', 'Checked rows will be cleaned. Click a row to look inside')),
    el('span', { className: 'gap' }), L(`已选 ${picked}`, `${picked} selected`), sorter());
}
/**
 * 能展开的一行。左边打勾是清理，右边整行都是展开按钮。
 * 不能清的没有勾选框，颜色变淡，右边的小图标说明原因。
 */
/** 整行都不能清时，用文字写明最主要的原因，不让人猜灰色是什么意思。 */
function whyNot(list) {
  const by = new Map();
  list.forEach((i) => {
    const t = i.status.kind === 'protected' ? L('有要保留的内容', 'Has things to keep') : i.status.kind === 'kept' ? L('以后别清', 'Never clean') : statusText(i.status);
    by.set(t, (by.get(t) || 0) + i.bytes);
  });
  const top = [...by].sort((a, b) => b[1] - a[1])[0];
  return top ? el('span', { className: 'why' }, top[0]) : null;
}
function branch(key, { list, guard, icon: lead, title, total, marks = [], date, tip, note, body }) {
  const open = state.listed.get(key);
  // 有闲置的，勾选框只管闲置的；整行都在用时，才管在用的。
  const rest = list.filter(idle);
  const good = rest.length ? rest : list.filter(active);
  const can = sum(good, free);
  const amount = `${L(`一共 ${size(total)}`, `${size(total)} in all`)}${good.length ? `\n${L(`能清 ${size(can)}`, `${size(can)} cleanable`)}` : ''}${good.length && !rest.length ? `\n${L('最近用过，默认不勾', 'Used recently, not checked by default')}` : ''}`;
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
  const tip = above ? L('所在的目录设了以后别清', 'Its folder is set to never be cleaned')
    : on ? L('已设为以后别清\n点一下取消', 'Never cleaned\nClick to undo') : L('以后别清\n手动和自动清理都不会动它', 'Never clean this\nNeither you nor daily cleaning will touch it');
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
  if (keep) marks.push(glyph('lock', L('只提示，扫尾不会动它', 'Listed only. Saowei never touches it')));
  if (rule.level === 'confirm') marks.unshift(glyph('eye', L('要你看过再决定\n可能还有用，默认不勾', 'For you to review\nMay still be useful. Not checked by default')));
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
    if (w.auto) marks.unshift(glyph('folder-clock', L('自动建的工作区\n为某次对话临时建的', 'Auto-created workspace\nMade for a single conversation')));
    return branch(id, { list, guard: shield(w.path, w.path), title: pathText(w.shown), total: w.bytes, marks, date: w.newest ? days(w.newest) : '', body: list.length ? () => itemList(id, list, w.shown) : null });
  });
  if (rows.length > n) out.push(more(key, n, rows.length - n));
  return out;
}

/* 当前页里选中的内容。概览页是全部，其他页只管自己这一页。 */
function pickedHere() {
  if (!state.report) return [];
  const all = state.report.items.filter((i) => state.picked.has(i.id) && cleanable(i));
  if (state.view === 'home') return all;
  if (state.view === 'usage') {
    const shown = new Set((state.usage || []).map((u) => u.agent));
    return all.filter((i) => shown.has(ruleOf(i).agent));
  }
  const mine = new Set(state.report.workspaces.filter((w) => state.view === 'workspace' || w.agents.includes(state.view)).map((w) => w.path));
  return all.filter((i) => ruleOf(i).agent === state.view || mine.has(i.workspace));
}
function renderFoot() {
  const list = state.report && !state.busy && !['home', 'stash', 'log', 'rules'].includes(state.view) ? pickedHere() : [];
  $('clean').hidden = !list.length;
  if (!list.length) return;
  const total = size(sum(list, free));
  $('clean').replaceChildren(glyph('brush-cleaning'), total);
  $('clean').dataset.tip = `${L(`清理勾选的 ${items(list.length)}`, `Clean the ${items(list.length)} you checked`)}\n${L('点了先给你确认，不会马上清', 'You confirm first. Nothing is cleaned right away')}\n${L('清掉的先放进暂存区，能放回原处', 'Cleaned items go to the holding area and can be put back')}`;
  $('clean').setAttribute('aria-label', L(`清理勾选的 ${items(list.length)}，共 ${total}`, `Clean the ${items(list.length)} you checked, ${total}`));
}

/* ── 确认和结果 ── */
/**
 * 清理用的弹窗：确认、清理中、清完是同一个窗口，大小和位置都不变，只换内容。
 * 高度在确认时定下来；后面的内容放不下，就在中间滚动。
 */
function cleanDialog(first, body, buttons) {
  dialog(el('div', { className: 'body' }, ...body.filter(Boolean)), buttons);
  const d = $('dialog');
  if (first) state.tall = Math.max(212, d.offsetHeight);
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
    [L('暂存 3 天', 'Hold 3 days'), soon, L('期间能放回，到期自动删除。', 'Can be put back until then.')],
    [L('移除工作树', 'Remove worktrees'), list.filter(tree), L('目录删掉，分支保留，能重新检出。', 'The folder is removed and the branch is kept, so you can check it out again.')],
    [L('移到暂存区', 'Hold until emptied'), list.filter((i) => i.quarantine), L('一直留着，直到你自己清空。', 'They stay until you empty the holding area yourself.')],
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
  const line = (l, d) => L(`${items(l.length)}，${size(sum(l, free))}。${d}`, `${items(l.length)}, ${size(sum(l, free))}. ${d}`);
  const rows = parts.map(([name, l, d]) => (l === soon
    ? [el('dt', {}, swap(name, L('立刻删除', 'Delete now'))), el('dd', {}, swap(line(l, d), line(l, L('马上腾出空间，不能放回。', "Can't be put back."))))]
    : [el('dt', {}, name), el('dd', {}, line(l, d))]));
  const total = size(sum(list, free));
  const go = el('button', {
        className: 'main', onclick: () => {
          showProgress(list.length);
          send({ cmd: 'clean', ids: list.map((i) => i.id), rescue: found > 0 && keep.checked, now: now.checked });
        },
      }, swap(L('清理', 'Clean'), L('删除', 'Delete')));
  cleanDialog(true, [
    el('h2', {}, L(`清理 ${items(list.length)}，共 ${total}`, `Clean ${items(list.length)}, ${total}`)),
    el('dl', {}, ...rows.flat()),
    using ? el('p', { className: 'note' }, L(`有 ${using} 项在最近还在用的项目里。先停掉正在跑的服务；清完要重新安装或打包，才能接着用。`, `${items(using)} in projects you are using. Stop running dev servers first. Reinstall or rebuild afterwards to keep working.`)) : null,
    found ? el('label', {}, keep, el('span', {}, L(`先把里面的 ${found} 个成果（报告、视频、文档）复制到“扫尾存档”文件夹`, `First copy the ${found} files of your work inside (reports, videos, documents) to the “Saowei Archive” folder`))) : null,
    soon.length ? el('label', {}, now, el('span', {}, L('急着用空间：不留 3 天，立刻删除，不能恢复', "Delete right away to free the space now. This can't be undone"))) : null,
  ], el('div', { className: 'buttons' },
      el('button', { className: 'plain', onclick: close }, L('取消', 'Cancel')),
      go));
}

/** 清理时的窗口：清到第几项、清了多少、正在清哪个。收到进度就更新，没收到时进度条上的光也一直在走。 */
function showProgress(total) {
  const amount = el('b', {}, size(0));
  const count = el('span', { className: 'soft' }, L(`共 ${total} 项`, items(total)));
  const fill = el('i');
  const bar = el('div', { className: 'progress', role: 'progressbar', 'aria-label': L('清理进度', 'Cleaning progress'), 'aria-valuemin': '0', 'aria-valuemax': '100', 'aria-valuenow': '0' }, fill);
  const now = el('p', { className: 'at soft' }, L('正在检查文件是否被占用…', 'Checking for files in use…'));
  cleanDialog(false, [el('div', { className: 'working' }, glyph('brush-cleaning'), el('h2', {}, L('正在清理', 'Cleaning'))),
    el('div', { className: 'tally' }, el('span', {}, L('已清 ', 'Cleaned '), amount), count), bar, now], null);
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
  const missed = s.lines.filter((l) => l.outcome.kind === 'skipped' || l.outcome.kind === 'failed');
  const gained = s.free_after - s.free_before;
  const slow = s.deleted - gained > 200 * 2 ** 20 ? L('。系统可能要过几分钟才把空间全部放出来，其他程序也可能在同时写入。', '. macOS may take a few minutes to release all of it, and other programs may be writing at the same time.') : '';
  cleanDialog(false, [
    el('div', { className: 'working' }, missed.length < s.lines.length ? doneMark() : null, el('h2', {}, missed.length < s.lines.length ? L('清理完成', 'Cleaning finished') : L('这次没有清掉内容', 'Nothing was cleaned this time'))),
    el('dl', {},
      ...(s.stashed ? [el('dt', {}, L('暂存 3 天', 'Held 3 days')), el('dd', {}, L(`${size(s.stashed)}，到期自动删除`, `${size(s.stashed)}, deleted when the time is up`))] : []),
      ...(s.quarantined ? [el('dt', {}, L('移到暂存区', 'Held until emptied')), el('dd', {}, L(`${size(s.quarantined)}，留到你清空`, `${size(s.quarantined)}, kept until you empty it`))] : []),
      ...(s.deleted ? [el('dt', {}, L('已删除', 'Deleted')), el('dd', {}, size(s.deleted))] : []),
      el('dt', {}, L('磁盘可用', 'Free space')), el('dd', {}, L(`${size(s.free_before)} 变为 ${size(s.free_after)}`, `${size(s.free_before)} to ${size(s.free_after)}`) + slow),
      ...(s.rescued ? [el('dt', {}, L('存出成果', 'Work saved')), el('dd', { className: 'row' }, L(`${s.rescued} 个`, `${s.rescued} files`), button('folder-open', L('在访达中显示', 'Show in Finder'), () => send({ cmd: 'reveal', id: 'archive' })))] : [])),
    missed.length ? el('ul', { className: 'log' }, el('li', {}, L(`有 ${items(missed.length)}没清：`, `${items(missed.length)} not cleaned:`)), ...missed.slice(0, 100).map((l) => el('li', {}, `${l.shown}${L('：', ': ')}${l.outcome.text}`))) : null,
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
      glyph(rule ? ruleIcon(rule) : 'folder', `${g.first.name}\n${items(g.all.length)}`),
      el('span', { className: 'soft' }, when(g.first.at)), middle, el('span', { className: 'r' }, size(g.total)), ...actions,
      button(open ? 'chevron-down' : 'chevron-right', open ? L('收起', 'Collapse') : L(`展开 ${items(g.all.length)}`, `Show ${items(g.all.length)}`), () => { state.listed.set(key, open ? 0 : 60); state.fresh = key; render(); })),
    pathList(key, g.all, tail));
}
/** 空页面要写明是什么、什么时候会有内容，不能只放一个图标。 */
function nothing(name, text) {
  const [title, detail] = text.split('\n');
  return el('div', { className: 'blank' }, glyph(name), el('b', {}, title), el('span', {}, detail));
}
function confirmPurge(list, title) {
  dialog(el('h2', {}, title), el('p', {}, L('删除后不能恢复，立刻腾出空间。', "This can't be undone. The space is freed right away.")),
    el('div', { className: 'buttons' }, el('button', { className: 'plain', onclick: close }, L('取消', 'Cancel')),
      el('button', { className: 'main', onclick: () => { close(); send({ cmd: 'purge', ids: ids(list) }); } }, L('彻底删除', 'Delete for good'))));
}
/** 原来的位置已经有新内容，问要不要另存到别处。不会覆盖新的内容。 */
function askElsewhere(list) {
  dialog(el('h2', {}, L(`有 ${items(list.length)}没放回：原来的位置已经有新内容`, `${items(list.length)} not put back: something new is already there`)),
    el('ul', { className: 'places' }, ...list.map((x) => el('li', {}, glyph('folder'), pathText(x.from)))),
    el('p', { className: 'soft' }, L('新内容不会被覆盖。可以选一个文件夹，把它们另存过去。', 'The new content is left alone. You can choose a folder and save these there instead.')),
    el('div', { className: 'buttons' }, el('button', { className: 'plain', onclick: close }, L('留在暂存区', 'Keep in holding area')),
      el('button', { className: 'main', onclick: () => { close(); send({ cmd: 'saveas', ids: ids(list) }); } }, L('另存到…', 'Save to…'))));
}
function stashPage() {
  const list = state.stash;
  if (!list.length) return nothing('archive', L('暂存区是空的\n清理的内容会先放到这里，后悔了可以放回原处', 'The holding area is empty\nCleaned items come here first, so you can put them back'));
  const soon = list.filter((e) => e.expires);
  const all = `${items(list.length)}${L('，', ', ')}${size(sum(list, bytes))}`;
  const some = `${items(soon.length)}${L('，', ', ')}${size(sum(soon, bytes))}`;
  const back = L('放回原处', 'Put back');
  const gone = L('彻底删除', 'Delete for good');
  return el('div', {},
    el('div', { className: 'head' }, glyph('archive'), el('h1', {}, L('暂存区', 'Holding area')), el('span', { className: 'gap' }), el('span', { 'data-tip': L('还占着磁盘', 'Still taking up disk space') }, size(sum(list, bytes))),
      soon.length ? button('timer', `${L('不等到期，立刻删除', 'Delete now instead of waiting')}\n${L(`放心清的 ${some}`, `Safe items: ${some}`)}`, () => confirmPurge(soon, L(`立刻删除“放心清”的 ${some}`, `Delete the Safe items now: ${some}`)), 'danger') : null,
      button('trash-2', `${L('全部清空', 'Empty everything')}\n${all}`, () => confirmPurge(list, L(`彻底删除暂存区的全部 ${all}`, `Delete everything in the holding area: ${all}`)), 'danger')),
    ...batches(list).map((g) => group(`stash-${g.key}`, g,
      g.first.expires ? el('span', { className: 'soft' }, left(g.first)) : glyph('eye', L('一直留着\n不会自动删除，直到你自己清空', 'Kept\nNever deleted automatically, only when you empty it')),
      [button('undo-2', back, () => send({ cmd: 'restore', ids: ids(g.all) })),
        button('trash-2', gone, () => confirmPurge(g.all, L(`彻底删除“${g.first.name}”${items(g.all.length)}，共 ${size(g.total)}`, `Delete “${g.first.name}” for good: ${items(g.all.length)}, ${size(g.total)}`)), 'danger')],
      (e) => button('undo-2', back, () => send({ cmd: 'restore', ids: [e.id] })))));
}
const ACTION_ICON = { stashed: 'archive', restored: 'undo-2', deleted: 'trash-2', expired: 'timer', worktree_removed: 'git-branch' };
function logPage() {
  if (!state.log.length) return nothing('history', L('还没有清理过\n以后每次清理、放回、删除，都会记在这里', 'Nothing cleaned yet\nEvery clean, put-back and delete will be recorded here'));
  return el('div', {},
    el('div', { className: 'head' }, glyph('history'), el('h1', {}, L('清理记录', 'Cleaning log'))),
    ...batches(state.log).map((g) => group(`log-${g.key}`, g,
      glyph(ACTION_ICON[g.first.action] || 'check', `${g.first.label}\n${g.first.auto ? L('自动', 'Automatic') : L('手动', 'By hand')}`), [],
      (e) => el('span', { className: 'soft r' }, L(`${e.files} 个文件`, `${e.files} files`)))));
}

/* ── 清理清单：这一页是给人读的说明，保留文字 ── */
/** 占用页的勾选框：勾上时只选“放心清”的，“要你看”的要点进去自己选；取消时全部取消。 */
function safeCheck(agent, good) {
  const safe = good.filter((i) => i.preselect);
  const on = good.filter((i) => state.picked.has(i.id));
  if (!safe.length && !on.length) return el('span');
  const tip = L(`清理 ${agentName(agent)}\n只勾放心清的。要你看的，点进去自己选`, `Clean ${agentName(agent)}\nSelects Safe items only. Open the row to choose the ones to review`);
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
/** 每个 Agent 一共占多少。条的长短可以互相比，点一行去看里面。 */
function usagePage() {
  const list = state.usage;
  if (!list) return waiting();
  const all = (u) => u.app + u.data;
  const most = Math.max(1, ...list.map(all));
  const time = (u) => newestAll(u.agent);
  const rows = [...list].sort(inOrder(() => 0, all, time)).map((u) => {
    const good = itemsOf(u.agent).filter(cleanable);
    const can = Math.min(u.data, sum(good, free));
    const now = Math.min(can, sum(good.filter((i) => state.picked.has(i.id)), free));
    const part = (cls, n) => { const i = el('i', { className: cls }); i.style.width = `${(n / most) * 100}%`; return i; };
    const parts = [u.app ? L(`应用 ${size(u.app)}`, `App ${size(u.app)}`) : null, L(`数据 ${size(u.data)}`, `data ${size(u.data)}`), can >= 2 ** 20 ? L(`其中能清 ${size(can)}`, `${size(can)} of it cleanable`) : null, now >= 2 ** 20 ? L(`已选 ${size(now)}`, `${size(now)} selected`) : null].filter(Boolean).join(L('，', ', '));
    const more = u.partial ? L('有的地方没有权限读，实际更多', "Some of it can't be read, so the real size is larger") : '';
    return el('div', { className: 'row' }, safeCheck(u.agent, good), el('button', { className: 'use', 'aria-label': `${agentName(u.agent)} ${size(all(u))}${L('，', ', ')}${parts}`, onclick: () => go(u.agent) },
      icon(u.agent), el('span', { className: 'about' }, el('span', { className: 'top' }, el('b', {}, agentName(u.agent)), el('span', { className: 'soft' }, parts)),
        el('span', { className: 'bar' }, part('now', now), part('can', can - now), part('data', u.data - can), part('app', u.app))),
      el('span', { className: 'soft when', 'data-tip': L('多久没动', 'Last changed') }, time(u) ? days(time(u)) : ''),
      el('span', more ? { className: 'r', 'data-tip': more } : { className: 'r' }, `${size(all(u))}${u.partial ? '+' : ''}`), glyph('chevron-right')));
  });
  return el('div', {},
    el('div', { className: 'head' }, glyph('chart'), el('h1', {}, L('占用', 'Usage')), el('span', { className: 'gap' }), el('span', { className: 'can total' }, size(sum(list, all)))),
    el('p', { className: 'keys' }, el('span', { className: 'now' }, L('已选，会清掉', 'Selected to clean')), el('span', { className: 'can' }, L('还能清', 'Also cleanable')), el('span', { className: 'data' }, L('其他数据', 'Other data')), el('span', { className: 'app' }, L('应用本身', 'The app')),
      el('span', { className: 'gap' }), el('span', { className: 'plain-text' }, L('不含你的项目', 'Your projects are not included')), sorter()),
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
    el('p', { className: 'lead' }, L('扫尾只处理下面列出的内容，没列出来的不会动。', 'Saowei only handles what is listed here. Anything else is left alone.')),
    ...agents.map((a) => el('section', {}, el('h2', {}, nameOf(a)), ...rules.filter((r) => r.agent === a.id).map((r) =>
      el('div', { className: 'rule' }, el('h3', {}, nameOf(r), el('span', {}, LEVEL[r.level])), el('p', {}, describe(r)), el('p', {}, `${L('位置：', 'Where: ')}${where(r)}`))))));
}

/* ── 启动 ── */
document.querySelectorAll('.drag').forEach((d) => d.addEventListener('mousedown', (e) => { if (e.button === 0) send({ cmd: 'drag' }); }));
$('clean').addEventListener('click', confirmClean);
// 清理途中按 Esc 不关窗口，免得以为停了。
$('dialog').addEventListener('cancel', (e) => { if (state.step) e.preventDefault(); });
render();
send({ cmd: 'scan' });
