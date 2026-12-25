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
const state = { report: null, growth: null, icons: {}, stash: [], picked: new Set(), listed: new Map(), busy: true, view: 'home' };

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

/* ── 框架：左边选，右边看 ── */
const itemsOf = (agent) => state.report.items.filter((i) => ruleOf(i).agent === agent);
const agentSize = (id) => (id === 'workspace' ? sum(state.report.workspaces, bytes) : sum(itemsOf(id), bytes));

function render() {
  const at = $('main').dataset.view === state.view ? $('main').scrollTop : 0;
  renderSide();
  const v = state.view;
  const page = !state.report || state.busy ? waiting() : v === 'home' ? home() : v === 'stash' ? stashPage() : v === 'rules' ? rulesPage() : agentPage(v);
  $('main').replaceChildren(page);
  $('main').dataset.view = v;
  $('main').scrollTop = at;
  renderFoot();
}
function go(view) {
  state.view = view;
  render();
}

function icon(id) {
  const src = state.icons[id];
  if (src) return el('img', { className: 'icon', src, alt: '' });
  const line = {
    home: 'M3 10 10 4l7 6M5 9v7h10V9', stash: 'M4 7h9a4 4 0 0 1 0 8H8M7 4 4 7l3 3', rules: 'M4 5h12M4 10h12M4 15h8',
    workspace: 'M3 6h5l2 2h7v8H3zM3 6V5h5', dev: 'M7 6l-4 4 4 4M13 6l4 4-4 4',
  }[id] || 'M10 4a6 6 0 1 0 0 12a6 6 0 1 0 0-12';
  const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
  svg.setAttribute('viewBox', '0 0 20 20');
  svg.setAttribute('class', 'icon');
  svg.setAttribute('aria-hidden', 'true');
  const p = document.createElementNS('http://www.w3.org/2000/svg', 'path');
  p.setAttribute('d', line);
  svg.append(p);
  return svg;
}
function renderSide() {
  const row = (id, label, n) => el('button', { 'aria-current': state.view === id ? 'page' : 'false', onclick: () => go(id) },
    icon(id), el('span', { className: 'label' }, label), n ? el('span', { className: 'n' }, n) : null);
  const kids = [row('home', '概览')];
  if (state.report) {
    const agents = state.report.agents.map((a) => ({ ...a, n: agentSize(a.id) })).filter((a) => a.n > 0);
    const own = agents.filter((a) => !['workspace', 'dev'].includes(a.id)).sort((a, b) => b.n - a.n);
    const shared = agents.filter((a) => ['workspace', 'dev'].includes(a.id));
    kids.push(el('h2', {}, 'Agent'), ...own.map((a) => row(a.id, a.name, size(a.n))));
    if (shared.length) kids.push(el('h2', {}, '共用'), ...shared.map((a) => row(a.id, a.name, size(a.n))));
  }
  kids.push(el('div', { className: 'end' }, row('stash', '暂存区', state.stash.length ? size(sum(state.stash, bytes)) : ''), row('rules', '清理清单')));
  const top = $('side').scrollTop;
  $('side').replaceChildren(...kids);
  $('side').scrollTop = top;
}
function waiting() {
  return el('div', { className: 'empty' }, el('p', {}, '正在扫描，大约半分钟。只读，不会改动任何文件。'), el('div', { className: 'wait' }, el('i')));
}

/* ── 概览 ── */
function home() {
  const r = state.report;
  const safe = sum(r.items.filter((i) => i.preselect), free);
  const look = sum(r.items.filter((i) => cleanable(i) && !i.preselect), free);
  const quit = r.items.filter((i) => i.status.kind === 'needs_quit');
  const apps = [...new Set(quit.map((i) => i.status.text))];
  const used = r.disk_total - r.disk_free;
  const line = (label, value) => el('li', {}, el('span', {}, label), el('b', {}, value));
  const bar = (n) => { const i = el('i'); i.style.width = `${(n / (r.disk_total || 1)) * 100}%`; return i; };
  const lines = [];
  if (look >= 2 ** 20) lines.push(line('还有这些要你看过再决定', size(look)));
  if (quit.length) lines.push(line(`退出 ${apps.slice(0, 3).join('、')}${apps.length > 3 ? ' 等应用' : ''}后还能清`, size(sum(quit, free))));
  const g = state.growth;
  if (g && Math.abs(g.free_change) > 100 * 2 ** 20) lines.push(line(`磁盘可用空间，和 ${when(g.since)} 比`, `${g.free_change < 0 ? '少' : '多'}了 ${size(Math.abs(g.free_change))}`));
  const why = r.inuse_unknown ? '没查到哪些文件正在用，为了安全，这次都不能清。请重新扫描。'
    : `${state.demo ? '这是演示数据。' : ''}都是会重新生成，或已经没用的内容。`;
  return el('div', { className: 'home' },
    el('div', { className: 'card' },
      el('p', { className: 'soft' }, '现在可以放心清'), el('p', { className: 'big' }, size(safe)), el('p', { className: 'soft' }, why),
      el('button', { className: 'main', disabled: !pickedHere().length, onclick: confirmClean }, pickedHere().length ? `清理 ${size(sum(pickedHere(), free))}` : '没有选中的内容'),
      el('div', { className: 'meter', role: 'img', 'aria-label': '磁盘用量，蓝色是可以放心清的部分' }, bar(Math.max(0, used - safe)), bar(safe)),
      el('div', { className: 'pair' }, el('span', {}, `可用 ${size(r.disk_free)}，共 ${size(r.disk_total)}`), el('button', { className: 'link', onclick: scan }, '重新扫描'))),
    el('ul', {}, ...lines));
}

/* ── 一个 Agent ── */
function agentPage(id) {
  const agent = state.report.agents.find((a) => a.id === id);
  const items = itemsOf(id);
  const rules = state.report.rules.filter((r) => r.agent === id).map((rule) => ({ rule, items: items.filter((i) => i.rule === rule.id) })).filter((g) => g.items.length);
  const can = sum(items.filter(cleanable), free);
  const spaces = state.report.workspaces.filter((w) => id === 'workspace' || w.agents.includes(id));
  const grew = state.growth?.agents[id] || 0;
  const wsBlock = spaces.length ? el('section', {}, el('h2', {}, id === 'workspace' ? `全部工作目录，${spaces.length} 个` : `它用过的工作目录，${spaces.length} 个`),
    el('p', { className: 'soft' }, '能清得多的排在前面。'), ...spaceRows(spaces, id)) : null;
  return el('div', {},
    el('div', { className: 'head' }, icon(id), el('div', {}, el('h1', {}, agent.name),
      el('p', { className: 'lead' }, `占 ${size(agentSize(id))}，现在能清 ${size(can)}` + (grew > 100 * 2 ** 20 ? `，比 ${when(state.growth.since)} 多了 ${size(grew)}` : '')))),
    ...rules.sort((a, b) => sum(b.items.filter(cleanable), free) - sum(a.items.filter(cleanable), free) || sum(b.items, bytes) - sum(a.items, bytes)).map(ruleBlock),
    wsBlock);
}

function check(items, label) {
  const on = items.filter((i) => state.picked.has(i.id)).length;
  const c = el('input', {
    type: 'checkbox', checked: on > 0 && on === items.length, disabled: !items.length, 'aria-label': label,
    onchange: (e) => {
      items.forEach((i) => (e.target.checked ? state.picked.add(i.id) : state.picked.delete(i.id)));
      render();
    },
  });
  c.indeterminate = on > 0 && on < items.length;
  return c;
}
function toggle(key, label) {
  const n = state.listed.get(key) || 0;
  return el('button', { className: 'link', onclick: () => { state.listed.set(key, n ? 0 : 60); render(); } }, n ? '收起' : label);
}
function itemList(key, items) {
  const n = state.listed.get(key) || 0;
  if (!n) return null;
  const sorted = [...items].sort((a, b) => cleanable(b) - cleanable(a) || b.bytes - a.bytes);
  const ul = el('ul', { className: 'items wide' }, ...sorted.slice(0, n).map(itemRow));
  if (sorted.length > n) {
    ul.append(el('li', {}, el('span'), el('button', { className: 'link', onclick: () => { state.listed.set(key, n + 200); render(); } }, `还有 ${sorted.length - n} 项`)));
  }
  return ul;
}

function ruleBlock({ rule, items }) {
  const can = items.filter(cleanable);
  const reasons = new Map();
  items.filter((i) => !cleanable(i) && i.status.kind !== 'keep').forEach((i) => {
    const t = i.status.kind === 'protected' ? '有要保留的内容' : statusText(i.status);
    reasons.set(t, (reasons.get(t) || 0) + i.bytes);
  });
  const why = [...reasons].filter(([, b]) => b >= 2 ** 20).map(([t, b]) => `${t} ${size(b)}`).join('，');
  const keep = rule.level === 'keep';
  return el('div', { className: 'rule' },
    keep ? el('span') : check(can, `选中${rule.name}`),
    el('div', {}, el('h3', {}, rule.name, el('span', {}, LEVEL[rule.level])), el('p', {}, describe(rule))),
    el('div', { className: 'num' }, size(keep ? sum(items, bytes) : sum(can, free)), keep ? null : el('span', {}, `共 ${size(sum(items, bytes))}`)),
    el('div', { className: 'wide' }, toggle(rule.id, `查看 ${items.length} 项`), why ? el('span', { className: 'soft' }, `　${why}`) : null),
    itemList(rule.id, items));
}

/* ── 工作目录 ── */
function spaceRows(spaces, page) {
  const inside = new Map(spaces.map((w) => [w.path, []]));
  state.report.items.forEach((i) => inside.get(i.workspace)?.push(i));
  const rows = spaces.map((w) => ({ w, items: inside.get(w.path) }))
    .map((x) => ({ ...x, can: sum(x.items.filter(cleanable), free) }))
    .sort((a, b) => b.can - a.can || b.w.bytes - a.w.bytes);
  const key = `spaces-${page}`;
  const n = state.listed.get(key) || 25;
  const names = new Map(state.report.agents.map((a) => [a.id, a.name]));
  const out = rows.slice(0, n).map(({ w, items, can }) => {
    const parts = w.shown.split('/');
    const by = page === 'workspace' ? w.agents.map((a) => names.get(a)).join('、') : '';
    const id = `space-${w.path}`;
    return el('div', { className: 'space' },
      el('div', {}, el('h3', {}, parts.at(-1), el('span', {}, [w.auto ? '自动建的' : '', by].filter(Boolean).join('，'))),
        el('p', { className: 'path', title: w.shown }, parts.slice(0, -1).join('/'))),
      el('span', { className: 'num soft' }, w.newest ? ago(w.newest) : '空的'),
      el('div', { className: 'num' }, can >= 2 ** 20 ? `能清 ${size(can)}` : '', el('span', {}, `共 ${size(w.bytes)}`)),
      items.length ? el('div', { className: 'wide' }, toggle(id, `查看 ${items.length} 项`)) : null,
      itemList(id, items));
  });
  if (rows.length > n) out.push(el('p', { style: 'padding-top:12px' }, el('button', { className: 'link', onclick: () => { state.listed.set(key, n + 200); render(); } }, `还有 ${rows.length - n} 个`)));
  return out;
}

function itemRow(i) {
  const li = el('li', {},
    cleanable(i) ? check([i], `选中 ${i.shown}`) : el('span'),
    el('span', { className: 'path', title: i.shown }, el('bdi', {}, i.shown)),
    el('span', { className: 'dim' }, ago(i.newest)),
    el('span', { className: 'dim', title: statusText(i.status) }, statusText(i.status)),
    el('span', { className: 'r', title: i.reclaim < i.bytes * 0.9 ? `占 ${size(i.bytes)}，有一部分和别处共享，删掉只腾出 ${size(i.reclaim)}` : '' },
      size(cleanable(i) ? i.reclaim : i.bytes)),
    el('button', { className: 'link', onclick: () => send({ cmd: 'reveal', id: i.id }) }, '打开位置'));
  if (i.outcomes) {
    const more = i.outcomes.count > i.outcomes.sample.length ? ` 等 ${i.outcomes.count} 个` : '';
    li.append(el('span', { className: 'found' }, `成果：${i.outcomes.sample.join('、')}${more}`));
  }
  return li;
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
  const show = state.report && !state.busy && !['home', 'stash', 'rules'].includes(state.view);
  $('foot').hidden = !show;
  if (!show) return;
  const list = pickedHere();
  const hold = sum(list.filter((i) => i.quarantine), free);
  $('picked').replaceChildren(list.length ? `已选 ${list.length} 项` : '还没有选中任何内容');
  if (hold >= 2 ** 20) $('picked').append(el('span', {}, `，其中 ${size(hold)} 先进暂存区`));
  $('clean').textContent = list.length ? `清理 ${size(sum(list, free))}` : '清理';
  $('clean').disabled = !list.length;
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
  const parts = [
    ['直接删除', list.filter((i) => !i.quarantine && !tree(i)), '不能恢复。都是会重新生成，或已经没用的内容。'],
    ['移除工作树', list.filter(tree), '目录删掉，分支保留，能重新检出。'],
    ['移到暂存区', list.filter((i) => i.quarantine), '随时能放回原处。清空暂存区后才腾出空间。'],
  ].filter(([, l]) => l.length);
  const found = sum(list, (i) => i.outcomes?.count || 0);
  const keep = el('input', { type: 'checkbox', checked: true });
  dialog(
    el('h2', {}, `清理 ${list.length} 项，共 ${size(sum(list, free))}`),
    el('dl', {}, ...parts.flatMap(([n, l, d]) => [el('dt', {}, n), el('dd', {}, `${l.length} 项，${size(sum(l, free))}。${d}`)])),
    found ? el('label', {}, keep, el('span', {}, `先把里面的 ${found} 个成果（报告、视频、文档）复制到“扫尾存档”文件夹`)) : null,
    el('div', { className: 'buttons' },
      el('button', { className: 'plain', onclick: close }, '取消'),
      el('button', {
        className: 'main', onclick: () => {
          dialog(el('h2', {}, '正在清理'), el('p', {}, '动手前会把每一项再检查一遍，请先不要关闭窗口。'));
          send({ cmd: 'clean', ids: list.map((i) => i.id), rescue: found > 0 && keep.checked });
        },
      }, '清理')),
  );
}

function showResult(s) {
  const missed = s.lines.filter((l) => l.outcome.kind === 'skipped' || l.outcome.kind === 'failed');
  const gained = s.free_after - s.free_before;
  dialog(
    el('h2', {}, s.deleted + s.quarantined > 0 || missed.length < s.lines.length ? '清理完成' : '这次没有清掉内容'),
    el('dl', {},
      el('dt', {}, '直接删除'), el('dd', {}, size(s.deleted)),
      el('dt', {}, '移到暂存区'), el('dd', {}, size(s.quarantined)),
      el('dt', {}, '磁盘可用'), el('dd', {}, `${size(s.free_before)} 变为 ${size(s.free_after)}` +
        (s.deleted - gained > 200 * 2 ** 20 ? '。系统可能要过几分钟才把空间全部放出来，其他程序也可能在同时写入。' : '')),
      ...(s.rescued ? [el('dt', {}, '存出成果'), el('dd', {}, `${s.rescued} 个　`, el('button', { className: 'link', onclick: () => send({ cmd: 'reveal', id: 'archive' }) }, '打开位置'))] : [])),
    missed.length ? el('ul', { className: 'log' }, el('li', {}, `有 ${missed.length} 项没清：`), ...missed.slice(0, 100).map((l) => el('li', {}, `${l.shown}：${l.outcome.text}`))) : null,
    el('div', { className: 'buttons' }, el('button', { className: 'main', onclick: close }, '好')),
  );
}

/* ── 暂存区 ── */
function stashPage() {
  const list = state.stash;
  if (!list.length) return el('p', { className: 'empty' }, '暂存区是空的。清理“要你看”的内容时，会先放到这里。');
  const total = size(sum(list, bytes));
  return el('div', {},
    el('div', { className: 'head' }, el('div', { style: 'flex:1' }, el('h1', {}, '暂存区'), el('p', { className: 'lead' }, `${total}，还占着磁盘。确认用不到了，再清空。`)),
      el('button', { className: 'plain danger', onclick: () => confirmPurge(list, `彻底删除暂存区的 ${list.length} 项，共 ${total}`) }, '清空暂存区')),
    ...list.map((e) => el('div', { className: 'stash' },
      el('div', {}, e.name, el('p', { title: e.from }, e.from)),
      el('span', {}, size(e.bytes)), el('span', { className: 'soft' }, when(e.at)),
      el('button', { className: 'link', onclick: () => send({ cmd: 'restore', id: e.id }) }, '放回原处'),
      el('button', { className: 'link danger', onclick: () => confirmPurge([e], `彻底删除“${e.name}”，${size(e.bytes)}`) }, '彻底删除'))));
}
function confirmPurge(list, title) {
  dialog(el('h2', {}, title), el('p', {}, '删除后不能恢复。'),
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
      d.style.gridTemplateColumns = '0 1fr';
      return d;
    }))));
}

/* ── 启动 ── */
document.querySelectorAll('.drag').forEach((d) => d.addEventListener('mousedown', (e) => { if (e.button === 0) send({ cmd: 'drag' }); }));
$('clean').addEventListener('click', confirmClean);
render();
send({ cmd: 'scan' });
