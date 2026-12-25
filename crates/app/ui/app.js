'use strict';
const $ = (id) => document.getElementById(id);
const send = (m) => window.ipc.postMessage(JSON.stringify(m));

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
function ago(ts) {
  const h = (state.report.taken_at - ts) / 3600;
  if (h < 1) return '刚刚有改动';
  return h < 48 ? `${Math.floor(h)} 小时没动` : `${Math.floor(h / 24)} 天没动`;
}
function when(ts) {
  return new Date(ts * 1000).toLocaleString('zh-CN', { month: 'numeric', day: 'numeric', hour: '2-digit', minute: '2-digit' });
}

const LEVEL = { safe: '放心清', confirm: '要你看', keep: '只提示' };
const state = { report: null, growth: null, icons: {}, stash: [], log: [], auto: { on: false, allowed: false }, picked: new Set(), listed: new Map(), tile: null, busy: true, view: 'home' };

const describe = (r) => r.why + (r.level === 'keep' ? '' : '清掉后：') + r.effect;
const cleanable = (i) => i.status.kind === 'ready' || i.status.kind === 'has_outcome';
const sum = (list, f) => list.reduce((n, i) => n + f(i), 0);
const free = (i) => i.reclaim;
const bytes = (i) => i.bytes;
const ruleOf = (i) => state.rules.get(i.rule);
const statusText = (s) => ({
  ready: '可以清', has_outcome: '里面有成果', recent: '最近还在用', in_use: '有程序在用',
  needs_quit: `退出 ${s.text} 后可清`, protected: s.text, keep: '只提示',
})[s.kind];

window.saowei = {
  receive(m) {
    if (m.type === 'report') {
      const fresh = m.growth !== undefined;
      state.report = m.data;
      state.rules = new Map(m.data.rules.map((r) => [r.id, r]));
      state.demo = m.demo;
      if (m.icons) state.icons = m.icons;
      if (fresh) {
        state.growth = m.growth;
        state.picked = new Set(m.data.items.filter((i) => i.preselect).map((i) => i.id));
      }
      const alive = new Set(m.data.items.map((i) => i.id));
      state.picked = new Set([...state.picked].filter((id) => alive.has(id)));
      state.busy = false;
      render();
    } else if (m.type === 'stash') {
      state.stash = m.data;
      state.log = m.log;
      state.auto = m.auto;
      state.now = m.now;
      if (state.report) render();
    } else if (m.type === 'cleaned') {
      showResult(m.data);
    } else if (m.type === 'disk') {
      if (state.report) { state.report.disk_free = m.free; render(); }
    } else if (m.type === 'notice' || m.type === 'error') {
      state.busy = false;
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
    if (!t.isConnected) return;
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
  [/session|project$|-tmp/, 'file-clock'], [/transcript|codex-session/, 'message-square'], [/history/, 'file-diff'], [/version|release|agent-old/, 'package'],
  [/log/, 'scroll-text'], [/upload/, 'paperclip'], [/image/, 'image'], [/audio/, 'mic'], [/worktree/, 'git-branch'], [/workspace/, 'folder-clock'],
  [/backup/, 'archive'], [/update|staging/, 'package'], [/trash/, 'trash-2'], [/index|cache|npm|npx|bun|pip|uv/, 'layers'],
  [/deps/, 'boxes'], [/test|playwright/, 'camera'], [/build/, 'hammer'], [/untracked/, 'folder-x'], [/data/, 'message-square'], [/runtime|vm|model/, 'cpu'],
];
const ruleIcon = (r) => (r.id === 'claude-transcript' || r.id === 'codex-session' ? 'message-square' : (RULE_ICON.find(([re]) => re.test(r.id)) || [0, 'folder'])[1]);
const STATUS_ICON = { has_outcome: 'star', recent: 'clock', in_use: 'activity', needs_quit: 'power', protected: 'lock', keep: 'lock' };

/* ── 框架：左边选，右边看 ── */
const itemsOf = (agent) => state.report.items.filter((i) => ruleOf(i).agent === agent);
const agentSize = (id) => (id === 'workspace' ? sum(state.report.workspaces, bytes) : sum(itemsOf(id), bytes));
const agentName = (id) => state.report.agents.find((a) => a.id === id)?.name || id;
const VIEW_ICON = { home: 'house', stash: 'archive', log: 'history', rules: 'book-open', workspace: 'folders', dev: 'wrench' };

function render() {
  hideTip();
  const at = $('main').dataset.view === state.view ? $('main').scrollTop : 0;
  renderSide();
  const v = state.view;
  const page = !state.report || state.busy ? waiting() : v === 'home' ? home() : v === 'stash' ? stashPage() : v === 'log' ? logPage() : v === 'rules' ? rulesPage() : agentPage(v);
  $('main').replaceChildren(page);
  $('main').dataset.view = v;
  $('main').scrollTop = at;
  renderFoot();
}
function go(view) {
  state.view = view;
  state.tile = null;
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
  const kids = [row('home', '概览')];
  if (state.report) {
    const agents = state.report.agents.map((a) => ({ ...a, n: agentSize(a.id) })).filter((a) => a.n > 0);
    const line = (a) => row(a.id, `${a.name}\n${size(a.n)}`);
    kids.push(line(agents.find((a) => a.id === 'workspace') || { id: 'workspace', name: '工作目录', n: 0 }), el('hr'));
    kids.push(...agents.filter((a) => !['workspace', 'dev'].includes(a.id)).sort((a, b) => b.n - a.n).map(line));
    kids.push(...agents.filter((a) => a.id === 'dev').map(line));
  }
  kids.push(el('span', { className: 'gap' }),
    row('stash', state.stash.length ? `暂存区\n${size(sum(state.stash, bytes))}` : '暂存区'), row('log', '清理记录'), row('rules', '清理清单'));
  $('side').replaceChildren(...kids);
}
function waiting() {
  return el('div', { className: 'empty', role: 'status', 'aria-label': '正在扫描' }, el('div', { className: 'wait' }, el('i')));
}

/* ── 概览：一个数字，一个按钮 ── */
function home() {
  const r = state.report;
  const safe = sum(r.items.filter((i) => i.preselect), free);
  const look = sum(r.items.filter((i) => cleanable(i) && !i.preselect), free);
  const quit = r.items.filter((i) => i.status.kind === 'needs_quit');
  const apps = [...new Set(quit.map((i) => i.status.text))];
  const used = r.disk_total - r.disk_free;
  const list = pickedHere();
  const bar = (n) => { const i = el('i'); i.style.width = `${(n / (r.disk_total || 1)) * 100}%`; return i; };
  const chip = (name, value, tip) => el('span', { className: 'chip', 'data-tip': tip, tabIndex: 0, 'aria-label': `${tip} ${value}` }, glyph(name), value);
  const chips = [];
  if (look >= 2 ** 20) chips.push(chip('eye', size(look), '要你看过再决定\n旧对话、旧图片等，默认不勾选'));
  if (quit.length) chips.push(chip('power', size(sum(quit, free)), `退出应用后还能清\n${apps.join('、')}`));
  const g = state.growth;
  if (g && Math.abs(g.free_change) > 100 * 2 ** 20) chips.push(chip(g.free_change < 0 ? 'trending-down' : 'trending-up', size(Math.abs(g.free_change)), `可用空间${g.free_change < 0 ? '少' : '多'}了\n和 ${when(g.since)} 比`));
  const { on, allowed } = state.auto;
  return el('div', { className: 'home' },
    r.inuse_unknown ? el('p', { className: 'soft' }, '没查到哪些文件正在用，这次都不能清，请重新扫描') : null,
    state.demo ? el('p', { className: 'soft' }, '演示数据') : null,
    el('p', { className: 'big', 'data-tip': '现在可以放心清\n会重新生成，或已经没用的内容', tabIndex: 0 }, size(safe)),
    el('button', { className: 'round', 'data-tip': `清理 ${size(sum(list, free))}\n先在暂存区放 3 天，到期自动删除`, 'aria-label': `清理 ${size(sum(list, free))}`, disabled: !list.length, onclick: confirmClean }, glyph('brush-cleaning')),
    el('div', { className: 'meter', tabIndex: 0, 'data-tip': `磁盘可用 ${size(r.disk_free)}\n共 ${size(r.disk_total)}，蓝色是可以放心清的部分` }, bar(Math.max(0, used - safe)), bar(safe)),
    el('div', { className: 'chips' }, ...chips),
    el('div', { className: 'tools' }, button('refresh-cw', '重新扫描', scan),
      el('button', {
        className: 'ib toggle', 'aria-pressed': String(on), 'aria-label': '每天自动清理', 'aria-disabled': String(!allowed && !on),
        'data-tip': allowed || on ? `每天自动清理：${on ? '已打开' : '已关闭'}\n中午 12:30 运行，只清放心清的内容，先暂存 3 天` : '每天自动清理：还不能打开\n先手动清理一次，确认没有误删',
        onclick: () => (allowed || on ? send({ cmd: 'auto', on: !on }) : toast('先手动清理一次，确认没有误删，再打开自动清理')),
      }, glyph('timer'))));
}

/* ── 一个 Agent：上面一排图标是各类内容，下面是工作目录 ── */
function agentPage(id) {
  const items = itemsOf(id);
  const rules = state.report.rules.filter((r) => r.agent === id).map((rule) => ({ rule, items: items.filter((i) => i.rule === rule.id) })).filter((g) => g.items.length);
  const can = (g) => sum(g.items.filter(cleanable), free);
  rules.sort((a, b) => can(b) - can(a) || sum(b.items, bytes) - sum(a.items, bytes));
  const open = rules.find((g) => g.rule.id === state.tile);
  const spaces = state.report.workspaces.filter((w) => id === 'workspace' || w.agents.includes(id));
  const grew = state.growth?.agents[id] || 0;
  return el('div', {},
    el('div', { className: 'head' }, icon(id), el('h1', {}, agentName(id)), el('span', { className: 'gap' }),
      grew > 100 * 2 ** 20 ? el('span', { className: 'chip', 'data-tip': `新增\n和 ${when(state.growth.since)} 比` }, glyph('trending-up'), size(grew)) : null,
      el('span', { className: 'can', 'data-tip': '现在能清\n包括它用过的工作目录' }, size(sum(state.report.items.filter((i) => cleanable(i) && (ruleOf(i).agent === id || spaces.some((w) => w.path === i.workspace))), free))), el('span', { className: 'soft', 'data-tip': '一共占用' }, size(agentSize(id)))),
    el('div', { className: 'tiles' }, ...rules.map((g) => tile(g, can(g)))),
    open ? itemList(open.rule.id, open.items) : el('div', {}, ...spaceRows(spaces, id)));
}
function tile({ rule, items }, can) {
  const keep = rule.level === 'keep';
  const total = sum(items, bytes);
  const reasons = new Map();
  items.filter((i) => !cleanable(i) && i.status.kind !== 'keep').forEach((i) => {
    const t = i.status.kind === 'protected' ? '有要保留的内容' : statusText(i.status);
    reasons.set(t, (reasons.get(t) || 0) + i.bytes);
  });
  const why = [...reasons].filter(([, b]) => b >= 2 ** 20).map(([t, b]) => `${t} ${size(b)}`).join('，');
  const tip = [`${rule.name}（${LEVEL[rule.level]}）`, describe(rule), keep ? '' : `能清 ${size(can)}，共 ${size(total)}`, why].filter(Boolean).join('\n');
  const good = items.filter(cleanable);
  return el('div', { className: `tile${keep || !good.length ? ' off' : ''}${state.tile === rule.id ? ' open' : ''}` },
    el('button', { 'data-tip': tip, 'aria-label': tip, 'aria-expanded': String(state.tile === rule.id), onclick: () => { state.tile = state.tile === rule.id ? null : rule.id; render(); } },
      glyph(ruleIcon(rule)), el('span', {}, size(good.length ? can : total))),
    keep || !good.length ? glyph(keep ? 'lock' : 'clock') : check(good, `选中${rule.name}`));
}

function check(items, label) {
  const on = items.filter((i) => state.picked.has(i.id)).length;
  const c = el('input', {
    type: 'checkbox', checked: on > 0 && on === items.length, 'aria-label': label,
    onchange: (e) => {
      items.forEach((i) => (e.target.checked ? state.picked.add(i.id) : state.picked.delete(i.id)));
      render();
    },
  });
  c.indeterminate = on > 0 && on < items.length;
  return c;
}
function more(key, n, rest) {
  return el('button', { className: 'more', 'data-tip': `再显示一些\n还有 ${rest} 项`, 'aria-label': `还有 ${rest} 项`, onclick: () => { state.listed.set(key, n + 200); render(); } }, glyph('chevron-down'));
}
function itemList(key, items) {
  const n = state.listed.get(key) || 60;
  const sorted = [...items].sort((a, b) => cleanable(b) - cleanable(a) || b.bytes - a.bytes);
  return el('div', { className: 'items' }, ...sorted.slice(0, n).map(itemRow), sorted.length > n ? more(key, n, sorted.length - n) : null);
}
function days(ts) {
  const h = (state.report.taken_at - ts) / 3600;
  return h < 24 ? '今天' : `${Math.floor(h / 24)} 天`;
}
/** 路径前半段淡，最后一段清楚。太长时省略前面。 */
function pathText(shown) {
  const cut = shown.replace(/\/$/, '').lastIndexOf('/') + 1;
  return el('span', { className: 'path', title: shown }, el('bdi', {}, el('span', { className: 'soft' }, shown.slice(0, cut)), shown.slice(cut)));
}
function itemRow(i) {
  const s = STATUS_ICON[i.status.kind];
  const found = i.outcomes ? `\n${i.outcomes.sample.join('\n')}${i.outcomes.count > i.outcomes.sample.length ? `\n等 ${i.outcomes.count} 个` : ''}` : '';
  const shared = cleanable(i) && i.reclaim < i.bytes * 0.9 ? `能腾出 ${size(i.reclaim)}\n占 ${size(i.bytes)}，有一部分和别处共享` : '';
  return el('div', { className: 'line' },
    cleanable(i) ? check([i], `选中 ${i.shown}`) : el('span'),
    pathText(i.shown),
    s ? glyph(s, statusText(i.status) + found) : el('span'),
    el('span', { className: 'soft r', 'data-tip': '多久没动' }, days(i.newest)),
    el('span', shared ? { className: 'r', 'data-tip': shared } : { className: 'r' }, size(cleanable(i) ? i.reclaim : i.bytes)),
    button('folder-open', '在访达中显示', () => send({ cmd: 'reveal', id: i.id })));
}

/* ── 工作目录 ── */
function spaceRows(spaces, page) {
  const inside = new Map(spaces.map((w) => [w.path, []]));
  state.report.items.forEach((i) => inside.get(i.workspace)?.push(i));
  const rows = spaces.map((w) => ({ w, items: inside.get(w.path) }))
    .map((x) => ({ ...x, can: sum(x.items.filter(cleanable), free) }))
    .sort((a, b) => b.can - a.can || b.w.bytes - a.w.bytes);
  const key = `spaces-${page}`;
  const n = state.listed.get(key) || 40;
  const out = rows.slice(0, n).map(({ w, items, can }) => {
    const id = `space-${w.path}`;
    const open = state.listed.get(id);
    const good = items.filter(cleanable);
    return el('div', { className: `space${open ? ' open' : ''}` },
      el('div', { className: 'line' },
        good.length ? check(good, `选中 ${w.shown} 里能清的内容`) : el('span'),
        pathText(w.shown),
        el('span', { className: 'who' }, w.auto ? glyph('folder-clock', '自动建的工作区\n为某次对话临时建的') : null, ...w.agents.map((a) => icon(a, agentName(a)))),
        el('span', { className: 'soft r', 'data-tip': '多久没动' }, w.newest ? days(w.newest) : ''),
        el('span', { className: 'r', 'data-tip': `一共 ${size(w.bytes)}${can ? `\n能清 ${size(can)}` : ''}` }, can >= 2 ** 20 ? el('b', { className: 'can' }, size(can)) : el('span', { className: 'soft' }, size(w.bytes))),
        items.length ? button(open ? 'chevron-down' : 'chevron-right', open ? '收起' : `展开 ${items.length} 项`, () => { state.listed.set(id, open ? 0 : 60); render(); }) : el('span')),
      open ? itemList(id, items) : null);
  });
  if (rows.length > n) out.push(more(key, n, rows.length - n));
  return out;
}

/* 当前页里选中的内容。概览页是全部，其他页只管自己这一页。 */
function pickedHere() {
  if (!state.report) return [];
  const all = state.report.items.filter((i) => state.picked.has(i.id) && cleanable(i));
  if (state.view === 'home') return all;
  const mine = new Set(state.report.workspaces.filter((w) => state.view === 'workspace' || w.agents.includes(state.view)).map((w) => w.path));
  return all.filter((i) => ruleOf(i).agent === state.view || mine.has(i.workspace));
}
function renderFoot() {
  const list = state.report && !state.busy && !['home', 'stash', 'log', 'rules'].includes(state.view) ? pickedHere() : [];
  $('clean').hidden = !list.length;
  if (!list.length) return;
  const total = size(sum(list, free));
  $('clean').replaceChildren(glyph('brush-cleaning'), total);
  $('clean').dataset.tip = `清理选中的 ${list.length} 项\n先放进暂存区，可以放回原处`;
  $('clean').setAttribute('aria-label', `清理选中的 ${list.length} 项，共 ${total}`);
}

/* ── 确认和结果 ── */
function dialog(...kids) {
  $('dialog').replaceChildren(...kids.filter(Boolean));
  if (!$('dialog').open) $('dialog').showModal();
}
const close = () => $('dialog').close();

function confirmClean() {
  const list = pickedHere();
  const tree = (i) => i.rule.endsWith('worktree');
  const soon = list.filter((i) => !i.quarantine && !tree(i));
  const parts = [
    ['暂存 3 天', soon, '期间能放回原处，到期自动删除，那时才腾出空间。'],
    ['移除工作树', list.filter(tree), '目录删掉，分支保留，能重新检出。'],
    ['移到暂存区', list.filter((i) => i.quarantine), '一直留着，直到你自己清空。'],
  ].filter(([, l]) => l.length);
  const found = sum(list, (i) => i.outcomes?.count || 0);
  const keep = el('input', { type: 'checkbox', checked: true });
  const now = el('input', { type: 'checkbox' });
  dialog(
    el('h2', {}, `清理 ${list.length} 项，共 ${size(sum(list, free))}`),
    el('dl', {}, ...parts.flatMap(([n, l, d]) => [el('dt', {}, n), el('dd', {}, `${l.length} 项，${size(sum(l, free))}。${d}`)])),
    found ? el('label', {}, keep, el('span', {}, `先把里面的 ${found} 个成果（报告、视频、文档）复制到“扫尾存档”文件夹`)) : null,
    soon.length ? el('label', {}, now, el('span', {}, `急着用空间：${size(sum(soon, free))} 不留 3 天，立刻删除，不能恢复`)) : null,
    el('div', { className: 'buttons' },
      el('button', { className: 'plain', onclick: close }, '取消'),
      el('button', {
        className: 'main', onclick: () => {
          dialog(el('h2', {}, '正在清理'), el('p', {}, '动手前会把每一项再检查一遍，请先不要关闭窗口。'));
          send({ cmd: 'clean', ids: list.map((i) => i.id), rescue: found > 0 && keep.checked, now: now.checked });
        },
      }, '清理')),
  );
}

function showResult(s) {
  const missed = s.lines.filter((l) => l.outcome.kind === 'skipped' || l.outcome.kind === 'failed');
  const gained = s.free_after - s.free_before;
  dialog(
    el('h2', {}, s.deleted + s.stashed + s.quarantined > 0 || missed.length < s.lines.length ? '清理完成' : '这次没有清掉内容'),
    el('dl', {},
      ...(s.stashed ? [el('dt', {}, '暂存 3 天'), el('dd', {}, `${size(s.stashed)}，到期自动删除`)] : []),
      ...(s.quarantined ? [el('dt', {}, '移到暂存区'), el('dd', {}, `${size(s.quarantined)}，留到你清空`)] : []),
      ...(s.deleted ? [el('dt', {}, '已删除'), el('dd', {}, size(s.deleted))] : []),
      el('dt', {}, '磁盘可用'), el('dd', {}, `${size(s.free_before)} 变为 ${size(s.free_after)}` +
        (s.deleted - gained > 200 * 2 ** 20 ? '。系统可能要过几分钟才把空间全部放出来，其他程序也可能在同时写入。' : '')),
      ...(s.rescued ? [el('dt', {}, '存出成果'), el('dd', {}, `${s.rescued} 个 `, button('folder-open', '在访达中显示', () => send({ cmd: 'reveal', id: 'archive' })))] : [])),
    missed.length ? el('ul', { className: 'log' }, el('li', {}, `有 ${missed.length} 项没清：`), ...missed.slice(0, 100).map((l) => el('li', {}, `${l.shown}：${l.outcome.text}`))) : null,
    el('div', { className: 'buttons' }, el('button', { className: 'main', onclick: close }, '好')),
  );
}

/* ── 暂存区和清理记录 ── */
/** 同一次清理、同一类的放在一起。 */
function batches(list) {
  const map = new Map();
  list.forEach((e) => {
    const key = `${e.at}-${e.action || e.rule}-${e.name}-${e.auto || ''}`;
    if (!map.has(key)) map.set(key, []);
    map.get(key).push(e);
  });
  return [...map].map(([key, all]) => ({ key, all, first: all[0], total: sum(all, bytes) }));
}
function left(e) {
  if (!e.expires) return '留到你清空';
  const h = Math.max(0, (e.expires - state.now) / 3600);
  return h < 1 ? '即将删除' : h < 24 ? `${Math.ceil(h)} 小时后删除` : `${Math.ceil(h / 24)} 天后删除`;
}
const ids = (list) => list.map((e) => e.id);
function pathList(key, list, tail) {
  const n = state.listed.get(key) || 0;
  if (!n) return null;
  return el('div', { className: 'items' }, ...list.slice(0, n).map((e) => el('div', { className: 'line short' },
    el('span', { 'data-tip': e.biggest.length ? `最大的文件\n${e.biggest.join('\n')}` : '没有文件' }, glyph('folder')),
    pathText(e.from), el('span', { className: 'r' }, size(e.bytes)), tail(e))), list.length > n ? more(key, n, list.length - n) : null);
}
function group(key, g, middle, actions, tail) {
  const open = state.listed.get(key);
  const rule = state.report.rules.find((r) => r.name === g.first.name);
  return el('div', { className: `space${open ? ' open' : ''}` },
    el('div', { className: 'line batch' },
      glyph(rule ? ruleIcon(rule) : 'folder', `${g.first.name}\n${g.all.length} 项`),
      el('span', { className: 'soft' }, when(g.first.at)), middle, el('span', { className: 'r' }, size(g.total)), ...actions,
      button(open ? 'chevron-down' : 'chevron-right', open ? '收起' : `展开 ${g.all.length} 项`, () => { state.listed.set(key, open ? 0 : 60); render(); })),
    pathList(key, g.all, tail));
}
function nothing(name, tip) {
  return el('div', { className: 'empty' }, glyph(name, tip));
}
function stashPage() {
  const list = state.stash;
  if (!list.length) return nothing('archive', '暂存区是空的\n清理的内容会先放到这里，后悔了可以放回原处');
  const soon = list.filter((e) => e.expires);
  return el('div', {},
    el('div', { className: 'head' }, glyph('archive'), el('h1', {}, '暂存区'), el('span', { className: 'gap' }), el('span', { 'data-tip': '还占着磁盘' }, size(sum(list, bytes))),
      soon.length ? button('timer', `不等到期，立刻删除\n放心清的 ${soon.length} 项，${size(sum(soon, bytes))}`, () => confirmPurge(soon, `立刻删除“放心清”的 ${soon.length} 项，共 ${size(sum(soon, bytes))}`), 'danger') : null,
      button('trash-2', `全部清空\n${list.length} 项，${size(sum(list, bytes))}`, () => confirmPurge(list, `彻底删除暂存区的全部 ${list.length} 项，共 ${size(sum(list, bytes))}`), 'danger')),
    ...batches(list).map((g) => group(`stash-${g.key}`, g,
      g.first.expires ? el('span', { className: 'soft' }, left(g.first)) : glyph('eye', '一直留着\n不会自动删除，直到你自己清空'),
      [button('undo-2', '放回原处', () => send({ cmd: 'restore', ids: ids(g.all) })),
        button('trash-2', '彻底删除', () => confirmPurge(g.all, `彻底删除“${g.first.name}”${g.all.length} 项，共 ${size(g.total)}`), 'danger')],
      (e) => button('undo-2', '放回原处', () => send({ cmd: 'restore', ids: [e.id] })))));
}
const ACTION_ICON = { 移到暂存区: 'archive', 放回原处: 'undo-2', 彻底删除: 'trash-2', 到期删除: 'timer', 移除工作树: 'git-branch' };
function logPage() {
  if (!state.log.length) return nothing('history', '还没有清理过\n以后每次清理、放回、删除，都会记在这里');
  return el('div', {},
    el('div', { className: 'head' }, glyph('history'), el('h1', {}, '清理记录')),
    ...batches(state.log).map((g) => group(`log-${g.key}`, g,
      glyph(ACTION_ICON[g.first.action] || 'check', `${g.first.action}\n${g.first.auto ? '自动' : '手动'}`), [],
      (e) => el('span', { className: 'soft r' }, `${e.files} 个文件`))));
}
function confirmPurge(list, title) {
  dialog(el('h2', {}, title), el('p', {}, '删除后不能恢复，立刻腾出空间。'),
    el('div', { className: 'buttons' }, el('button', { className: 'plain', onclick: close }, '取消'),
      el('button', { className: 'main', onclick: () => { close(); send({ cmd: 'purge', ids: list.map((e) => e.id) }); } }, '彻底删除')));
}

/* ── 清理清单 ── */
function rulesPage() {
  const { agents, rules } = state.report;
  const where = (r) => {
    if (r.kind === 'worktree') return '各项目登记过的全部 Git 工作树';
    if (r.kind === 'untracked') return '各项目里 50M 以上、没进 Git 的目录';
    if (r.kind === 'workspace') return `各项目里的 ${r.paths.join('、')}`;
    return `${r.base.replace('{home}', '~').replace('{tmp}', '/private/tmp').replace('-{uid}', '-用户编号')} 下的 ${r.paths.join('、')}`;
  };
  return el('div', {}, el('h1', {}, '清理清单'), el('p', { className: 'lead' }, '扫尾只处理下面列出的内容，没列出来的不会动。'),
    ...agents.map((a) => el('section', {}, el('h2', {}, a.name), ...rules.filter((r) => r.agent === a.id).map((r) => {
      const d = el('div', { className: 'rule' }, el('div', { className: 'wide' }, el('h3', {}, r.name, el('span', {}, LEVEL[r.level])), el('p', {}, describe(r)), el('p', {}, `位置：${where(r)}`)));
      
      return d;
    }))));
}

/* ── 启动 ── */
document.querySelectorAll('.drag').forEach((d) => d.addEventListener('mousedown', (e) => { if (e.button === 0) send({ cmd: 'drag' }); }));
$('clean').addEventListener('click', confirmClean);
render();
send({ cmd: 'scan' });
