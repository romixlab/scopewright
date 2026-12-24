// Watches the app in the page: runs before the page's own scripts and tells the test over a WebSocket of its own.
(() => {
  const BUSY = {busy};
  // Each reading of the canvas costs time: the timed pages are read now and then, the idle ones at every frame.
  const SAMPLE_EVERY = BUSY ? 10 : 1;
  const socket = new WebSocket("ws://" + location.host + "/report");
  const waiting = [];
  const tell = what => {
    const text = JSON.stringify(what);
    if (socket.readyState === WebSocket.OPEN) socket.send(text); else waiting.push(text);
  };
  socket.onopen = () => waiting.splice(0).forEach(text => socket.send(text));

  const error = text => tell({ error: String(text) });
  const console_error = console.error.bind(console);
  console.error = (...words) => { error(words.join(" ")); console_error(...words); };
  addEventListener("error", e => error(e.message || "not loaded: " + (e.target.src || e.target.href)), true);
  addEventListener("unhandledrejection", e => error("unhandled: " + e.reason));
  addEventListener("securitypolicyviolation", e => error("the policy " + e.violatedDirective + " refused " + e.blockedURI));

  const small = document.createElement("canvas");
  small.width = 96;
  small.height = 54;
  const pen = small.getContext("2d", { willReadFrequently: true });
  // How many colours the canvas shows, and a number that changes with the picture.
  const look = canvas => {
    // A canvas the browser cleared is transparent: over the picture before, it would pass for that one.
    pen.clearRect(0, 0, small.width, small.height);
    pen.drawImage(canvas, 0, 0, small.width, small.height);
    const words = new Uint32Array(pen.getImageData(0, 0, small.width, small.height).data.buffer);
    let hash = 0;
    for (const word of words) hash = (Math.imul(hash, 31) + word) >>> 0;
    return { colours: new Set(words).size, hash };
  };

  // The canvas as last drawn: the browser clears it when the app draws nothing in a frame.
  const kept = document.createElement("canvas");
  const keep = canvas => {
    kept.width = canvas.width;
    kept.height = canvas.height;
    kept.getContext("2d").drawImage(canvas, 0, 0);
  };

  let picture = false;
  // A click as the app takes one from a mouse: it moves there, goes down, and up in a later frame.
  const click = (x, y) => {
    const canvas = document.getElementById("scopewright");
    const at = { clientX: x, clientY: y < 0 ? innerHeight + y : y, bubbles: true, pointerId: 1, pointerType: "mouse", button: 0 };
    const send = kind => {
      canvas.dispatchEvent(new PointerEvent("pointer" + kind, at));
      canvas.dispatchEvent(new MouseEvent("mouse" + kind, at));
    };
    ["move", "down", "up"].forEach((kind, step) => setTimeout(send, 100 * step, kind));
  };
  socket.onmessage = asked => {
    const [what, ...at] = asked.data.split(" ");
    if (what === "click") click(...at.map(Number)); else picture = true;
  };
  const frame = requestAnimationFrame.bind(window);
  let frames = 0, before = 0;
  window.requestAnimationFrame = draw => frame(now => {
    const canvas = document.getElementById("scopewright");
    const began = performance.now();
    draw(now);
    if (!canvas) return;
    const took_ms = performance.now() - began;
    const gap_ms = before ? began - before : 0;
    before = began;
    frames += 1;
    const what = { frame: frames, took_ms, gap_ms, renderer: canvas.dataset.renderer || "", device: canvas.dataset.device || "",
      title: document.title, icon: document.querySelector("link[rel~=icon]")?.href.slice(0, 22) || "" };
    // Read in the task that drew: later the browser may have cleared the canvas.
    if (frames % SAMPLE_EVERY === 0) {
      const seen = look(canvas);
      if (seen.colours > 1) { Object.assign(what, seen); keep(canvas); }
    }
    if (picture && kept.width > 0) { picture = false; kept.toBlob(blob => socket.send(blob)); }
    tell(what);
    if (BUSY) {
      // A pointer that moves makes the app draw every frame.
      const at = { clientX: 400 + frames % 200, clientY: 300, bubbles: true, pointerId: 1, pointerType: "mouse" };
      canvas.dispatchEvent(new PointerEvent("pointermove", at));
      canvas.dispatchEvent(new MouseEvent("mousemove", at));
    }
  });
  new MutationObserver(() => {
    const failed = document.getElementById("scopewright-failed");
    if (failed) error(failed.textContent);
  }).observe(document, { childList: true, subtree: true });
})();
