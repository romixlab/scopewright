// What every page uses: short names, the theme, and the buttons that copy a command.
const root = document.documentElement,
  $ = (s, e = document) => e.querySelector(s),
  $$ = (s, e = document) => [...e.querySelectorAll(s)];
const clamp = (x, a = 0, b = 1) => (x < a ? a : x > b ? b : x),
  mix = (a, b, t) => a + (b - a) * t,
  smooth = (a, b, x) => {
    x = clamp((x - a) / (b - a));
    return x * x * (3 - 2 * x);
  };
const calm = matchMedia("(prefers-reduced-motion: reduce)"),
  night = matchMedia("(prefers-color-scheme: dark)");
const isDark = () => (root.dataset.theme ? root.dataset.theme === "dark" : night.matches);
const css = (n) => getComputedStyle(root).getPropertyValue(n).trim();
const themed = [];
const retheme = () => themed.forEach((f) => f());
night.addEventListener("change", retheme);
$$(".theme").forEach((b) =>
  b.addEventListener("click", () => {
    root.dataset.theme = isDark() ? "light" : "dark";
    retheme();
  }),
);

const el = (tag, at = {}, ...kids) => {
  const e = document.createElement(tag);
  for (const [k, v] of Object.entries(at))
    k === "on"
      ? Object.entries(v).forEach(([n, f]) => e.addEventListener(n, f))
      : k === "style"
        ? (e.style.cssText = v) // the attribute would need an exception in the policy of the server
        : k in e && k !== "list" && typeof v !== "string"
          ? (e[k] = v)
          : e.setAttribute(k === "cls" ? "class" : k, v);
  e.append(...kids.filter((x) => x != null));
  return e;
};

$$("[data-copy]").forEach((b) =>
  b.addEventListener("click", async () => {
    const t = b.parentElement.querySelector("code").textContent;
    let ok = true;
    try {
      await navigator.clipboard.writeText(t);
    } catch {
      const r = document.createRange();
      r.selectNodeContents(b.parentElement.querySelector("code"));
      getSelection().removeAllRanges();
      getSelection().addRange(r);
      ok = false;
    }
    const was = b.textContent;
    b.textContent = ok ? "Copied" : "Selected";
    setTimeout(() => (b.textContent = was), 1600);
  }),
);
