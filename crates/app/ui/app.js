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

const LEVEL = { safe: ['放心清', 'clear'], confirm: ['要你看', 'look'], keep: ['只提示', 'rest'] };
const state = { report: null, growth: null, stash: [], picked: new Set(), open: new Set(), listed: new Map(), busy: true, widths: {} };

const describe = (r) => r.why + (r.level === 'keep' ? '' : '清掉后：') + r.effect;
const cleanable = (i) => i.status.kind === 'ready' || i.status.kind === 'has_outcome';
const sum = (list, f) => list.reduce((n, i) => n + f(i), 0);
const free = (i) => i.reclaim;
const statusText = (s) => ({
  ready: '可以清', has_outcome: '里面有成果', recent: '最近还在用', in_use: '有程序在用',
  needs_quit: `退出 ${s.text} 后可清`, protected: s.text, keep: '只提示',
})[s.kind];

window.saowei = {
  receive(m) {
    if (m.type === 'report') {
      const first = !state.report || m.growth !== undefined;
      state.report = m.data;
      state.demo = m.demo;
      if (m.growth !== undefined) state.growth = m.growth;
      if (first) state.picked = new Set(m.data.items.filter((i) => i.preselect).map((i) => i.id));
      const alive = new Set(m.data.items.map((i) => i.id));
      state.picked = new Set([...state.picked].filter((id) => alive.has(id)));
      setBusy(false);
      render();
    } else if (m.type === 'stash') {
      state.stash = m.data;
      renderStash();
    } else if (m.type === 'cleaned') {
      showResult(m.data);
    } else if (m.type === 'disk') {
      if (state.report) { state.report.disk_free = m.free; renderHead(); }
    } else if (m.type === 'notice' || m.type === 'error') {
      setBusy(false);
      toast(m.text);
    }
  },
};

function setBusy(on) {
  state.busy = on;
  $('rescan').disabled = on;
  $('clean').disabled = on || state.picked.size === 0;
}
let toastTimer;
function toast(text) {
  $('toast').textContent = text;
  $('toast').classList.add('on');
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => $('toast').classList.remove('on'), 4500);
}

/* ── 清理 ── */
function groups() {
  const byRule = new Map(state.report.rules.map((r) => [r.id, []]));
  state.report.items.forEach((i) => byRule.get(i.rule).push(i));
  return state.report.agents
    .map((agent) => {
      const rules = state.report.rules.filter((r) => r.agent === agent.id && byRule.get(r.id).length)
        .map((rule) => ({ rule, items: byRule.get(rule.id) }));
      const items = rules.flatMap((r) => r.items);
      const clear = sum(items.filter((i) => i.preselect), free);
      const look = sum(items.filter((i) => cleanable(i) && !i.preselect), free);
      return { agent, rules, clear, look, total: sum(items, (i) => i.bytes) };
    })
    .filter((g) => g.total > 0)
    .sort((a, b) => b.total - a.total);
}

function render() {
  $('waiting').hidden = true;
  document.querySelector('.legend').hidden = false;
  renderHead();
  const all = groups();
  const max = Math.max(...all.map((g) => g.total), 1);
  $('rows').replaceChildren(...all.map((g) => agentRow(g, max)));
  requestAnimationFrame(() => document.querySelectorAll('.tail').forEach((t) => { t.style.width = t.dataset.w; }));
  renderFoot();
  renderRules();
}

function renderHead() {
  const r = state.report;
  const total = sum(r.items, (i) => i.bytes);
  const clear = sum(r.items.filter((i) => i.preselect), free);
  $('headline').textContent = `Agent 在这台 Mac 上留下了 ${size(total)}`;
  let sub = clear >= 2 ** 20 ? `其中 ${size(clear)} 可以放心清，已经勾好。` : '现在没有可以放心清的内容。';
  if (r.inuse_unknown) sub = '没查到哪些文件正在用，为了安全，这次都不能清。请重新扫描。';
  if (state.demo) sub = '现在是演示数据。' + sub;
  $('subline').textContent = sub;
  const used = r.disk_total ? 1 - r.disk_free / r.disk_total : 0;
  $('disk-bar').firstElementChild.style.width = `${used * 100}%`;
  $('disk-bar').setAttribute('aria-label', `磁盘已用 ${Math.round(used * 100)}%`);
  let t = `磁盘可用 ${size(r.disk_free)}，共 ${size(r.disk_total)}`;
  const g = state.growth;
  if (g && Math.abs(g.free_change) > 100 * 2 ** 20) t += `。比 ${when(g.since)} ${g.free_change < 0 ? '少' : '多'}了 ${size(Math.abs(g.free_change))}`;
  $('disk-text').textContent = t;
}

const NS = 'http://www.w3.org/2000/svg';
function tail(g) {
  const svg = document.createElementNS(NS, 'svg');
  svg.setAttribute('viewBox', '0 0 100 30');
  svg.setAttribute('preserveAspectRatio', 'none');
  svg.setAttribute('aria-hidden', 'true');
  const grad = document.createElementNS(NS, 'linearGradient');
  grad.id = `g-${g.agent.id}`;
  // 能清的画在尾巴尖上，清掉后尾巴就变短。
  const a = Math.max(0, 1 - (g.clear + g.look) / g.total);
  const b = Math.max(a, 1 - g.clear / g.total);
  for (const [at, c] of [[0, 'rest'], [a, 'rest'], [a, 'look'], [b, 'look'], [b, 'clear'], [1, 'clear']]) {
    const s = document.createElementNS(NS, 'stop');
    s.setAttribute('offset', at);
    s.style.stopColor = `var(--${c})`;
    grad.append(s);
  }
  const p = document.createElementNS(NS, 'path');
  p.setAttribute('d', 'M0 13C25 11 45 2 72 2C88 2 95 10 100 15C95 20 88 28 72 28C45 28 25 19 0 17Z');
  p.setAttribute('fill', `url(#${grad.id})`);
  svg.append(grad, p);
  return svg;
}

function agentRow(g, max) {
  const id = g.agent.id;
  const open = state.open.has(id);
  const width = `${Math.max(2, (g.total / max) * 100)}%`;
  const t = el('div', { className: 'tail' }, tail(g));
  t.style.width = state.widths[id] || width;
  t.dataset.w = state.widths[id] = width;
  const can = g.clear + g.look;
  const grew = state.growth?.agents[id] || 0;
  let note = can >= 2 ** 20 ? `能清 ${size(can)}` : '现在没有能清的';
  if (grew > 100 * 2 ** 20) note = `新增 ${size(grew)}，` + note;
  const btn = el('button', {
    className: 'row', 'aria-expanded': String(open),
    onclick: () => { open ? state.open.delete(id) : state.open.add(id); render(); },
  }, el('span', { className: 'name' }, g.agent.name), t,
  el('span', { className: 'size' }, el('b', {}, size(g.total)), el('span', {}, note)),
  el('span', { className: 'more', 'aria-hidden': 'true' }, '›'));
  const box = el('div', {}, btn);
  if (open) box.append(el('div', { className: 'detail' }, ...g.rules.sort(byUse).map(ruleBlock)));
  return box;
}
const byUse = (a, b) => canClean(b) - canClean(a) || sum(b.items, (i) => i.bytes) - sum(a.items, (i) => i.bytes);
const canClean = (r) => sum(r.items.filter(cleanable), free);

function check(items, label) {
  const on = items.filter((i) => state.picked.has(i.id)).length;
  const c = el('input', {
    type: 'checkbox', checked: on > 0 && on === items.length, disabled: !items.length || state.busy, 'aria-label': label,
    onchange: (e) => {
      items.forEach((i) => (e.target.checked ? state.picked.add(i.id) : state.picked.delete(i.id)));
      render();
    },
  });
  c.indeterminate = on > 0 && on < items.length;
  return c;
}

function ruleBlock({ rule, items }) {
  const can = items.filter(cleanable);
  const total = sum(items, (i) => i.bytes);
  const reasons = new Map();
  items.filter((i) => !cleanable(i) && i.status.kind !== 'keep').forEach((i) => {
    const t = i.status.kind === 'protected' ? '要保留' : statusText(i.status);
    reasons.set(t, (reasons.get(t) || 0) + i.bytes);
  });
  const why = [...reasons].filter(([, b]) => b >= 2 ** 20).map(([t, b]) => `${t} ${size(b)}`).join('，');
  const shown = state.listed.get(rule.id) || 0;
  const [label, cls] = LEVEL[rule.level];
  const block = el('div', { className: 'rule' },
    rule.level === 'keep' ? el('span') : check(can, `选中${rule.name}`),
    el('div', {}, el('h3', {}, rule.name), el('span', { className: 'level' }, el('i', { className: cls }), label),
      el('p', {}, describe(rule))),
    el('div', { className: 'num' }, el('b', {}, rule.level === 'keep' ? size(total) : `能清 ${size(sum(can, free))}`),
      rule.level === 'keep' ? null : el('span', {}, `共 ${size(total)}`)),
    el('div', { className: 'wide' }, el('button', {
      className: 'link', onclick: () => { state.listed.set(rule.id, shown ? 0 : 60); render(); },
    }, shown ? '收起' : `查看 ${items.length} 项`), why ? el('span', { className: 'dim' }, `　${why}`) : null));
  if (shown) {
    const sorted = [...items].sort((a, b) => cleanable(b) - cleanable(a) || b.bytes - a.bytes);
    const ul = el('ul', { className: 'items wide' }, ...sorted.slice(0, shown).map(itemRow));
    if (sorted.length > shown) {
      ul.append(el('li', {}, el('span'), el('button', {
        className: 'link', onclick: () => { state.listed.set(rule.id, shown + 200); render(); },
      }, `还有 ${sorted.length - shown} 项`)));
    }
    block.append(ul);
  }
  return block;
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

const pickedItems = () => state.report.items.filter((i) => state.picked.has(i.id) && cleanable(i));

function renderFoot() {
  const list = pickedItems();
  const total = sum(list, free);
  const hold = sum(list.filter((i) => i.quarantine), free);
  document.querySelector('footer').hidden = $('agents').hidden;
  $('picked').replaceChildren(list.length ? `已选 ${list.length} 项，共 ${size(total)}` : '还没有选中任何内容');
  if (hold >= 1024) $('picked').append(el('span', {}, `　其中 ${size(hold)} 先进暂存区，清空暂存区后才腾出空间`));
  $('clean').textContent = list.length ? `清理 ${size(total)}` : '清理';
  $('clean').disabled = state.busy || !list.length;
}

/* ── 确认和结果 ── */
function dialog(...kids) {
  $('dialog').replaceChildren(...kids);
  if (!$('dialog').open) $('dialog').showModal();
}
const close = () => $('dialog').close();

function confirmClean() {
  const list = pickedItems();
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
          setBusy(true);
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
function renderStash() {
  const list = state.stash;
  $('stash-count').textContent = list.length ? ` ${list.length}` : '';
  if (!list.length) {
    $('stash').replaceChildren(el('p', { className: 'empty' }, '暂存区是空的。清理“要你看”的内容时，会先放到这里。'));
    return;
  }
  const total = size(sum(list, (e) => e.bytes));
  $('stash').replaceChildren(
    el('div', { className: 'bar' }, el('p', {}, `这里的 ${total} 还占着磁盘。确认用不到了，再清空。`),
      el('button', { className: 'link danger', onclick: () => confirmPurge(list, `彻底删除暂存区的 ${list.length} 项，共 ${total}`) }, '清空暂存区')),
    el('div', { className: 'plate' }, ...list.map((e) => el('div', { className: 'stash-row' },
      el('div', { style: 'min-width:0' }, el('b', {}, e.name), el('p', { title: e.from }, e.from)),
      el('span', {}, size(e.bytes)), el('span', {}, when(e.at)),
      el('button', { className: 'link', onclick: () => send({ cmd: 'restore', id: e.id }) }, '放回原处'),
      el('button', { className: 'link danger', onclick: () => confirmPurge([e], `彻底删除“${e.name}”，${size(e.bytes)}`) }, '彻底删除')))),
  );
}
function confirmPurge(list, title) {
  dialog(el('h2', {}, title), el('p', {}, '删除后不能恢复。'),
    el('div', { className: 'buttons' }, el('button', { className: 'plain', onclick: close }, '取消'),
      el('button', { className: 'main', onclick: () => { close(); send({ cmd: 'purge', ids: list.map((e) => e.id) }); } }, '彻底删除')));
}

/* ── 清理清单 ── */
function renderRules() {
  const { agents, rules } = state.report;
  $('rules').replaceChildren(
    el('p', { style: 'color:var(--soft)' }, '扫尾只处理下面列出的位置。没列出来的，不会读，也不会动。'),
    ...agents.flatMap((a) => [el('h2', {}, a.name), el('div', { className: 'plate' }, ...rules.filter((r) => r.agent === a.id).map((r) => {
      const [label, cls] = LEVEL[r.level];
      const base = r.base.replace('{home}', '~').replace('{tmp}', '/private/tmp').replace('-{uid}', '-用户编号');
      const where = r.kind === 'worktree' ? '各项目里的 .claude/worktrees' : `${base} 下的 ${r.paths.join('、')}`;
      return el('div', { className: 'rule' }, el('div', {}, el('h3', {}, r.name), el('span', { className: 'level' }, el('i', { className: cls }), label),
        el('p', {}, describe(r)), el('p', {}, `位置：${where}`)));
    }))]),
  );
}

/* ── 启动 ── */
document.querySelectorAll('[role=tab]').forEach((tab) => tab.addEventListener('click', () => {
  document.querySelectorAll('[role=tab]').forEach((t) => t.setAttribute('aria-selected', String(t === tab)));
  ['agents', 'stash', 'rules'].forEach((v) => { $(v).hidden = v !== tab.dataset.view; });
  document.querySelector('footer').hidden = !state.report || tab.dataset.view !== 'agents';
}));
$('rescan').addEventListener('click', () => {
  setBusy(true);
  $('subline').textContent = '正在重新扫描，大约要十几秒。';
  send({ cmd: 'scan' });
});
$('clean').addEventListener('click', confirmClean);
renderStash();
setBusy(true);
send({ cmd: 'scan' });
