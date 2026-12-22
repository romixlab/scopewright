// Controls of the panels, each drawn in SVG at a place. `st` is the state of a control:
// ok, busy (under way), wait (no answer yet), no (refused now, with a reason), none (never on this device), gone, warn, bad.
const lg = (v, a, b) => Math.log(v / a) / Math.log(b / a), unlg = (f, a, b) => a * (b / a) ** Math.max(0, Math.min(1, f));
const nice = v => { const e = 10 ** Math.floor(Math.log10(v)), m = v / e; return (m < 2 ? Math.round(m * 20) / 20 : Math.round(m * 10) / 10) * e; };
const fmtT = v => v == null ? ['–', 'ms'] : v < .9995e-3 ? [num(v * 1e6, 0), 'µs'] : v < .9995 ? [num(v * 1e3, v < .0999 ? 1 : 0), 'ms'] : [num(v, v < 9.995 ? 2 : 1), 's'];
const isDim = st => st === 'gone' || st === 'wait' || st === 'none' || st === 'no';
const dragX = (name, set) => (s, e, el) => { const b = el.querySelector(`[data-p="${name}"]`).getBoundingClientRect(); set(s, Math.max(0, Math.min(1, (e.clientX - b.left) / b.width)), e); };
const area = (x, y, w, h, tp, o = {}) => `<rect class="hit" x="${x}" y="${y}" width="${w}" height="${h}" rx="2"${tp}${o.p ? ` data-p="${o.p}"` : ''}${o.act ? ` data-act="${o.act}" tabindex="0" role="button"` : ''}${o.v != null ? ` data-v="${o.v}"` : ''}${o.drag ? ` data-drag="${o.drag}" tabindex="0" role="slider"` : ''}${o.l ? ` data-l="${o.l}"` : ''}${o.no ? ' style="cursor:not-allowed"' : ''}/>`;
const wide = s => String(s).length * 6.05;
// a section: a hairline, an icon in the first column, its name
const sec = (y, W, ic, name, tone, right = '') => L(`M0 ${y + .5}H${W}`, V('line'), 1) + iconAt(ic, 10, y + 8, V(tone)) + T(32, y + 19, name, 's') + right;
// a button that does something once
function btn(x, y, w, label, tp, o = {}) {
  const st = o.st ?? 'ok', c = { ok: V('ink'), busy: V('info'), warn: V('warn'), bad: V('error') }[st] ?? V('ink4'), h = o.h ?? 24;
  return R(x, y, w, h, { f: st === 'busy' ? V('infobg') : isDim(st) ? 'url(#hatch)' : V('raised'), s: isDim(st) ? V('line') : st === 'ok' ? V('line2') : c }) + (st === 'busy' && o.p != null ? `<rect x="${x + 1}" y="${y + h - 3}" width="${(w - 2) * o.p}" height="2" fill="${V('info')}"/>` : '')
    + (o.icon ? iconAt(o.icon, x + 5, y + h / 2 - 7, c) : '') + T(o.icon ? x + 23 : x + w / 2, y + h / 2 + 4, label, 's', o.icon ? 'start' : 'middle', c) + area(x, y, w, h, tp, { act: isDim(st) ? '' : o.act, v: o.v, no: isDim(st), l: o.l });
}
// one of a few: the choice has a thin red bar as its lower edge
function seg(x, y, w, list, sel, o = {}) { // list: [label, tip, why not]
  const h = o.h ?? 24, st = o.st ?? 'ok', cw = o.widths ?? list.map(() => w / list.length); let g = R(x, y, w, h, { f: V('well'), s: isDim(st) ? V('line') : V('line2') }), cx = x;
  list.forEach(([lab, tp, no], k) => {
    const on = k === sel, n = no || isDim(st), wk = cw[k]; if (k) g += L(`M${cx} ${y}v${h}`, V('line'), 1);
    if (n && !on) g += `<rect x="${cx + .5}" y="${y + .5}" width="${wk - 1}" height="${h - 1}" fill="url(#hatch)"/>`;
    if (on) g += `<rect x="${cx + .5}" y="${y + .5}" width="${wk - 1}" height="${h - 1}" fill="${isDim(st) ? V('hover') : V('wash')}"/><rect x="${cx}" y="${y + h - 2}" width="${wk}" height="2" fill="${isDim(st) ? V('ink4') : V('accent')}"/>`;
    g += (o.pic ? o.pic(k, cx, on, n) : T(cx + wk / 2, y + h / 2 + 4, lab, 's', 'middle', V(n && !on ? 'ink4' : on && !isDim(st) ? 'ink' : isDim(st) ? 'ink3' : 'ink2')))
      + area(cx, y, wk, h, tip(o.name ? o.name + ': ' + lab : lab, '', no || tp || ''), { act: n ? '' : o.act, v: k, no: n && !on }); cx += wk;
  }); return g;
}
// something that is on or off and says so with a light
function onoff(x, y, w, on, words, tp, o = {}) {
  const st = o.st ?? 'ok', tone = st === 'busy' ? 'info' : st === 'bad' ? 'error' : on && !isDim(st) ? 'good' : 'off', h = 24;
  return R(x, y, w, h, { f: st === 'no' || st === 'none' ? 'url(#hatch)' : V('well'), s: isDim(st) ? V('line') : V('line2') }) + ledAt(x + 12, y + h / 2, tone, 8, st === 'busy' ? o.p ?? .3 : null) + T(x + 22, y + h / 2 + 4, st === 'wait' ? '–' : words[on ? 0 : 1], '', 'start', V(tone === 'off' ? 'ink3' : tone)) + area(x, y, w, h, tp, { act: isDim(st) ? '' : o.act, v: o.v, no: isDim(st), l: o.l });
}
// a live value on its scale: the last 8 s as a pale band, the peak as a tick, the limit as a mark that is dragged
function gauge(x, y, w, q, tp, o = {}) { // q: v lo hi peak lim top tone
  const st = o.st ?? 'ok', X = v => x + Math.max(0, Math.min(1, v / q.top)) * w, c = st === 'gone' || st === 'wait' ? V('ink4') : V(q.tone), h = 12; let g = R(x, y, w, h, { f: V('well'), s: V('line'), r: 2 });
  if (q.lim != null) g += `<rect x="${X(q.lim)}" y="${y + .5}" width="${Math.max(0, x + w - X(q.lim) - .5)}" height="${h - 1}" fill="url(#hatch)"/>`;
  if (q.v != null) g += (q.hi != null ? `<rect x="${X(q.lo)}" y="${y + 2}" width="${Math.max(1, X(q.hi) - X(q.lo))}" height="${h - 4}" fill="${c}" opacity=".3"/>` : '') + `<rect x="${x}" y="${y + 4}" width="${X(q.v) - x}" height="${h - 8}" fill="${c}"/>` + (q.peak && q.peak <= q.top ? L(`M${X(q.peak)} ${y + 1.5}v${h - 3}`, c, 1.4) : '');
  const lx = q.lim == null ? x + w : X(q.lim), lc = st === 'bad' ? V('error') : isDim(st) ? V('ink4') : V('ink');
  g += q.nolim ? '' : (q.lim == null ? '' : L(`M${lx} ${y - 3}v${h + 6}`, lc, 1.6)) + `<path d="M${lx - 4.500} ${y - 6}h9l-4.500 5.500Z" fill="${q.lim == null ? V('surface') : lc}" stroke="${q.lim == null ? V('ink3') : lc}"/>`;
  return g + area(x, y - 7, w, h + 12, tp, { p: o.drag ?? 'gauge', drag: isDim(st) ? '' : o.drag, l: o.l, no: isDim(st) });
}
// a time that is off, drawn as the dip it makes; its end is dragged on a logarithmic scale
function dips(x, y, w, q, tp, o = {}) { // q: v a b rows:[tone, dips], rh: height of a row, prog, ticks
  const st = o.st ?? 'ok', x0 = x + 14, W = w - 14, xe = x0 + lg(q.v, q.a, q.b) * W, rh = q.rh ?? 16; let g = '';
  const H = q.rows.length * rh + 6; g += R(x, y, w, H, { f: V('well'), s: V('line'), r: 2 });
  for (const [v, lab] of q.ticks) { const tx = x0 + lg(v, q.a, q.b) * W; g += L(`M${tx} ${y + 1}v${H - 2}`, V('grid'), 1) + T(Math.min(tx, x + w - wide(lab) / 2), y + H + 11, lab, 'k', 'middle'); }
  if (q.prog != null) g += `<rect x="${x0}" y="${y + 1}" width="${(xe - x0) * q.prog}" height="${H - 2}" fill="${V('info')}" opacity=".2"/>` + L(`M${x0 + (xe - x0) * q.prog} ${y + 1}v${H - 2}`, V('info'), 1.4);
  q.rows.forEach(([tone, on], k) => { const t = y + 7 + (rh - 16) / 2 + k * rh, c = isDim(st) ? V('ink4') : V(tone); g += on ? L(`M${x + 1} ${t}H${x0}V${t + 9}H${xe}V${t}H${x + w - 1}`, c, 1.6, 'stroke-linejoin="round"') : L(`M${x + 1} ${t}H${x + w - 1}`, c, 1.2, 'opacity=".55"'); });
  g += L(`M${xe} ${y - 2}v${H + 2}`, isDim(st) ? V('ink4') : V('ink'), 1.2) + `<path d="M${xe - 4.500} ${y - 6}h9l-4.500 5.500Z" fill="${isDim(st) ? V('ink4') : V('ink')}"/>`;
  return g + area(x0, y - 7, W, H + 8, tp, { p: o.drag ?? 'dips', drag: isDim(st) ? '' : o.drag, no: isDim(st) });
}
// what this device never offers, in one quiet line
const never = (what, why) => `<span style="flex:1"></span><span class="why"${tip('Not on this device', '', why)}>Not here: ${what}</span>`;
const frame = (s, W, H, g, foot, extra) => `<div class="card" style="width:${W + 2}px">${head(s, extra)}<svg width="${W}" height="${H}" viewBox="0 0 ${W} ${H}">${HATCH}${g}</svg><footer>${foot}</footer></div>`;
const footFor = s => s.link === 'gone' ? '<span class="t-error">Not on USB since 8 s.</span> The last values stay, greyed.' : s.note ? `<span class="t-warn">Refused.</span> ${esc(s.note)}` : s.link === 'wait' ? 'Reads the state of every part.' : '';
const stOf = s => s.link === 'live' ? 'ok' : s.link;
const still = (x, y, html) => `<div class="drawn-tip" style="left:${x}px;top:${y}px">${html}</div>`; // a tooltip drawn into a picture
