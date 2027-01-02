// A robot arm in the pose of the playhead. The lanes of its joints move it.
W.arm = (host, p) => {
  const D = Math.PI / 180,
    LOST = 5,
    J = {
      turn: (t) => -8 + 18 * Math.sin(t * 0.78 - 3.6),
      shoulder: (t) => 52 + 20 * Math.sin(t * 1.15 + 0.4),
      elbow: (t) => -78 + 30 * Math.sin(t * 1.55 - 0.3),
    },
    off = (t) => (t >= LOST ? -15 : 0);
  const gc = canvas(
      host,
      "A robot arm in the pose of the playhead. From 5 seconds on, a see-through outline shows where it should be.",
      { cls: "gl" },
    ),
    G = gc.getContext("webgl2", { antialias: false, alpha: false, powerPreference: "low-power" });
  let at = 5.6,
    run = !calm.matches,
    ox = 0,
    oy = 0,
    dirty = true,
    scale = 0.7,
    slow = 0,
    wait = 0;
  if (!G)
    gc.replaceWith(
      el(
        "p",
        { cls: "said" },
        "This picture needs WebGL2, which this browser does not offer. The lanes below work without it.",
      ),
    );
  const tl = timeline(host, p, {
    label: "Two joints of the arm with their setpoints. Drag the lanes to move the arm.",
    t: 4,
    w: 8,
    min: 0.2,
    max: 8,
    lo: 0,
    hi: 8,
    plain: true,
    down: (e, T) => {
      run = false;
      rb.textContent = "Play";
      const mv = (x) => {
        at = clamp(T(x.clientX - tl.c.getBoundingClientRect().left), 0, 8);
        p.dirty = true;
      };
      mv(e);
      tl.c.setPointerCapture(e.pointerId);
      const up = () => {
        tl.c.removeEventListener("pointermove", mv);
        removeEventListener("pointerup", up);
      };
      tl.c.addEventListener("pointermove", mv);
      addEventListener("pointerup", up);
      return true;
    },
    lanes: [
      ["Shoulder", "l3", J.shoulder, 0, 25, 80],
      ["Elbow", "l1", J.elbow, 1, -128, -42],
    ].map(([name, c, f, e, lo, hi]) => ({
      name,
      c,
      sub: "measured, setpoint",
      val: (t) => (f(t) + (e ? off(t) : 0)).toFixed(1) + "°",
      draw(g, a) {
        g.setLineDash([5, 4]);
        curve(g, { ...a, c: a.C.mut }, f, lo, hi, 3);
        g.setLineDash([]);
        curve(g, a, (t) => f(t) + (e ? off(t) : 0), lo, hi, 1.5);
      },
    })),
    over(g, a) {
      const x = a.X(at);
      g.fillStyle = a.C.red;
      g.fillRect(x - 1, 0, 2, a.ch);
    },
  });
  const rb = btn(run ? "Pause" : "Play", () => {
    run = !run;
    rb.textContent = run ? "Pause" : "Play";
  });
  host.append(
    row(
      rb,
      btn("To the largest error", () => {
        run = false;
        rb.textContent = "Play";
        at = 5.02;
        p.dirty = true;
      }),
      el("span", { cls: "mutt" }, "Drag the arm to walk around it."),
    ),
  );
  gc.addEventListener("pointermove", (e) => {
    if (e.buttons & 1 && e.pointerType === "mouse") {
      ox -= e.movementX * 0.006;
      oy = clamp(oy + e.movementY * 0.004, -0.22, 0.9);
      p.dirty = true;
    }
  });
  let U = null;
  if (G) {
    const sh = (t, s) => {
        const x = G.createShader(t);
        G.shaderSource(x, s);
        G.compileShader(x);
        if (!G.getShaderParameter(x, G.COMPILE_STATUS)) console.error(G.getShaderInfoLog(x));
        return x;
      },
      P = G.createProgram();
    G.attachShader(
      P,
      sh(
        G.VERTEX_SHADER,
        "#version 300 es\nvoid main(){vec2 p=vec2((gl_VertexID<<1)&2,gl_VertexID&2);gl_Position=vec4(p*2.-1.,0,1);}",
      ),
    );
    G.attachShader(P, sh(G.FRAGMENT_SHADER, GLSL_ARM.trim()));
    G.linkProgram(P);
    G.useProgram(P);
    const m = {};
    U = (n) => (m[n] ??= G.getUniformLocation(P, n));
  }
  const lin = (h) => {
      const m = /^#/.test(h) ? [1, 3, 5].map((i) => parseInt(h.slice(i, i + 2), 16)) : h.match(/\d+/g).map(Number);
      return m.slice(0, 3).map((v) => (v / 255) ** 2.2);
    },
    add = (a, b, k = 1) => a.map((x, i) => x + b[i] * k),
    cross = (a, b) => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]],
    norm = (a) => {
      const l = Math.hypot(...a);
      return a.map((x) => x / l);
    },
    pose = (t, o) => {
      const q = J.turn(t) * D,
        a = J.shoulder(t) * D,
        b = a + (J.elbow(t) + o) * D,
        r = [Math.cos(q), 0, Math.sin(q)],
        dir = (x) =>
          add(
            r.map((v) => v * Math.cos(x)),
            [0, 1, 0],
            Math.sin(x),
          ),
        S = [0, 0.66, 0],
        E = add(S, dir(a), 1.12),
        Wr = add(E, dir(b), 0.92),
        T = add(Wr, dir(b), 0.4);
      return { S, E, W: Wr, T, N: [-r[2], 0, r[0]] };
    };
  const arm = () => {
    if (!G) return;
    const w0 = gc.clientWidth,
      h0 = gc.clientHeight,
      s = Math.min(devicePixelRatio || 1, 2) * scale,
      w = Math.round(w0 * s),
      h = Math.round(h0 * s);
    if (gc.width !== w || gc.height !== h) {
      gc.width = w;
      gc.height = h;
    }
    G.viewport(0, 0, w, h);
    const az = 0.95 + ox,
      e = 0.3 + oy,
      tg = [0.25, 0.95, 0],
      eye = add(tg, [Math.sin(az) * Math.cos(e), Math.sin(e), Math.cos(az) * Math.cos(e)], 6.4),
      fz = norm(add(tg, eye, -1)),
      fx = norm(cross(fz, [0, 1, 0])),
      fy = cross(fx, fz),
      P = pose(at, off(at)),
      Q = pose(at, 0),
      dk = parseInt(p.C.bg.slice(1, 3), 16) < 128,
      v = (n, a) => G.uniform3fv(U(n), a),
      f = (n, x) => G.uniform1f(U(n), x);
    G.uniform2f(U("R"), w, h);
    G.uniform2f(U("Cn"), w / 2, h * 0.5);
    f("Zm", Math.min(w * 1.28, h * 1.16) * 0.92);
    v("Eye", eye);
    v("Fx", fx);
    v("Fy", fy);
    v("Fz", fz);
    for (const k of "SEWTN") v(k, P[k]);
    v("E2", Q.E);
    v("W2", Q.W);
    v("T2", Q.T);
    v("bg", lin(p.C.bg));
    v("floorC", lin(dk ? "#3a4044" : "#a9b0b4"));
    v("body", lin(dk ? "#f08a2a" : "#ee7f16"));
    v("dark", lin(dk ? "#2a2d30" : "#33373a"));
    v("rim", lin(dk ? "#5fe3f2" : "#00838f"));
    f("gh", off(at) ? 1 : 0);
    f("lit", dk ? 0 : 1);
    G.drawArrays(G.TRIANGLES, 0, 3);
  };
  return {
    go: () => {
      at = 5.4;
      run = false;
    },
    tick: (dt, ms) => {
      const r = tl.tick(dt);
      if (!run) return r;
      if (dt > 0.035) {
        if (++slow > 20 && scale > 0.4) {
          scale *= 0.8;
          slow = 0;
        }
      }
      at += dt * 0.7;
      if (at > 8) at = 0;
      return true;
    },
    draw: (ms) => {
      tl.draw(ms);
      arm();
    },
  };
};
