// Overview A, Path: power, data, SBU and CC drawn as the wires they are; a gap in a wire is the switch.
function pathCard(s) {
  const W = 640, H = 352, dead = s.link !== 'live', on = s.plug.state === 'on', w0 = V('line2');
  const powered = s.vin != null && !dead, pw = inTone(s), out = on && !dead ? V('good') : w0;
  const y1 = 84, y2 = 178, y3 = 218, y4 = 256, yh = 314, cut = s.plug.state === 'trip' || s.plug.state === 'fault';
  let g = HATCH;
  // the two ends
  g += R(12, 34, 58, 236, { f: V('well'), s: V('line'), r: 5 }) + T(41, 52, 'computer', 'c', 'middle') + R(50, y1 - 16, 22, 126, { f: V('surface'), s: V('ink3'), r: 8, w: 1.5 }) + L(`M58 ${y1}h14`, pw, 3) + L(`M58 ${y2 - 3}h14M58 ${y2 + 4}h14`, dead ? w0 : V('data'), 2) + T(46, y1 + 3, 'VBUS', 'k', 'end') + T(46, y2 + 4, 'D±', 'k', 'end');
  g += hit(12, 34, 58, 30, tip('Receptacle', num(s.vin, 3) + ' V', 'The cable from the computer or a charger goes here. It powers the dongle.'));
  const hot = s.vin > s.plug.maxV;
  g += T(80, y1 - 26, 'VBUS in', 'c') + T(122, y1 - 11, num(s.vin, 2), 'mid', 'end', hot ? V('error') : dead ? V('ink3') : '') + T(126, y1 - 11, 'V', 'u') + hit(76, y1 - 38, 62, 32, tip('VBUS in', num(s.vin, 3) + ' V', hot ? ['Above the limit of 5.5 V: the guard keeps the plug off.'] : ['Voltage on the computer side of the switch.', 'The guard cuts the plug above ' + num(s.plug.maxV, 1) + ' V.']), { l: 'vin' });
  // VBUS: receptacle, branch, switch, meter, plug
  g += L(`M72 ${y1}H173`, pw, 3) + L(`M231 ${y1}H556`, out, 3) + `<circle cx="144" cy="${y1}" r="3.500" fill="${pw}"/>`;
  g += contact(176, y1, 52, s.plug.state === 'unknown' ? null : on, dead ? V('ink3') : V('good'));
  const [pt, word, p] = plugTone(s), why = holdsPlug(s);
  g += T(202, y1 - 38, 'plug VBUS', 'c', 'middle');
  const lw = word.length * 6.6 + 14, lx = 202 - lw / 2;
  g += ledAt(lx + 4, y1 + 22, dead ? 'off' : pt, 8, p) + T(lx + 14, y1 + 26, word, '', 'start', V(dead ? 'ink3' : pt === 'off' ? 'ink3' : pt));
  g += hit(166, y1 - 34, 72, 66, tip('Plug VBUS', word, why || [on ? `On for ${s.plug.since}.` : cut ? `Cut at ${s.plug.at}: ${s.plug.why}.` : 'The device has no power.', s.plug.maxI ? `The guard cuts above ${num(s.plug.maxV, 1)} V, ${num(s.plug.maxI, 2)} A or ${num(s.plug.maxP, 1)} W.` : `The guard cuts above ${num(s.plug.maxV, 1)} V.`], why ? '' : on ? 'A click cuts the power.' : cut ? 'A click arms the guard again and switches on.' : 'A click gives it power.'), { act: 'plug', l: 'plug' });
  // cycle: a picture of the off time
  const can = on && !why, cy = y1 + 38, cc = s.cycle ? V('info') : can ? V('ink2') : V('ink4');
  g += R(154, cy, 96, 22, { f: s.cycle ? V('infobg') : can ? V('well') : 'url(#hatch)', s: V('line') }) + L(`M161 ${cy + 6}h7v10h18v-10h7`, cc, 1.4) + (s.cycle ? L(`M168 ${cy + 16}h${18 * s.cycle.t}`, V('info'), 3) : '') + T(243, cy + 15, `${s.off} ms`, '', 'end', cc);
  g += hit(154, cy - 1, 96, 24, tip('Power cycle', s.off + ' ms', s.cycle ? 'Under way. The dongle times it, so it is exact.' : can ? 'Cuts plug VBUS for this long, then returns to the same mode and limits.' : why || 'Plug VBUS is off, so there is nothing to cycle.', can ? 'A click cycles. The off time is set in the Power panel.' : ''), { act: 'cycle', l: 'plug' });
  // meter
  const mx = 262, my = 34, mw = 190, mh = 92, old = dead ? V('ink3') : '';
  const tr = traceSvg(s, mx, my + 30, mw, mh - 30);
  g += R(mx - 8, my - 6, mw + 26, mh + 12, { f: V('surface'), s: V('line'), r: 5 }) + tr.g;
  const [iv, iu] = fmtI(s.i);
  g += T(mx + 80, my + 20, iv, 'big', 'end', old) + T(mx + 85, my + 20, iu, 'mid', 'start', V('ink3'));
  g += T(mx + mw, my + 8, s.plug.maxI ? 'cut above' : 'no current limit', 'c', 'end') + (s.plug.maxI ? T(mx + mw, my + 22, num(s.plug.maxI, 2) + ' A', 'b', 'end', s.plug.state === 'trip' && s.plug.why === 'over-current' ? V('error') : '') : '');
  g += `<rect data-plot x="${mx}" y="${my + 30}" width="${mw + 12}" height="${mh - 30}" class="hit"${s.plug.held || dead ? '' : ' data-drag="limit" tabindex="0"'} data-l="amp"${tip('Current to the device', iv + ' ' + iu, [`Last 8 s, full height ${num(tr.top * 1e3, 0)} mA. Peak since reset ${fmtI(s.peak).join(' ')}.`, 'The dashed line is the current the guard cuts at.'], s.plug.held ? 'The PD source sets the limit: the offer plus 25 %.' : 'Drag the line to set the limit, 0.02 to 3.3 A.')}/>`;
  if (!s.trace.length) g += T(mx + mw / 2, my + 64, 'waits for the first values', 'c', 'middle');
  // volts and watts after the meter
  const pp = s.i == null ? null : s.vin * s.i;
  g += NU(530, y1 - 14, fmtP(pp), 'mid', 4, dead ? V('ink3') : '') + T(484, y1 - 30, 'power', 'c') + hit(480, y1 - 40, 74, 36, tip('Power', fmtP(pp).join(' '), 'VBUS in times the current.'), { l: 'watt' });
  if (on && !dead) g += `<path d="M508 ${y1 - 5}l6 5-6 5" fill="none" stroke="${V('good')}" stroke-width="2"/>`;
  // data: hub, data switch, D+ D-
  const dOn = s.data && !dead, dc = dOn ? V('data') : w0, hc = dead ? w0 : V('data');
  g += L(`M72 ${y2}H138M150 ${y2}H162`, hc, 2) + R(162, y2 - 14, 80, 28, { f: V('well'), s: V('line') }) + T(170, y2 + 4, 'hub', 's');
  for (const k of [0, 1, 2, 3]) g += R(196 + k * 11, y2 - 5, 8, 10, { r: 1, f: dead ? 'none' : [V('data'), dOn ? V('data') : 'none', 'none', 'none'][k], s: dead ? w0 : k < 2 ? V('data') : V('ink4') });
  g += hit(162, y2 - 14, 80, 28, tip('USB hub', s.hub, ['Port 1: the dongle itself. Port 2: the plug.', 'Port 3: header pins 7 and 8. Port 4: not wired on this board.']), { l: 'data' });
  g += L(`M242 ${y2}H277`, hc, 2) + contact(280, y2, 44, s.data, dead ? V('ink3') : V('data'), 2) + L(`M328 ${y2}H556`, dc, 2);
  g += T(346, y2 - 7, s.data == null ? 'USB data' : s.data ? 'USB data connected' : 'USB data cut', 'c') + hit(268, y2 - 20, 190, 34, tip('USB data to the device', s.data ? 'connected' : 'cut', s.data ? 'The computer sees the device.' : 'To the computer this looks like a pulled cable. The power stays.', s.data ? 'A click cuts D+ and D−.' : 'A click connects them.'), { act: 'data', l: 'data' });
  // SBU: who holds the pair
  const f = s.sbu.fn, held = f !== 'off' && f !== 'unknown', sc = held && !dead ? V('sbu') : w0;
  g += R(162, y3 - 14, 162, 28, { f: V('well'), s: V('line') }) + T(170, y3 + 4, 'SBU', 's') + (held ? `<rect x="204" y="${y3 - 9}" width="34" height="18" rx="2" fill="${dead ? w0 : V('sbu')}" opacity=".2"/>` + T(221, y3 + 4, s.sbu.word, 'b', 'middle', sc) + T(316, y3 + 4, s.sbu.detail, '', 'end') : T(316, y3 + 4, f === 'off' ? 'free' : '–', '', 'end', V('ink3')));
  g += L(`M324 ${y3 - 5}H556M324 ${y3 + 5}H556`, sc, 1.6) + (held ? T(346, y3 - 9, s.sbu.a, 'k') + T(346, y3 + 16, s.sbu.b, 'k') : '');
  g += hit(162, y3 - 14, 294, 32, tip('SBU pins of the plug', held ? s.sbu.word : 'free', held ? [`SBU1 is ${s.sbu.a}, SBU2 is ${s.sbu.b}, ${s.sbu.detail}.`, 'UART, I2C and GPIO on the plug wait until SWD lets go.'] : 'Nothing holds them: high impedance. UART, I2C, SWD or GPIO can take them.', 'A click opens the Pins panel.'), { l: 'sbu' });
  g += T(538, y3 + 4, num(dead && s.link === 'wait' ? null : s.vio, 2), 'b', 'end', V('vio')) + `<rect x="478" y="${y3 - 10}" width="76" height="20" fill="var(--surface)"/>` + T(486, y3 + 4, 'VIO', 'c') + T(538, y3 + 4, s.link === 'wait' ? '–' : num(s.vio, 2), 'b', 'end', dead ? V('ink3') : V('vio')) + T(542, y3 + 4, 'V', 'u') + hit(478, y3 - 10, 76, 20, tip('VIO', num(s.vio, 2) + ' V', 'Signal level of the SBU pins and of H1 to H3, 1.2 to 3.3 V.'), { l: 'vio' });
  // CC and PD
  const c = s.pd.state === 'contract', kc = c && !dead ? V('cc') : w0;
  g += R(162, y4 - 14, 162, 28, { f: V('well'), s: V('line') }) + T(170, y4 + 4, 'PD source', 's') + T(316, y4 + 4, c ? 'contract' : s.pd.state === 'unknown' ? '–' : s.pd.state, c ? 'b' : '', 'end', c ? V('cc') : V('ink3')) + L(`M324 ${y4}H556`, kc, 1.6);
  if (c) g += T(346, y4 - 6, `CC${s.pd.cc}`, 'k') + `<rect x="376" y="${y4 - 10}" width="104" height="20" rx="3" fill="var(--surface)" stroke="${kc}"/>` + T(428, y4 + 4, `${num(s.pd.v, 0)} V  ${num(s.pd.a, 2)} A`, 'b', 'middle');
  g += hit(162, y4 - 14, 320, 28, tip('Power Delivery', c ? 'contract' : s.pd.state, c ? ['The device took offer 1: 5 V at 0.50 A. It could use 3.00 A.', 'While the source runs it alone switches plug VBUS.'] : 'The dongle can play a 5 V supply of up to 3 A for the device.', 'A click opens the PD panel.'), { l: 'cc' });
  // plug and device
  g += R(570, 34, 58, 236, { f: V('well'), s: V('line'), r: 5 }) + T(599, 52, 'device', 'c', 'middle');
  g += R(556, y1 - 16, 22, 188, { f: V('surface'), s: V('ink3'), r: 8, w: 1.5 });
  for (const [y, lab, col, w] of [[y1, 'VBUS', out, 3], [y2 - 3, 'D+', dc, 2], [y2 + 4, '', dc, 2], [y3 - 5, 'SBU1', sc, 1.6], [y3 + 5, 'SBU2', sc, 1.6]]) g += L(`M556 ${y}h14`, col, w) + (lab ? T(583, y + 3 + (lab === 'SBU1' ? -2 : lab === 'SBU2' ? 3 : 0), lab === 'D+' ? 'D+ D−' : lab, 'k') : '');
  g += T(583, y4 + 3, 'CC', 'k') + L(`M556 ${y4}h22`, kc, 1.6);
  g += hit(570, 34, 58, 30, tip('Plug', s.orient, ['The plug goes into the device under test.', `Orientation ${s.orient}: SBU1 on A8, SBU2 on B8.`]), {});
  // header: 12 pins where they sit
  const px = k => 176 + k * 34, hv = s.hdr.vbus && !dead, hh = s.hdr.fn === 'uart' && !dead;
  g += L(`M144 ${y1 + 6}V282H${px(9) - 46}`, V('surface'), 7) + L(`M144 ${y1}V282H${px(9) - 49}`, pw, 2) + contact(px(9) - 46, 282, 32, s.link === 'wait' ? null : hv, V('good'), 2) + L(`M${px(9) - 10} 282H${px(9)}V${yh - 8}`, hv ? V('good') : w0, 2);
  g += T(12, yh + 4, 'header', 's') + T(12, yh + 18, 'pins 1 to 12', 'c');
  const names = ['H0', 'H1', 'H2', 'H3', '3V3', 'GND', 'D+', 'D−', 'GND', 'VBUS', 'RL1', 'RL2'];
  names.forEach((n, k) => {
    const col = k === 1 || k === 2 ? (hh ? V('hdr') : 'none') : k === 9 && hv ? V('good') : 'none', edge = [5, 8].includes(k) ? V('ink4') : col === 'none' ? V('ink3') : col;
    g += R(px(k) - 7, yh - 7, 14, 14, { r: k ? 7 : 2, f: col, s: edge, w: 1.4 }) + T(px(k), yh + 21, n, 'k', 'middle');
    const tx = [['analog input', '3.3 V only'], [hh ? 'UART TX' : 'free'], [hh ? 'UART RX' : 'free'], ['free'], ['3.3 V out', 'Up to 300 mA. Never feed it.'], ['ground'], ['hub port 3'], ['hub port 3'], ['ground'], [hv ? 'on' : 'off', 'The computer’s own VBUS. Its current is not measured.'], ['relay contact'], ['relay contact']][k];
    g += hit(px(k) - 14, yh - 11, 28, 36, tip(`Pin ${k + 1}, ${n}`, tx[0], tx[1] ?? []), { l: k === 1 || k === 2 ? 'hdr' : k === 9 ? 'hvbus' : k > 9 ? 'relay' : '' });
  });
  if (hh) g += L(`M${px(1) - 7} ${yh - 12}v-5H${px(2) + 7}v5`, V('hdr'), 1.3) + `<rect x="${px(1) + 1}" y="${yh - 25}" width="32" height="14" fill="var(--surface)"/>` + T((px(1) + px(2)) / 2, yh - 14, 'UART', 'k', 'middle', V('hdr'));
  g += hit(px(9) - 56, 266, 62, 26, tip('Header VBUS, pin 10', hv ? 'on' : 'off', [`The computer’s own ${num(s.vin, 2)} V, not a regulated supply.`, 'Its current does not pass the meter.'], hv ? 'A click switches it off.' : 'A click switches it on.'), { act: 'hvbus', l: 'hvbus' });
  g += L(`M${px(10)} ${yh - 8}V282`, V('ink3'), 1.4) + L(`M${px(11)} ${yh - 8}V282`, V('ink3'), 1.4) + (s.hdr.relay && !dead ? L(`M${px(10)} 282H${px(11)}`, V('good'), 2.2) : L(`M${px(10)} 282l27 -10`, V('ink2'), 2)) + hit(px(10) - 6, 264, 46, 26, tip('Relay, pins 11 and 12', s.hdr.relay ? 'closed' : 'open', 'An isolated contact for up to 60 V and 0.55 A, such as a reset button.', s.hdr.relay ? 'A click opens it.' : 'A click closes it.'), { act: 'relay', l: 'relay' });
  // one quiet line
  const f0 = s.link === 'gone' ? `<span class="t-error">Not on USB since 8 s.</span> The last values stay, greyed.` : s.plug.state === 'trip' ? `<span class="t-error">Cut: ${s.plug.why}, ${s.plug.at}.</span> ${s.plug.why === 'over-voltage' ? 'The limit is 5.5 V.' : 'It stays off until a click on the switch.'}` : s.note ? `<span class="t-warn">Refused.</span> ${esc(s.note)}` : s.link === 'wait' ? 'Reads the state of every part.' : '';
  const never = `<span class="why"${tip('Not on this board', '', ['SBU to USB: only the Plus hub has port 4 wired.', 'H0 as output at VIO: H0 works at 3.3 V only.'])}>Not here: SBU as USB</span>`;
  return `<div class="card" style="width:${W + 2}px">${head(s)}<svg width="${W}" height="${H - 14}" viewBox="0 14 ${W} ${H - 14}">${g}</svg><footer>${f0}<span style="flex:1"></span>${never}</footer></div>`;
}
pathCard.drags = { limit: limitDrag() }; pathCard.keys = { limit: limitKey };
if (document.documentElement.dataset.page === 'overview-a') page('Overview A · Path', 'The dongle as the wires it switches, from the computer to the device. A gap in a wire is the switch: a click on it closes or opens it. The limit is a line on the live current, dragged where it is needed.', cases(pathCard, Object.keys(CASES)));
