// A panel beside the timeline: the lanes show the same values, with the same icons, colours and names.
function lanes(s, W, o = {}) {
  const HX = 186, PW = W - HX, dead = s.link !== 'live', X = k => HX + 8 + k / N * (PW - 14), on = s.plug.state === 'on', ct = s.pd.state === 'contract', held = !['off', 'unknown'].includes(s.sbu.fn), hu = s.hdr.fn === 'uart'; let g = '', y = 0;
  // the ruler
  g += `<rect width="${HX}" height="2000" fill="${V('well')}"/>`; for (let k = 0; k <= 8; k++) { const x = X(k * 20); g += L(`M${x} 14v2000`, V('grid'), 1) + (k < 8 ? T(x + 3, 12, `0:0${k + 2}`, 'k') : ''); } g += T(10, 14, 'recording', 'c') + ledAt(70, 10, dead ? 'off' : 'good', 7) + T(HX - 10, 14, '1 s a mark', 'k', 'end'); y = 24;
  g += L(`M0 ${y + .5}H${W}`, V('line'), 1) + iconAt('fold', 6, y + 5) + `<rect x="24" y="${y + 6}" width="3" height="12" rx="1" fill="${V('amp')}"/>` + T(32, y + 16, s.label, 'b') + ledAt(HX - 14, y + 12, LINK[s.link][0], 8) + T(HX - 26, y + 16, '8 lanes', 'c', 'end'); y += 24;
  const head = (h, ic, name, tone, l, facts, sc) => { g += L(`M0 ${y + .5}H${W}`, V('grid'), 1) + iconAt(ic, 22, y + 5, dead ? V('ink4') : V(tone)) + T(42, y + 16, name) + (facts ? T(42, y + 30, facts, 'k') : '') + (sc ? sc.map((t, k) => T(HX - 5, y + (k ? h - 5 : 11), t, 'k', 'end')).join('') : ''); };
  const lane = (h, ic, name, tone, l, facts, sc, draw, tp) => { head(h, ic, name, tone, l, facts, sc); g += draw(y); g += area(HX, y + 1, PW, h - 1, tp, { l }); g += area(2, y + 1, HX - 4, h - 1, tip(name, '', 'A lane of ' + s.label + '. Its panel is on the right.'), { l }); y += h; };
  const v = (f, top, y, h, tone) => { if (!s.trace.length) return ''; const p = s.trace.map((i, k) => `${X(k).toFixed(1)} ${(y + h - 5 - Math.max(0, f(i)) / top * (h - 12)).toFixed(1)}`); return `<path d="M${X(0)} ${y + h - 5}L${p.join('L')}V${y + h - 5}Z" fill="${dead ? V('ink4') : V(tone)}" opacity=".13"/>` + L('M' + p.join('L'), dead ? V('ink4') : V(tone), 1.3, 'stroke-linejoin="round"'); };
  const band = (y, h, list) => { let r = '', a = 0; for (let k = 1; k <= N; k++) if (k === N || list[k][0] !== list[a][0]) { const [t, txt] = list[a], xa = X(a), w = X(k) - xa, c = dead ? V('ink4') : V(t); r += t ? `<rect x="${xa}" y="${y + 5}" width="${w}" height="${h - 10}" fill="${c}" opacity=".18"/><rect x="${xa}" y="${y + h - 7}" width="${w}" height="2" fill="${c}"/>` : L(`M${xa} ${y + h - 6}h${w}`, V('ink4'), 1); if (w > txt.length * 6.6 + 8) r += T(xa + 5, y + h / 2 + 3.5, txt, '', 'start', t ? V('ink') : V('ink3')); a = k; } return r; };
  const top = scaleTop(s), sTop = top >= 1 ? [num(top, 1) + ' A', '0'] : [num(top * 1e3, 0) + ' mA', '0'], wt = [.5, 1, 2, 5, 10, 20].find(a => a > Math.max(...s.trace) * s.vin * 1.1) ?? 20, time = `0:09.812 400`;
  lane(74, 'meter', 'current', 'amp', 'amp', '100 /s', sTop, y => v(i => i, top, y, 74, 'amp') + (s.plug.maxI ? L(`M${X(0)} ${y + 69 - s.plug.maxI / top * 62}H${W - 6}`, s.plug.state === 'trip' ? V('error') : V('ink2'), 1, 'stroke-dasharray="4 3"') + T(W - 10, y + 65 - s.plug.maxI / top * 62 + (s.plug.maxI / top > .85 ? 14 : 0), 'cuts above', 'k', 'end') : ''), tip('current', fmtI(s.trace[128]).join(' '), [time, 'To the device, one value every 10 ms.']));
  lane(36, 'power', 'VBUS in', 'volt', 'vin', '', [s.vin > 6 ? '10 V' : '6 V', s.vin > 6 ? '0' : '4'], y => { const a = s.vin > 6 ? 0 : 4, b = s.vin > 6 ? 10 : 6, q = z => y + 31 - (z - a) / (b - a) * 26; return L(s.vin > 6 ? `M${X(0)} ${q(5.08)}H${X(s.cut - 6)}L${X(s.cut)} ${q(s.vin)}H${X(N)}` : 'M' + s.trace.map((i, k) => `${X(k).toFixed(1)} ${q(s.vin - i * .03 + Math.sin(k * 1.7) * .02).toFixed(1)}`).join('L'), dead ? V('ink4') : V('volt'), 1.3); }, tip('VBUS in', fmtV(s.vin).join(' '), [time, 'On the computer side of the switch.']));
  lane(36, 'watt', 'power', 'watt', 'watt', '', [wt + ' W', '0'], y => v(i => i * s.vin, wt, y, 36, 'watt'), tip('power', fmtP(s.trace[128] * s.vin).join(' '), [time, 'VBUS in times the current.']));
  lane(28, 'plug', 'plug VBUS', 'good', 'plug', '', null, y => band(y, 28, plugList(s).map(([t, w]) => [t, w === 'tripped' ? 'tripped, ' + s.plug.why : w])), tip('plug VBUS', plugTone(s)[1], [time, 'What the switch did, and who asked for it.']));
  lane(28, 'data', 'USB data', 'data', 'data', '', null, y => band(y, 28, Array(N).fill(s.data ? ['data', 'connected'] : ['', 'cut'])), tip('USB data', s.data ? 'connected' : 'cut', time));
  lane(28, 'chip', 'plug SBU', 'sbu', 'sbu', '', null, y => { let r = band(y, 28, [...Array(N)].map((_, k) => held && k > 46 ? ['sbu', ''] : ['', 'free'])); if (held) for (let k = 0; k < 13; k++) { const x = X(50 + k * 8.4), w = 7.6 / N * (PW - 14); r += R(x, y + 6, w, 14, { r: 1, f: V('surface'), s: dead ? V('ink4') : V('sbu') }) + T(x + w / 2, y + 16.5, ['R', 'W', 'ok'][k % 3], 'k', 'middle'); } return r; }, tip('plug SBU', held ? s.sbu.word : 'free', held ? [time, `Read of 0x2000 0400, ${s.sbu.detail}.`] : time));
  lane(28, 'pins', 'header H1 H2', 'hdr', 'hdr', '', null, y => { let r = L(`M${X(0)} ${y + 22}H${X(N)}`, V('line2'), 1); ['boot 2', 'cfg ok', 'T=24.6', 'T=24.6', 'T=24.7', 'join', 'T=24.7'].forEach((t, k) => { const x = X(4 + k * 22), w = PW > 400 ? 46 : 40; r += R(x, y + 6, w, 14, { r: 1, f: V('surface'), s: dead ? V('ink4') : V('hdr') }) + T(x + w / 2, y + 16.5, t, 'k', 'middle', V('ink2')); }); return r; }, tip('header H1 H2', 'T=24.7', [time, 'UART, 115 200 baud, 9 bytes.']));
  lane(28, 'pd', 'PD', 'cc', 'cc', '', null, y => band(y, 28, [...Array(N)].map((_, k) => ct && k > 34 ? ['cc', 'contract  5 V  0.50 A'] : ['', ct ? '' : 'source off'])) + (ct ? [22, 25, 27, 29, 32].map(k => L(`M${X(k)} ${y + 6}v14`, V('cc'), 1.4)).join('') : ''), tip('PD', ct ? 'contract' : 'source off', time));
  // the pointer's own line, and now
  if (o.at != null) g += L(`M${X(o.at)} 14V${y}`, V('ink3'), 1);
  g += L(`M${W - 5} 14V${y}`, V('accent'), 1.4) + `<path d="M${W - 9} 14h8l-4 5Z" fill="${V('accent')}"/>` + L(`M${HX + .5} 0V${y}`, V('line'), 1);
  return { g, h: y, x: o.at != null ? X(o.at) : 0 };
}
const hot = (html, l) => l ? html.replace(/class="hit"([^>]*data-l="([^"]+)")/g, (m, r, n) => n === l ? 'class="hit hl"' + r : m) : html;
const pointer = (x, y) => `<svg width="14" height="18" style="position:absolute;left:${x}px;top:${y}px"><path d="M1 1v13l3.500-3 2.500 5.500 2-1-2.400-5.300H11Z" fill="${V('ink')}" stroke="${V('bg')}"/></svg>`;

function besideCard(s) {
  const W = 632, a = lanes(s, W, { at: s.show ? 128 : null }), q = s.show;
  let r = `<div style="display:flex;gap:10px;align-items:flex-start;position:relative"><div>${hot(svgBox(W, 352, a.g.replaceAll('2000', '352')), q)}</div><div>${hot(pathCard(s), q)}</div>`;
  if (q === 'amp') r += pointer(a.x, 84) + still(a.x + 14, 128, `<div class="t"><span class="sq" style="background:${V('amp')}"></span>current<b>${fmtI(s.trace[128]).join(' ')}</b></div><div class="l">0:08.400 100</div><div class="l">To the device, one value every 10 ms.</div>`);
  return r + '</div>';
}
besideCard.drags = pathCard.drags; besideCard.keys = pathCard.keys;
function stripBeside(s) {
  const W = 632, a = lanes(s, W); return `<div style="display:flex;gap:10px;align-items:flex-start">${svgBox(W, 352, a.g.replaceAll('2000', '352'))}${stripCard(s)}</div>`;
}
function lineBeside(s) { const W = 560, a = lanes(s, W); return svgBox(W, a.h, a.g.replaceAll('2000', a.h)) + `<div style="height:8px"></div>` + linesCard(Object.assign(s, { w: 560, only: ['overview', 'power'] })); }
lineBeside.acts = stripBeside.acts = linesCard.acts;
const bc = (cap, draw, s, run) => `<div class="case"><div class="cap">${cap}</div>${card(draw, s, { run })}</div>`;
page('Beside the timeline', 'The timeline says what was, the panel says what is and switches it. A value has the same icon, colour and name on both sides. Point at either one: the other lights up, and only the one under the pointer has a tooltip.',
  `<div class="wrap">${bc('Live. The pointer is on the current lane: the meter in the panel lights up without a second tooltip', besideCard, Object.assign(CASES.phone[1](), { show: 'amp' }))}${bc('Live, with the running values. Point at a lane or at a part of the panel', besideCard, CASES.live[1](), true)}${bc('A trip: the lane shows when, the panel shows that it still is and how to go on', besideCard, CASES.trip[1]())}</div>`
  + `<h2>Less room</h2><p>The strip at the edge, or two lines below the lanes. The columns and colours are the same.</p><div class="wrap">${bc('The strip', stripBeside, CASES.pd[1]())}${bc('Lines at the bottom', lineBeside, CASES.live[1]())}</div>`);
