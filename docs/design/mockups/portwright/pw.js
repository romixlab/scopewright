// Shared pieces of the Portwright panel mockups: the theme, icons, lights, numbers, tooltips, one device model and
// its scenarios. Mockup only: nothing here is the app's code.
const Q = new URLSearchParams(location.search);
document.documentElement.className = Q.has('light') ? 'light' : 'dark';
const STILL = Q.has('still'); // no motion, for pictures
const esc = s => String(s).replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/"/g, '&quot;');
const V = n => `var(--${n})`;

// ---- icons: one 14 px box, one 1.3 px stroke
const P = {
  power: '<path d="M7 1.800v5M4 3.600a4.600 4.600 0 1 0 6 0"/>', meter: '<path d="M1.800 10.500a5.500 5.500 0 1 1 10.400 0M7 9l2.500-3.500"/>',
  pd: '<path d="M7.800 1.500 3.500 7.800h3L5.800 12.500l4.700-6.500h-3Z"/>', pins: '<path d="M2 4.500h10v5H2zM4.500 9.500v3M7 9.500v3M9.500 9.500v3"/>',
  data: '<path d="M7 12V2M5.200 3.800 7 2l1.800 1.800M7 9.500 3.500 7.500V6M7 8l3.500-2V4.500"/>', hub: '<rect x="4.500" y="1.800" width="5" height="4"/><path d="M7 5.800v2.700M2.500 12V8.500h9V12M7 8.500V12"/>',
  plug: '<rect x="1.500" y="4.500" width="11" height="5" rx="2.500"/><path d="M4.500 7h5"/>', chip: '<rect x="3.500" y="3.500" width="7" height="7"/><path d="M5.500 3.500v-2M8.500 3.500v-2M5.500 12.500v-2M8.500 12.500v-2M3.500 5.500h-2M3.500 8.500h-2M12.500 5.500h-2M12.500 8.500h-2"/>',
  gear: '<circle cx="7" cy="7" r="2"/><circle cx="7" cy="7" r="4.300" stroke-dasharray="1.900 1.480" stroke-width="2"/>', find: '<circle cx="7" cy="7" r="1.500" fill="currentColor"/><path d="M4 4a4.200 4.200 0 0 0 0 6M10 4a4.200 4.200 0 0 1 0 6M2 2.300a7 7 0 0 0 0 9.400M12 2.300a7 7 0 0 1 0 9.400"/>',
  cycle: '<path d="M1.500 4h3v6h5V4h3"/>', relay: '<path d="M1.500 9.500h3l5-5M9.500 9.500h3"/>', log: '<path d="M2 3.500h10M2 7h7M2 10.500h9"/>', fold: '<path d="M4 5.500 7 8.500l3-3"/>',
  watt: '<path d="M1.800 12V9l3.200-4 3 3 4.200-5.500V12Z"/>', reset: '<path d="M3 5a4.700 4.700 0 1 1-.6 3.200M2.500 2v3.300h3.300"/>', update: '<path d="M7 2v7M4 6l3 3 3-3M2.500 12h9"/>', warn: '<path d="M7 2 12.500 11.500h-11ZM7 5.500v3M7 9.800v.6"/>',
};
const icon = (k, c = 'currentColor', s = 14) => `<svg width="${s}" height="${s}" viewBox="0 0 14 14" fill="none" stroke="currentColor" stroke-width="1.3" style="color:${c};flex:none">${P[k]}</svg>`;
const iconAt = (k, x, y, c = V('ink3')) => `<g transform="translate(${x} ${y})" fill="none" stroke="currentColor" stroke-width="1.3" style="color:${c}">${P[k]}</g>`;

// ---- lights: a dot with two glow rings; work under way is a pie that fills
function ledAt(cx, cy, tone, d = 8, p) {
  const c = V(tone), g = d * .9, ring = (e, o) => tone === 'off' ? '' : `<circle cx="${cx}" cy="${cy}" r="${d / 2 + g * e}" fill="${c}" opacity="${o}"/>`;
  let dot = `<circle cx="${cx}" cy="${cy}" r="${d / 2}" fill="${c}"/>`;
  if (p != null) {
    const a = 2 * Math.PI * Math.min(p, .999), q = d * .56, i = q - .6;
    dot = `<circle cx="${cx}" cy="${cy}" r="${q}" fill="var(--surface)" stroke="${c}" stroke-width="1.2"/><path d="M${cx} ${cy}V${cy - i}A${i} ${i} 0 ${a > Math.PI ? 1 : 0} 1 ${cx + i * Math.sin(a)} ${cy - i * Math.cos(a)}Z" fill="${c}"/>`;
  }
  return ring(.5, .12) + ring(.25, .25) + dot;
}
const led = (tone, p, d = 8) => `<svg width="${d * 1.9}" height="${d * 1.9}" style="flex:none">${ledAt(d * .95, d * .95, tone, d, p)}</svg>`;
const state = (tone, word, p) => `<span class="st t-${tone}">${led(tone, p)}${esc(word)}</span>`;

// ---- numbers: monospace, a real minus sign, thin space between thousands, a dash for no value
const group = s => { const [a, b] = s.split('.'); return a.replace(/\B(?=(\d{3})+$)/g, '\u2009') + (b ? '.' + b : ''); };
const num = (v, dec) => v == null ? '–' : (v < 0 ? '−' : '') + group(Math.abs(v).toFixed(dec));
const fmtI = i => i == null ? ['–', 'mA'] : Math.abs(i) >= 1.2 ? [num(i, 3), 'A'] : [num(i * 1e3, 1), 'mA'];
const fmtP = p => p == null ? ['–', 'mW'] : Math.abs(p) >= 1.2 ? [num(p, 3), 'W'] : [num(p * 1e3, 0), 'mW'];
const fmtV = v => [num(v, 3), 'V'];

// ---- SVG
const T = (x, y, s, cls = '', a = 'start', fill) => `<text x="${x}" y="${y}" class="${cls}" text-anchor="${a}"${fill ? ` style="fill:${fill}"` : ''}>${esc(s)}</text>`;
const NU = (x, y, [v, u], cls = 'mid', gap = 4, fill) => T(x, y, v, cls, 'end', fill) + T(x + gap, y, u, 'u');
const L = (d, c, w = 1.5, x = '') => `<path d="${d}" fill="none" stroke="${c}" stroke-width="${w}" ${x}/>`;
const R = (x, y, w, h, o = {}) => `<rect x="${x}" y="${y}" width="${w}" height="${h}" rx="${o.r ?? 3}" fill="${o.f ?? 'none'}" stroke="${o.s ?? 'none'}" stroke-width="${o.w ?? 1}" ${o.x ?? ''}/>`;
const tip = (t, v, lines = [], foot = '') => ` data-tip="${esc(`<div class="t">${esc(t)}${v ? `<b>${esc(v)}</b>` : ''}</div>${[].concat(lines).map(l => `<div class="l">${esc(l)}</div>`).join('')}${foot ? `<div class="f">${esc(foot)}</div>` : ''}`)}"`;
const hit = (x, y, w, h, tp, o = {}) => `<rect class="hit" x="${x}" y="${y}" width="${w}" height="${h}" rx="3"${tp}${o.act ? ` data-act="${o.act}" tabindex="0" role="button"` : ''}${o.drag ? ` data-drag="${o.drag}"` : ''}${o.l ? ` data-l="${o.l}"` : ''}/>`;
const HATCH = '<defs><pattern id="hatch" width="5" height="5" patternUnits="userSpaceOnUse" patternTransform="rotate(45)"><path d="M0 0V5" stroke="var(--line2)" stroke-width="1"/></pattern></defs>';
// a contact between (x,y) and (x+w,y): closed it is the wire, open the lever stands up
const contact = (x, y, w, on, c, sw = 3) => `<circle cx="${x}" cy="${y}" r="3.500" fill="var(--surface)" stroke="${on ? c : V('ink3')}" stroke-width="1.5"/><circle cx="${x + w}" cy="${y}" r="3.500" fill="var(--surface)" stroke="${on ? c : V('ink3')}" stroke-width="1.5"/>`
  + (on == null ? L(`M${x + 5} ${y}H${x + w - 5}`, V('ink4'), 2, 'stroke-dasharray="2 5"') : on ? L(`M${x + 3} ${y}H${x + w - 3}`, c, sw) : L(`M${x + 3} ${y - 1}L${x + w - 5} ${y - w * .42}`, V('ink2'), 2.2, 'stroke-linecap="round"'));

// ---- the device model and its scenarios
let seed = 7; const rnd = () => (seed = (seed * 16807) % 2147483647) / 2147483647;
const N = 160; // samples of the short trace: 8 s at 20 per second
const load = { board: k => .0465 + (k % 34 < 4 ? .041 : 0) + (k % 80 > 70 ? .02 : 0) + rnd() * .004, phone: k => 1.41 + .03 * Math.sin(k / 9) + (k % 50 < 6 ? -.09 : 0) + rnd() * .012, pd: k => .45 + .008 * Math.sin(k / 7) + rnd() * .006, none: () => (rnd() - .5) * .0004 };
const trace = (f, cut) => [...Array(N)].map((_, k) => cut != null && k >= cut ? load.none(k) : load[f](k));
function model(o = {}) {
  seed = 7;
  const s = { link: 'live', label: 'board', serial: '0035002B3133510A37363436', path: '3-2.1', fw: '0.25.0', vin: 5.077, load: 'board', plug: { state: 'on', mode: 'on', maxV: 5.5, maxI: null, since: '12 min' }, off: 500, data: true,
    orient: 'normal', sbu: { fn: 'swd', word: 'SWD', detail: '4.0 MHz', a: 'SWCLK', b: 'SWDIO' }, vio: 3.3, hdr: { fn: 'uart', word: 'UART', detail: '115 200 baud', vbus: false, relay: false }, hub: 'attached', pd: { state: 'off' }, peak: .621, cycle: null, k: N, note: '', ...o };
  if (s.link === 'wait') s.peak = null;
  s.trace ??= trace(s.load, s.cut); s.i = s.plug.state === 'on' ? s.trace[N - 1] : 0; if (s.vin === null) s.i = null;
  return s;
}
const auto = (a, v = 5.5, st = 'on') => ({ state: st, mode: 'auto', maxV: v, maxI: a, maxP: a * v, since: '3 min' });
const CASES = {
  live: ['Live: a development board runs, SWD on the SBU pins', () => model()],
  phone: ['Live with a limit: a phone charges, cut above 2 A', () => model({ label: 'phone', load: 'phone', vin: 5.041, plug: auto(2), sbu: { fn: 'off' }, hdr: { fn: 'uart', word: 'UART', detail: '115 200 baud', vbus: true, relay: false }, peak: 1.468 })],
  pd: ['A PD contract: the source holds plug VBUS', () => model({ label: 'phone', load: 'pd', vin: 5.041, plug: { ...auto(.625), held: 'pd' }, sbu: { fn: 'off' }, pd: { state: 'contract', cc: 1, v: 5, a: .5, max: 3 }, peak: .463 })],
  cycle: ['A power cycle under way: off for 500 ms', () => model({ plug: { state: 'off', mode: 'on', maxV: 5.5, since: '' }, cut: 150, cycle: { t: .31, off: 500 } })],
  trip: ['Guard trip: the phone drew more than 1 A', () => model({ label: 'phone', load: 'phone', vin: 5.081, plug: { ...auto(1, 5.5, 'trip'), why: 'over-current', at: '1.412 A', since: '14 s ago' }, cut: 60, sbu: { fn: 'off' }, peak: 1.468 })],
  vin: ['The computer side rose to 9 V: refused', () => model({ vin: 9.04, plug: { state: 'trip', mode: 'on', maxV: 5.5, why: 'over-voltage', at: '9.040 V', since: '2 s ago' }, cut: 122 })],
  off: ['Just plugged in: everything is off', () => model({ label: '', load: 'none', vin: 5.08, plug: { state: 'off', mode: 'off', maxV: 5.5, since: '' }, sbu: { fn: 'off' }, peak: 0 })],
  wait: ['The computer has the dongle, the first values are on their way', () => model({ link: 'wait', load: 'none', vin: null, plug: { state: 'unknown', mode: 'off' }, sbu: { fn: 'unknown' }, hdr: { fn: 'unknown' }, hub: 'unknown', pd: { state: 'unknown' }, data: null, trace: [] })],
  gone: ['The dongle left USB: the last values stay, greyed', () => model({ link: 'gone' })],
};
const LINK = { live: ['good', 'live'], wait: ['info', 'reading'], gone: ['error', 'gone 8 s'], old: ['warn', 'old firmware'] };
// the wire from the computer: alive, in trouble above the limit, or not known
const inTone = s => s.vin == null || s.link !== 'live' ? V('line2') : s.vin > (s.plug.maxV ?? 5.5) ? V('error') : V('good');
const plugTone = s => s.cycle ? ['info', `off ${Math.round(s.cycle.t * s.cycle.off)} ms`, s.cycle.t] : { on: ['good', 'on'], off: ['off', 'off'], trip: ['error', 'tripped'], fault: ['error', 'fault'], unknown: ['off', '–'] }[s.plug.state];
const holdsPlug = s => s.plug.held ? 'The PD source drives plug VBUS. Switch the source off first.' : s.link === 'gone' ? 'The dongle is not on USB.' : s.link === 'wait' ? 'Waits for the first values.' : s.plug.maxV && s.vin > s.plug.maxV ? `The computer side has ${num(s.vin, 2)} V, above the limit of ${num(s.plug.maxV, 1)} V.` : '';
const ACTS = {
  plug(s) { const no = holdsPlug(s); if (no) { s.note = no; return; } const on = s.plug.state === 'on'; s.plug.state = on ? 'off' : 'on'; if (on) s.plug.mode0 = s.plug.mode; s.plug.mode = on ? 'off' : s.plug.maxI ? 'auto' : 'on'; s.plug.since = 'now'; s.note = ''; },
  cycle(s) { if (s.plug.state !== 'on' || holdsPlug(s)) { s.note = holdsPlug(s) || 'Plug VBUS is off, so there is nothing to cycle.'; return; } s.plug.state = 'off'; s.cycle = { t: 0, off: s.off }; s.note = ''; },
  data(s) { if (s.data != null && s.link === 'live') s.data = !s.data; }, hvbus(s) { if (s.link === 'live') s.hdr.vbus = !s.hdr.vbus; }, relay(s) { if (s.link === 'live') s.hdr.relay = !s.hdr.relay; },
};
function tick(s) {
  if (s.link !== 'live') return; s.k++;
  if (s.cycle && (s.cycle.t += 50 / s.cycle.off) >= 1) { s.cycle = null; s.plug.state = 'on'; s.k0 = s.k; }
  const on = s.plug.state === 'on', i = on ? load[s.load === 'none' ? 'board' : s.load](s.k) + (s.k0 === s.k ? .5 : 0) : load.none();
  s.trace.push(i); s.trace.shift(); if (s.k % 4 === 0 || s.k0 === s.k) s.i = i;
  if (on && s.plug.maxI && Math.abs(i) > s.plug.maxI) Object.assign(s.plug, { state: 'trip', why: 'over-current', at: fmtI(i).join(' '), since: 'now' });
}

// ---- the current trace with its limit as a mark that is dragged on the live current
function traceSvg(s, x, y, w, h, o = {}) {
  const lim = s.plug.maxI, top = o.top ?? scaleTop(s), Y = i => y + h - 3 - Math.max(0, i) / top * (h - 8), n = s.trace.length, dim = s.link === 'gone';
  const pts = s.trace.map((i, k) => `${(x + k / (N - 1) * w).toFixed(1)} ${Y(i).toFixed(1)}`), c = dim ? V('ink4') : V('amp');
  let g = R(x, y, w, h, { f: V('well'), s: V('line'), r: 2 });
  if (n) g += `<path d="M${x} ${y + h}L${pts.join('L')}L${x + w} ${y + h}Z" fill="${c}" opacity=".13"/>` + L('M' + pts.join('L'), c, 1.3, 'stroke-linejoin="round"');
  if (lim && !o.nolimit) { const ly = Y(lim), tc = s.plug.state === 'trip' && s.plug.why === 'over-current' ? V('error') : V('ink2'); g += L(`M${x} ${ly}H${x + w}`, tc, 1.2, 'stroke-dasharray="4 3"') + `<path d="M${x + w + 7} ${ly - 5}v10l-7 -5Z" fill="${tc}"/>`; }
  return { g, Y, top };
}
const scaleTop = s => { const m = Math.max(s.plug.maxI ?? 0, .04, ...s.trace) * 1.18; return [.05, .1, .2, .5, 1, 1.5, 2, 2.5, 3.5].find(t => t >= m) ?? 3.5; };

// ---- live cards: a card redraws from its model; a click, a drag and a hover are found by data attributes
const LIVE = [];
function card(draw, s, o = {}) { const id = LIVE.length; LIVE.push({ draw, s, run: o.run && !STILL }); return `<div class="live" data-id="${id}">${draw(s)}</div>`; }
const KEYED = '[data-act],[data-drag]';
function redraw(id) {
  const c = LIVE[id], el = document.querySelector(`[data-id="${id}"]`), at = [...el.querySelectorAll(KEYED)].indexOf(document.activeElement);
  el.innerHTML = c.draw(c.s); mark(el); if (at >= 0) el.querySelectorAll(KEYED)[at]?.focus({ preventScroll: true });
}
let HL = null, drag = null, over = null;
const mark = el => el.querySelectorAll('[data-l]').forEach(e => e.classList.toggle('hl', HL != null && e.dataset.l === HL));
function start() {
  document.body.insertAdjacentHTML('beforeend', '<div id="tip"></div>');
  const tipEl = document.getElementById('tip');
  addEventListener('pointerdown', e => {
    const t = e.target.closest('[data-act],[data-drag]'), box = t?.closest('[data-id]'); if (!box) return;
    const id = +box.dataset.id, s = LIVE[id].s;
    if (t.dataset.drag) { drag = { id, kind: t.dataset.drag }; e.preventDefault(); move(e); } else { (LIVE[id].draw.acts?.[t.dataset.act] ?? ACTS[t.dataset.act])?.(s, t); redraw(id); }
  });
  const move = e => { const c = LIVE[drag.id]; c.draw.drags?.[drag.kind]?.(c.s, e, document.querySelector(`[data-id="${drag.id}"]`)); redraw(drag.id); };
  addEventListener('keydown', e => { // Enter and Space press a control, the arrows move a mark by one point
    const t = document.activeElement, box = t?.closest?.('[data-id]'); if (!box || !t.matches(KEYED)) return;
    const id = +box.dataset.id, c = LIVE[id];
    if ((e.key === 'Enter' || e.key === ' ') && t.dataset.act) { e.preventDefault(); (c.draw.acts?.[t.dataset.act] ?? ACTS[t.dataset.act])?.(c.s, t); redraw(id); }
    const step = { ArrowLeft: -1, ArrowDown: -1, ArrowRight: 1, ArrowUp: 1 }[e.key];
    if (step && t.dataset.drag) { e.preventDefault(); c.draw.keys?.[t.dataset.drag]?.(c.s, step); redraw(id); }
  });
  addEventListener('pointerup', () => drag = null);
  addEventListener('pointermove', e => {
    if (drag) return move(e);
    const l = e.target.closest?.('[data-l]')?.dataset.l ?? null; if (l !== HL) { HL = l; document.querySelectorAll('[data-id]').forEach(mark); }
    const t = e.target.closest?.('[data-tip]'); over = t; if (!t) { tipEl.style.visibility = 'hidden'; return; }
    tipEl.innerHTML = t.dataset.tip; const b = t.getBoundingClientRect(), r = tipEl.getBoundingClientRect();
    tipEl.style.left = Math.max(6, Math.min(b.left, innerWidth - r.width - 6)) + 'px'; tipEl.style.top = (b.bottom + 6 + r.height > innerHeight ? b.top - r.height - 6 : b.bottom + 6) + 'px'; tipEl.style.visibility = 'visible';
  });
  if (!STILL) setInterval(() => LIVE.forEach((c, id) => { if (c.run) { (c.draw.tick ?? tick)(c.s); redraw(id); } }), 50);
}
const limitDrag = (x, y, h) => (s, e, el) => { // the limit follows the pointer on the trace's own scale, up to the 3.3 A the guard takes
  const b = el.querySelector('[data-plot]').getBoundingClientRect(), top = s.top0 ?? scaleTop(s), f = 1 - (e.clientY - b.top - 5) / (b.height - 8);
  s.plug.maxI = Math.max(.02, Math.min(3.3, Math.round(f * top * 100) / 100)); s.plug.maxP = s.plug.maxI * s.plug.maxV; if (s.plug.mode === 'on') s.plug.mode = 'auto';
};

const limitKey = (s, d) => { s.plug.maxI = Math.max(.02, Math.min(3.3, +((s.plug.maxI ?? 1) + d * .01).toFixed(2))); s.plug.maxP = s.plug.maxI * s.plug.maxV; if (s.plug.mode === 'on') s.plug.mode = 'auto'; };

// ---- the page
const PAGES = [['overview-a', 'Overview A · Path'], ['overview-b', 'B · Board'], ['overview-c', 'C · Lanes'], ['power', 'Power'], ['meter', 'Meter'], ['pd', 'PD'], ['pins', 'Pins'], ['device', 'Device'], ['small', 'Small sizes'], ['farm', 'Farm'], ['timeline', 'Beside the timeline'], ['states', 'States']];
function page(title, text, body) {
  const here = document.documentElement.dataset.page, q = location.search;
  const flip = Q.has('light') ? '?' : '?light';
  document.body.innerHTML = `<nav>${PAGES.map(([p, n]) => `<a href="${p}.html${q}" class="${p === here ? 'on' : ''}">${n}</a>`).join('')}<a href="${flip}">${Q.has('light') ? 'dark' : 'light'}</a></nav><h1>${title}</h1><p>${text}</p>${body}`;
  document.title = title; start();
}
const cases = (draw, keys) => `<div class="wrap">${keys.map((k, j) => `<div class="case"><div class="cap">${CASES[k][0]}</div>${card(draw, CASES[k][1](), { run: j === 0 })}</div>`).join('')}</div>`;
const head = (s, extra = '') => { const [t, w] = LINK[s.link]; return `<header><span class="mk" style="background:${V('amp')}"></span><div><div class="nm">${esc(s.label || 'pw0')}</div><div class="sb">Portwright rev B</div></div><span class="sp"></span>${extra}${state(t, w, s.link === 'wait' ? .3 : null)}<span class="ib"${tip('Find it on the bench', '', 'Both lights of this dongle blink for 5 s.')}>${icon('find')}</span><span class="ib"${tip('Device', '', [`Serial ${s.serial}`, `USB path ${s.path}, firmware ${s.fw}`], 'A click opens the Device panel.')}>${icon('gear')}</span></header>`; };
