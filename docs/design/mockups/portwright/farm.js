// The farm view: many dongles as tiles, grouped by the computer they sit on. A tile is read in a glance and switched in place.
const SAY = ['[  12.418] sensor 24.6 C', 'login:', '> OK', 'I (4182) wifi: connected', 'boot 2/3 passed', 'test 41 of 60 ok', '[INFO] heartbeat 118', 'FAULT: watchdog', 'battery 81 %'];
function farmModel() {
  const mk = (label, host, o = {}, say = 0, load2 = 1) => { const c = o.c ? CASES[o.c][1]() : model({}); Object.assign(c, { label, host, say: SAY[say], ...o }); if (load2 !== 1) { c.trace = c.trace.map(i => i * load2); c.i *= load2; c.gain = load2; } return c; };
  const s = model({ label: 'farm' }); s.filter = 0; s.size = 0; s.list = [
    mk('sensor-01', 'bench-1', {}, 0), mk('sensor-02', 'bench-1', {}, 0, .82), mk('gateway', 'bench-1', { c: 'phone', plug: auto(2) }, 3), mk('charger', 'bench-1', { c: 'pd' }, 8), mk('spare', 'bench-1', { c: 'off' }, null),
    mk('rack-a1', 'rack-a', {}, 5, 1.6), mk('rack-a2', 'rack-a', { c: 'trip', plug: { ...auto(1, 5.5, 'trip'), why: 'over-current', at: '1.412 A', since: '14 s ago' } }, 7), mk('rack-a3', 'rack-a', { c: 'cycle' }, 4), mk('rack-a4', 'rack-a', { fw: '0.24.0' }, 6, 1.3), mk('rack-a5', 'rack-a', { c: 'gone' }, 5), mk('rack-a6', 'rack-a', { link: 'old', fw: '0.9.0' }, null), mk('rack-a7', 'rack-a', { c: 'wait' }, null)];
  return s;
}
const PASS = [() => true, q => q.link === 'live' && isOn(q.i ?? 0), q => q.link === 'gone' || q.link === 'old' || q.plug.state === 'trip' || q.fw !== '0.25.0'];
const stop = q => q.link === 'live' ? holdsPlug(q) : q.link === 'old' ? 'This firmware answers only to an update.' : holdsPlug(q);
function tile(q, k, x, y, W, big) {
  const dead = q.link !== 'live', H = big ? 124 : 58, [lt, lw] = LINK[q.link], [pt, word, prog] = plugTone(q), trip = q.plug.state === 'trip', upd = q.link === 'live' && q.fw !== '0.25.0', why = stop(q); let g = '';
  const bad = q.link === 'gone' || trip, old = q.link === 'old';
  g += R(x + .5, y + .5, W, H, { f: V(bad ? 'errorbg' : 'surface'), s: q.sel ? V('ink3') : V('line'), r: 5 }) + (q.sel ? R(x + .5, y + .5, W, H, { f: V('wash'), r: 5 }) + `<rect x="${x + 4}" y="${y + H - 1.5}" width="${W - 7}" height="2" fill="${V('accent')}"/>` : '');
  g += area(x, y, W, H, tip(q.label, dead ? lw : word, [`On ${q.host}, USB path ${q.path}, firmware ${q.fw}.`, trip ? `Cut at ${q.plug.at}: ${q.plug.why}.` : upd ? '0.25.0 is there.' : old ? 'Too old to talk to: it needs an update.' : ''].filter(Boolean), 'A click picks it, a double click opens its panels.'), { act: 'pick', v: k });
  g += `<rect x="${x + 10}" y="${y + 9}" width="3" height="14" rx="1" fill="${dead ? V('ink4') : V('amp')}"/>` + T(x + 19, y + 20, q.label, 'b', 'start', dead ? V('ink3') : '');
  g += ledAt(x + W - 14, y + 16, trip ? 'error' : upd ? 'warn' : lt, 8, q.link === 'wait' ? .3 : null) + T(x + W - 24, y + 20, trip ? q.plug.why : dead ? old ? 'old' : lw : upd ? 'update' : '', '', 'end', V(trip ? 'error' : upd ? 'warn' : lt));
  const [iv, iu] = fmtI(q.link === 'old' ? null : q.i), vy = big ? y + 47 : y + 45;
  g += T(x + 62, vy, iv, 'mid', 'end', dead ? V('ink3') : '') + T(x + 67, vy, iu, 'u');
  if (big) g += (q.link === 'old' ? L(`M${x + 90} ${y + 52}h${W - 102}`, V('line2'), 1) : miniTrace(q, i => i, x + 90, y + 32, W - 102, 20, 'amp')) + R(x + 8, y + 60, W - 16, 22, { f: V('well'), s: V('line'), r: 2 }) + T(x + 14, y + 75, q.say == null ? 'no console' : q.say.length > 26 ? q.say.slice(0, 25) + '…' : q.say, q.say == null ? 'c' : '', 'start', dead || q.say == null ? V('ink3') : /FAULT/.test(q.say) ? V('error') : '');
  if (big) g += area(x + 8, y + 59, W - 16, 24, tip('Console', '', q.say == null ? 'No line has come from its console yet.' : [q.say, 'The last line. The console lane has all of them.'], 'A click opens the console.'));
  const cy = big ? y + 90 : y + 28, sw = big ? 96 : 66, sx = big ? x + 8 : x + W - sw - 38, col = why ? V('ink4') : pt === 'off' ? V('ink3') : V(pt), nc = q.cycle ? '' : why || (q.plug.state === 'on' ? '' : 'Plug VBUS is off, so there is nothing to cycle.');
  g += R(sx, cy, sw, 24, { f: why ? 'url(#hatch)' : V('well'), s: why ? V('line') : V('line2') }) + ledAt(sx + 12, cy + 12, dead ? 'off' : pt, 8, prog) + T(sx + 22, cy + 16, old ? '–' : big ? word : q.cycle ? 'cycle' : trip ? 'trip' : word, '', 'start', col) + area(sx, cy, sw, 24, tip('Plug VBUS of ' + q.label, old ? '' : word, why || 'Power to the device.', why ? '' : 'A click switches it.'), { act: why ? '' : 'sw', v: k, no: !!why });
  const px = big ? x + 110 : x + W - 32, pw = big ? W - 118 : 26;
  g += R(px, cy, pw, 24, { f: q.cycle ? V('infobg') : nc ? 'url(#hatch)' : V('raised'), s: nc ? V('line') : q.cycle ? V('info') : V('line2') }) + (big ? picCycle : (a, b, c) => L(`M${a + 4} ${b}h4v9h8v-9h4`, c, 1.4))(big ? px + 7 : px + 1, cy + 7, q.cycle ? V('info') : nc ? V('ink4') : V('ink')) + (big ? T(px + pw - 7, cy + 16, q.off + ' ms', '', 'end', q.cycle ? V('info') : nc ? V('ink4') : '') : '') + area(px, cy, pw, 24, tip('Power cycle of ' + q.label, q.off + ' ms', nc || 'Cuts plug VBUS for this long.'), { act: nc ? '' : 'cyc1', v: k, no: !!nc });
  return g;
}
function farmCard(s) {
  const W = 1296, big = s.size === 0, tw = 204, th = big ? 124 : 58, cols = 6, gap = 10, all = s.list, pick = all.filter(q => q.sel), who = pick.length ? pick : all, live = all.filter(q => q.link === 'live'), tot = live.reduce((a, q) => a + (q.i ?? 0) * (q.vin ?? 0), 0); let g = '';
  // what is there, what is wrong, what is done with the picked ones
  const cnt = [['good', live.filter(q => q.plug.state !== 'trip').length, 'live'], ['error', all.filter(q => q.plug.state === 'trip').length, 'tripped'], ['error', all.filter(q => q.link === 'gone').length, 'gone'], ['warn', all.filter(q => q.link === 'old').length, 'too old'], ['info', all.filter(q => q.link === 'wait').length, 'reading']];
  g += T(12, 25, `${all.length} dongles`, 'b'); let x = 104; for (const [t, n, w] of cnt) { const lab = `${n} ${w}`; g += ledAt(x, 21, n ? t : 'off', 8) + T(x + 10, 25, lab, '', 'start', V(n ? t : 'ink3')); x += lab.length * 6.6 + 30; }
  g += T(528, 25, 'sum', 'c') + T(598, 25, num(tot, 2), 'mid', 'end') + T(603, 25, 'W', 'u') + area(530, 9, 84, 24, tip('Power of all dongles', num(tot, 2) + ' W', 'The sum over every live dongle.'));
  g += seg(620, 9, 190, [['all', 'Every dongle.'], ['drawing', 'Those whose device draws current.'], ['trouble', 'Tripped, gone, or with an old firmware.']], s.filter, { act: 'filter', name: 'Show', widths: [42, 74, 74] }) + seg(822, 9, 120, [['tiles', 'With the trace and the console.'], ['small', 'Only the value and the switch.']], s.size, { act: 'size', name: 'Size' });
  const n = pick.length, can = who.filter(q => !stop(q) && q.plug.state === 'on').length, up = who.filter(q => (q.link === 'live' || q.link === 'old') && q.fw !== '0.25.0').length, wd = n ? `${n} picked` : 'all';
  g += T(960, 25, wd, n ? 'b' : 'c') + btn(1030, 9, 76, 'Cut ' + can, tip('Cut the power', wd, can ? `Switches plug VBUS off on ${can} dongles, one after the other.` : 'None of them is on.', can ? 'Hold it for half a second.' : ''), { act: 'cutall', st: can ? 'ok' : 'no' }) + btn(1112, 9, 84, 'Cycle ' + can, tip('Power cycle', wd, can ? `${can} dongles, all at the same moment.` : 'None of them is on.'), { act: 'cycall', st: can ? 'ok' : 'no' }) + btn(1202, 9, 84, 'Update ' + up, tip('Update', wd, up ? `${up} dongles get 0.25.0, one after the other.` : 'All of them run the latest release.'), { act: 'updall', st: up ? 'ok' : 'no' });
  let y = 42; for (const h of ['bench-1', 'rack-a']) {
    const mine = all.map((q, k) => [q, k]).filter(([q]) => q.host === h), show = mine.filter(([q]) => PASS[s.filter](q)), hid = mine.length - show.length;
    g += L(`M0 ${y + .5}H${W}`, V('line'), 1) + iconAt('hub', 10, y + 8) + T(32, y + 19, h, 's') + T(40 + h.length * 7, y + 19, h === 'bench-1' ? 'this computer' : 'over the network, 3 ms away', 'c') + (hid ? T(W - 12, y + 19, `${hid} not shown by the filter`, 'c', 'end') : ''); y += 30;
    show.forEach(([q, k], j) => g += tile(q, k, 10 + j % cols * (tw + gap), y + (j / cols | 0) * (th + gap), tw, big)); y += Math.ceil(show.length / cols) * (th + gap) + 4;
  }
  return `<div class="card" style="width:${W + 2}px"><svg width="${W}" height="${y}" viewBox="0 0 ${W} ${y}">${HATCH}${g}</svg><footer>${s.note ? `<span class="t-warn">${esc(s.note)}</span>` : 'Trouble has a red ground and says its reason. A picked tile has the thin bar of a choice and a paler ground.'}</footer></div>`;
}
const at = (s, t) => s.list[+t.dataset.v], run1 = q => { if (!stop(q) && q.plug.state === 'on') ACTS.cycle(q); };
farmCard.acts = { pick(s, t) { at(s, t).sel = !at(s, t).sel; }, sw(s, t) { ACTS.plug(at(s, t)); }, cyc1(s, t) { run1(at(s, t)); }, filter(s, t) { s.filter = +t.dataset.v; }, size(s, t) { s.size = +t.dataset.v; },
  cutall(s) { farmWho(s).forEach(q => { if (!stop(q) && q.plug.state === 'on') ACTS.plug(q); }); }, cycall(s) { farmWho(s).forEach(run1); }, updall(s) { farmWho(s).forEach(q => { if (q.link === 'live' || q.link === 'old') { q.fw = '0.25.0'; q.link = 'live'; } }); } };
const farmWho = s => { const p = s.list.filter(q => q.sel); return p.length ? p : s.list; };
farmCard.tick = s => s.list.forEach(q => { const n = q.trace.length; tick(q); if (n && q.gain && q.link === 'live') { q.trace[n - 1] *= q.gain; q.i = q.trace[n - 1]; } });
const fcase = (cap, f, run) => { const s = farmModel(); f(s); return `<div class="case"><div class="cap">${cap}</div>${card(farmCard, s, { run })}</div>`; };
page('Farm', 'Many dongles at once, by the computer they sit on. A tile keeps its place: name, light, current, last console line, switch, power cycle. A click picks tiles, and the buttons on the right then act on those.',
  `<div class="wrap">${fcase('Everything that can happen, side by side', () => {}, true)}${fcase('Three picked: the buttons say how many they reach', s => { for (const k of [5, 7, 8]) s.list[k].sel = true; s.size = 1; })}${fcase('Only trouble', s => { s.filter = 2; })}</div>`);
