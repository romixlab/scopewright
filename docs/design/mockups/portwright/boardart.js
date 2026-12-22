// The Portwright board drawn from its real outlines, in mm: used by overview B and by the Pins panel.
// Bodies as [x, y, w, h, corner]; the line work of each comes from parts.js.
const BODY = { J501: [-7.05, 15.525, 10.7, 8.25, .35], J401: [46.65, 14.18, 7.39, 8.94, .15], J701: [23.07, .53, 30.48, 2.54, .3], J702: [9.16, 29.04, 5.08, 7.62, .1], SW201: [5.18, 2.75, 3.5, 8.5, .1], SW202: [11.3, 3.25, 3.2, 4.2, .4], U701: [49.45, 30.42, 4.3, 4.43, .15], U601: [17.6, 29.43, 3, 3.04, .1], U602: [5.52, 25.85, 1.54, 2.9, .15], U301: [31.75, 16.68, 6, 6, .1], U201: [20.8, 16.85, 7, 7, .1], U501: [10.43, 17.53, 3.04, 3.04, .1], U502: [10.54, 23.22, 2.02, 1.52, .1], Q702: [50.85, 3.86, 1.9, 2.98, .15], LD201: [9.6, 9, .8, 1.6, .05], LD202: [9.6, 3.35, .8, 1.6, .05] };
const HEAD_PIN = k => [24.34 + k * 2.54, 1.8]; // pin 1 is k = 0
// o.edge(ref): colour of a body's edge; o.pin(ref, name): colour of a contact, or nothing; o.under: copper, in points, between the small parts and the bodies
function boardArt(x0, y0, K, o = {}) {
  const px = 1 / K; let g = `<defs><linearGradient id="tube" x2="0" y2="1"><stop offset="0" stop-color="var(--ink)" stop-opacity=".2"/><stop offset=".22" stop-color="var(--ink)" stop-opacity=".03"/><stop offset=".78" stop-color="var(--ink)" stop-opacity=".03"/><stop offset="1" stop-color="var(--ink)" stop-opacity=".2"/></linearGradient></defs><g transform="translate(${x0} ${y0}) scale(${K})">`;
  g += `<path d="${BOARD.outline}" fill="var(--well)" stroke="var(--line2)" stroke-width="${1.4 * px}"/>`;
  for (const [, x, y, w, h] of BOARD.parts) g += `<rect x="${x}" y="${y}" width="${w}" height="${h}" rx=".15" fill="var(--grid)"/>`;
  for (const [x, y, d] of BOARD.holes) g += (d > 1 ? `<circle cx="${x}" cy="${y}" r="${d / 2 + .55}" fill="var(--line2)" opacity=".55"/>` : '') + `<circle cx="${x}" cy="${y}" r="${d / 2}" fill="var(--surface)" stroke="var(--line2)" stroke-width="${px}"/>`;
  if (o.under) g += `</g>${o.under}<g transform="translate(${x0} ${y0}) scale(${K})">`;
  for (const [r, [x, y, w, h, q]] of Object.entries(BODY)) {
    const a = ART[r], e = o.edge?.(r), usb = r === 'J501' || r === 'J401', box = `<rect x="${x}" y="${y}" width="${w}" height="${h}" rx="${q}"`;
    if (r === 'J501') g += `<path d="M3.65 16.5H4.2V15.3H6.7V24H4.2V22.8H3.65Z" fill="var(--raised)"/>`;
    g += `${box} fill="var(--raised)"/>` + (usb ? `${box} fill="url(#tube)"/>` : '');
    if (r === 'SW201') g += '<rect x="6.18" y="5.21" width="1.54" height="2.98" rx=".1" fill="var(--ink4)"/>'; if (r === 'SW202') g += '<circle cx="12.9" cy="5.35" r=".62" fill="var(--ink4)"/>';
    const line = (c, op) => `<g fill="none" stroke="${c}" stroke-width="${.75 * px}" opacity="${op}"><path d="${a.d}"/>${a.c.map(([cx, cy, cr]) => `<circle cx="${cx}" cy="${cy}" r="${cr}"/>`).join('')}</g>`;
    g += line(V('ink3'), /^[UQ]/.test(r) ? .4 : usb ? .55 : .8);
    for (const [n, px0, py, pw, ph] of a.pads) { const c = n && o.pin?.(r, n); if (!c) continue;
      if (r === 'J701') continue; g += `<rect x="${px0 - pw / 2}" y="${py - ph / 2}" width="${pw}" height="${ph}" fill="${c}"/>`;
      if (r === 'J501' && n[0] === 'A') g += `<rect x="-4.95" y="${py - .15}" width="3.3" height=".3" rx=".1" fill="${c}"/>`;
      if (r === 'J401') g += `<rect x="50.85" y="${py - .13}" width="1.9" height=".26" fill="${c}"/>`; }
    if (e) g += `${box} fill="none" stroke="${e}" stroke-width="${1.5 * px}"/>`; else if (usb) g += `${box} fill="none" stroke="var(--ink3)" stroke-width="${1.2 * px}"/>`;
  }
  for (let k = 0; k < 12; k++) { const [x, y] = HEAD_PIN(k), c = o.pin?.('J701', String(k + 1)); g += `<${k ? `circle cx="${x}" cy="${y}" r=".78"` : `rect x="${x - .75}" y="${y - .75}" width="1.5" height="1.5" rx=".1"`} fill="${c || 'var(--well)'}" stroke="${c || 'var(--ink3)'}" stroke-width="${1.2 * px}"/><rect x="${x - .32}" y="${y - .32}" width=".64" height=".64" fill="${c ? 'var(--on)' : 'var(--ink3)'}" opacity="${c ? .75 : 1}"/>`; }
  return g + '</g>';
}
// the colour of a contact, from what it carries now
function pinTone(s) {
  const dead = s.link !== 'live', on = s.plug.state === 'on', held = s.sbu.fn !== 'off' && s.sbu.fn !== 'unknown', hu = s.hdr.fn === 'uart';
  return (r, n) => { if (dead) return '';
    if (r === 'J701') return { 2: hu && V('hdr'), 3: hu && V('hdr'), 10: s.hdr.vbus && V('good'), 11: s.hdr.relay && V('good'), 12: s.hdr.relay && V('good') }[n] || '';
    if (r === 'J501') return /^[AB][49]$/.test(n) ? on && V('good') : n === 'A6' || n === 'A7' ? s.data && V('data') : n === 'A8' || n === 'B8' ? held && V('sbu') : n === 'A5' ? s.pd.state === 'contract' && V('cc') : '';
    if (r === 'J401') return /^[AB][49]$/.test(n) ? s.vin != null && inTone(s) : /^[AB][67]$/.test(n) ? s.vin != null && V('data') : '';
    return ''; };
}
