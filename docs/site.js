import { look, readStyles, readIssue, writeStyle, fileName, TITLE } from "./style.mjs";
import { readNotes } from "./notes.mjs";

const REPO = "https://github.com/facior/docko";
const API = "https://api.github.com/repos/facior/docko/issues?labels=style&state=open&per_page=30&page=";
const $ = (id) => document.getElementById(id);

// textContent and .style only: nothing from a style is ever read as HTML or CSS text
function el(tag, cls = "", text = "") {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text) e.textContent = text;
  return e;
}

// the same four looks as in Docko
const mac = { top_bar: true, widgets_on_top_bar: true, wave: true, clock: false };
const BUILT = [
  ["Island", "Floats above the edge", {}],
  ["Docked", "Low, no gap", { icon_size: 32, spacing: 10, padding: 6, corner_radius: 0, magnification: 1, edge_distance: 0, opacity: 96 }],
  ["Glass", "Large and see-through", { icon_size: 48, spacing: 14, padding: 14, corner_radius: 28, magnification: 1.4, edge_distance: 14, opacity: 35 }],
  ["macOS", "Top bar, dock below", { icon_size: 48, spacing: 8, padding: 8, corner_radius: 20, magnification: 1.5, edge_distance: 6, opacity: 55, ...mac }],
].map(([name, note, l]) => ({ name, note, look: look(l), widgets: [] }));

// made-up apps: files, web, chat, mail, music, photos, settings
const TILES = [
  ["#d9982b", "M3 6h6l2 3h10v10H3z"],
  ["#4c62e6", "M12 3a9 9 0 1 0 0 18a9 9 0 0 0 0-18M3 12h18M12 3c4 5 4 13 0 18M12 3c-4 5-4 13 0 18"],
  ["#1f9d6b", "M4 5h16v11H11l-5 4v-4H4z"],
  ["#d6493f", "M3 6h18v12H3zM3 7l9 7l9-7"],
  ["#c04fb0", "M9 18V5l11-2v13M9 18a3 3 0 1 1-6 0a3 3 0 0 1 6 0M20 16a3 3 0 1 1-6 0a3 3 0 0 1 6 0"],
  ["#1d8fb8", "M3 5h18v14H3zM3 16l5-5l5 5l3-3l5 5M16 9h.01"],
  ["#5d6473", "M4 7h9M19 7h1M4 17h1M11 17h9M16 4.500a2.500 2.500 0 1 0 0 5a2.500 2.500 0 0 0 0-5M8 14.500a2.500 2.500 0 1 0 0 5a2.500 2.500 0 0 0 0-5"],
];
const SVG = "http://www.w3.org/2000/svg";
function icon(d) {
  const s = document.createElementNS(SVG, "svg"), p = document.createElementNS(SVG, "path");
  s.setAttribute("viewBox", "0 0 24 24");
  p.setAttribute("d", d);
  s.append(p);
  return s;
}

function draw(screen, s, scale, width, height) {
  const l = s.look, more = l.style ?? {}, text = (more.text_size ?? 100) / 100, side = l.edge !== "bottom";
  const clock = l.clock ? 62 * text + (more.seconds ? 24 : 0) + (more.hours_12 ? 24 : 0) + ({ full: 90, numbers: 30, iso: 30 }[more.date_format] ?? 0) : 0;
  const total = TILES.length * (l.icon_size + l.spacing) + clock + 2 * l.padding;
  const k = Math.min(scale, ((side ? height : width) - 20) / total);
  const px = (v) => `${v * k}px`;
  const bar = el("div", "bar"), b = bar.style;
  const thick = l.icon_size + 2 * l.padding;
  Object.assign(b, {
    padding: px(l.padding), gap: px(l.spacing), flexDirection: side ? "column" : "row", borderColor: l.border, color: l.text,
    backgroundColor: l.background + Math.round(l.opacity * 2.55).toString(16).padStart(2, "0"), borderRadius: px(Math.min(l.corner_radius, thick / 2)),
  });
  if (more.background_2) {
    const alpha = Math.round(l.opacity * 2.55).toString(16).padStart(2, "0");
    b.background = `linear-gradient(${more.gradient ? "to right" : "to bottom"}, ${l.background}${alpha}, ${more.background_2}${alpha})`;
  }
  if (more.shadow) b.boxShadow = `0 ${px(4)} ${px(14)} rgb(0 0 0 / .45)`;
  if (more.blur) b.backdropFilter = "blur(12px)";
  if (more.font) b.fontFamily = `"${more.font}", "Segoe UI", sans-serif`;
  const gap = `${Math.min(l.edge_distance * k, height / 4)}px`;
  if (side) Object.assign(b, { [l.edge === "left" ? "left" : "right"]: gap, top: "50%", transform: "translateY(-50%)" });
  else {
    b.bottom = gap;
    if (l.position === "center") Object.assign(b, { left: "50%", transform: "translateX(-50%)" });
    else b[l.position === "left" ? "left" : "right"] = "10px";
  }
  TILES.forEach(([c, d], i) => {
    const t = el("span", "tile");
    t.append(icon(d));
    Object.assign(t.style, { width: px(l.icon_size), height: px(l.icon_size), backgroundColor: c, transformOrigin: side ? (l.edge === "left" ? "left" : "right") : "bottom" });
    if (i === 1 && l.open_windows && more.mark !== "none") {
      const m = el("i");
      const dot = more.mark === "dot", thin = `${Math.max(2, (dot ? 5 : 3) * k)}px`, long = dot ? thin : px(l.icon_size * (more.mark === "bar" ? .8 : .4)), start = dot ? `calc(50% - ${thin} / 2)` : more.mark === "bar" ? "10%" : "30%", off = `${-Math.max(3, 6 * k)}px`;
      Object.assign(m.style, { backgroundColor: more.mark_color ?? l.accent }, side ? { width: thin, height: long, top: start, [l.edge === "left" ? "left" : "right"]: off } : { width: long, height: thin, left: start, bottom: off });
      t.append(m);
    }
    bar.append(t);
  });
  if (l.clock) {
    const c = el("span", "clock", `${more.hours_12 ? "2" : "14"}:30${more.seconds ? ":05" : ""}${more.hours_12 ? " PM" : ""}`);
    c.style.fontSize = px((side && clock > 80 ? 11 : 16) * text);
    c.style[side ? "height" : "width"] = px(side ? 50 : clock - 12);
    if (l.date) c.append(el("small", "", side ? "Mon 14" : { full: "Monday, 14 July", numbers: "14/07/2025", iso: "2025-07-14" }[more.date_format] ?? "Mon 14"));
    bar.append(c);
  }
  screen.replaceChildren(bar);
  if (l.top_bar) {
    const t = el("div", "top");
    Object.assign(t.style, { backgroundColor: b.backgroundColor, color: l.text, height: px(28), lineHeight: px(28), fontSize: px(13) });
    t.append(el("span", "", "Explorer"), el("span", "", "12:30"));
    screen.append(t);
  }
  // icons under the pointer grow like on the real dock
  if (screen.id === "live") {
    const tiles = [...bar.querySelectorAll(".tile")];
    const grow = (at) => tiles.forEach((t, i) => {
      const near = at < 0 ? 0 : Math.max(0, 1 - Math.abs(i - at) / (l.wave ? 3 : 1));
      t.style.transform = `scale(${1 + (l.magnification - 1) * near})`;
      t.style.zIndex = near ? 1 : 0;
    });
    tiles.forEach((t, i) => t.addEventListener("pointerenter", () => grow(i)));
    bar.addEventListener("pointerleave", () => grow(-1));
  }
}

const seen = new ResizeObserver((all) => all.forEach((e) => e.target.redraw?.()));
function preview(screen, s, scale) {
  screen.setAttribute("role", "img");
  screen.setAttribute("aria-label", `Preview of the ${s.name} style`);
  screen.redraw = () => screen.clientWidth && draw(screen, s, scale, screen.clientWidth, screen.clientHeight);
  screen.redraw();
  seen.observe(screen);
  return screen;
}

function save(s) {
  const a = el("a");
  a.href = URL.createObjectURL(new Blob([writeStyle(s)], { type: "application/toml" }));
  a.download = fileName(s.name);
  a.click();
  setTimeout(() => URL.revokeObjectURL(a.href), 10000);
}

function card(s, tag = "li", from = null) {
  const c = el(tag, "card"), info = el("div", "info"), text = el("div"), note = el("p", "", s.note ?? "");
  text.append(el("h4", "", s.name), note);
  if (from) {
    const a = el("a", "", from.user);
    a.href = `https://github.com/${encodeURIComponent(from.user)}`;
    const r = el("a", "", "Report");
    r.href = `${REPO}/issues/${from.number}`;
    r.setAttribute("aria-label", `Report the ${s.name} style`);
    note.append("by ", a, " · ", r);
  }
  if (s.widgets.length) note.append(`${note.textContent ? " · " : ""}${s.widgets.length} widget${s.widgets.length > 1 ? "s" : ""}`);
  info.append(text);
  if (tag === "li") {
    const b = el("button", "button", "Download");
    b.type = "button";
    b.setAttribute("aria-label", `Download the ${s.name} style`);
    b.addEventListener("click", () => save(s));
    info.append(b);
  }
  const screen = el("div", "screen");
  c.append(screen, info);
  requestAnimationFrame(() => preview(screen, s, .5));
  return c;
}

// front page
const buttons = BUILT.map((s, i) => {
  const b = el("button", "button", s.name);
  b.type = "button";
  b.addEventListener("click", () => show(i));
  return b;
});
function show(i) {
  buttons.forEach((b, j) => b.setAttribute("aria-pressed", String(i === j)));
  preview($("live"), BUILT[i], 1.15);
}
$("switch").append(...buttons);
show(0);
$("built").append(...BUILT.map((s) => card(s)));

// gallery: open issues with the "style" label, checked again here because they can be edited later
let page = 0, shown = 0;
async function load() {
  $("more").disabled = true;
  try {
    const r = await fetch(API + (page + 1), { headers: { Accept: "application/vnd.github+json" }, credentials: "omit" });
    if (!r.ok) throw new Error(r.status);
    const list = await r.json();
    page++;
    for (const i of list) {
      if (i.pull_request || !i.user) continue;
      try {
        $("shared").append(card(readIssue(i.body), "li", { user: i.user.login, number: i.number }));
        shown++;
      } catch { /* not a valid style any more */ }
    }
    $("more").hidden = list.length < 30;
    $("status").textContent = shown ? "" : "No community styles yet. Yours can be the first.";
  } catch {
    const a = el("a", "", "See them on GitHub");
    a.href = `${REPO}/issues?q=is%3Aopen+label%3Astyle`;
    $("status").replaceChildren("The styles could not be loaded right now. ", a, " or try again later.");
  }
  $("more").disabled = false;
}
$("more").addEventListener("click", load);
load();

// patch notes: the newest version is open
async function loadNotes() {
  try {
    const r = await fetch("https://api.github.com/repos/facior/docko/releases?per_page=10", { headers: { Accept: "application/vnd.github+json" }, credentials: "omit" });
    if (!r.ok) throw new Error(r.status);
    const list = (await r.json()).filter((v) => !v.draft && !v.prerelease);
    if (!list.length) throw new Error("empty");
    $("versions").replaceChildren(...list.map((v, i) => {
      const { points, text } = readNotes(v.body), d = el("details"), s = el("summary"), time = el("time", "", new Date(v.published_at).toLocaleDateString("en-GB", { day: "numeric", month: "long", year: "numeric" }));
      time.dateTime = v.published_at;
      s.append(el("h3", "", v.tag_name.replace(/^v/, "")), time);
      d.append(s);
      if (text) d.append(el("p", "", text));
      if (points.length) {
        const ul = el("ul");
        ul.append(...points.map((p) => el("li", "", p)));
        d.append(ul);
      }
      d.open = i === 0;
      return d;
    }));
    $("notes-status").textContent = "";
  } catch {
    $("notes-status").textContent = "The patch notes could not be loaded right now. You can read them on GitHub.";
  }
}
loadNotes();

// publishing
let mine = [];
function choose(i) {
  const c = card(mine[i], "div");
  $("mine").replaceChildren(c);
}
async function open(file) {
  mine = [];
  $("sent").textContent = "";
  try {
    if (file.size > 65536) throw new Error("This file is too large to be a style.");
    mine = readStyles(await file.text());
    $("problem").textContent = "";
    $("which").replaceChildren(...mine.map((s, i) => new Option(s.name, i)));
    choose(0);
  } catch (e) {
    $("problem").textContent = `${e.message} Use a file made with Share in Docko.`;
    $("mine").replaceChildren(el("p", "", "Your style will show up here."));
  }
  $("which-row").hidden = mine.length < 2;
  $("send").disabled = !mine.length;
}
$("file").addEventListener("change", (e) => {
  if (e.target.files[0]) open(e.target.files[0]);
  e.target.value = "";
});
$("which").addEventListener("change", (e) => choose(+e.target.value));
for (const t of ["dragover", "dragleave", "drop"]) {
  $("drop").addEventListener(t, (e) => {
    e.preventDefault();
    $("drop").classList.toggle("over", t === "dragover");
    if (t === "drop" && e.dataTransfer.files[0]) open(e.dataTransfer.files[0]);
  });
}

export function issueUrl(s) {
  const q = new URLSearchParams({ template: "style.yml", title: TITLE + s.name, style: writeStyle(s) });
  return `${REPO}/issues/new?${q}`;
}
$("send").addEventListener("click", async () => {
  const s = mine[+$("which").value || 0];
  let url = issueUrl(s), note = "Click Create on GitHub to finish.";
  // GitHub refuses very long addresses
  if (url.length > 7000) {
    await navigator.clipboard.writeText(writeStyle(s)).catch(() => {});
    url = `${REPO}/issues/new?${new URLSearchParams({ template: "style.yml", title: TITLE + s.name })}`;
    note = "This style is long, so it was copied. Paste it into the form on GitHub.";
  }
  $("sent").textContent = note;
  window.open(url, "_blank", "noopener");
});
