// Sound, which starts only after a click.
let actx = null;
const audio = () => {
  actx ??= new (window.AudioContext || window.webkitAudioContext)();
  actx.resume();
  return actx;
};
let sounding = null;
const hush = () => {
  if (sounding) {
    const s = sounding;
    sounding = null;
    try {
      s.n.stop();
    } catch {}
    s.end?.();
  }
};
function sound(data, sr, { loop = false, gain = 0.5, from = 0, end } = {}) {
  hush();
  const a = audio(),
    b = a.createBuffer(1, data.length, sr);
  b.copyToChannel(data, 0);
  const n = a.createBufferSource(),
    v = a.createGain();
  n.buffer = b;
  n.loop = loop;
  v.gain.value = gain;
  n.connect(v).connect(a.destination);
  n.start(0, from);
  const me = { n, end, t0: a.currentTime - from, at: () => a.currentTime - me.t0 };
  n.onended = () => {
    if (sounding === me) {
      sounding = null;
      end?.();
    }
  };
  sounding = me;
  return me;
}
