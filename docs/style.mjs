// Reads, checks and writes Docko style files. Used by the website and by the GitHub check, so both agree.
// Nothing from a file is trusted: only known look settings survive, and values are limited like in Docko itself.

export class StyleError extends Error {}
const fail = (m) => { throw new StyleError(m); };

/** The part of TOML that Docko writes: tables, table arrays, strings, numbers, booleans and arrays. */
export function parseToml(src) {
  let i = 0;
  const root = Object.create(null);
  let table = root;
  const bad = () => fail(`This is not a valid style file (line ${src.slice(0, i).split("\n").length}).`);
  const blank = (lines) => {
    for (;;) {
      if (src[i] === " " || src[i] === "\t" || (lines && (src[i] === "\n" || src[i] === "\r"))) i++;
      else if (src[i] === "#") while (i < src.length && src[i] !== "\n") i++;
      else return;
    }
  };
  const string = () => {
    const q = src[i];
    if (src.startsWith(q.repeat(3), i)) bad();
    let out = "";
    for (i++; src[i] !== q; i++) {
      if (i >= src.length || src[i] === "\n") bad();
      if (q === '"' && src[i] === "\\") {
        const c = src[++i], n = { u: 4, U: 8 }[c];
        if (n) {
          const hex = src.slice(i + 1, i + 1 + n), code = parseInt(hex, 16);
          if (hex.length !== n || !/^[0-9a-f]+$/i.test(hex) || code > 0x10ffff) bad();
          out += String.fromCodePoint(code);
          i += n;
        } else out += { b: "\b", t: "\t", n: "\n", f: "\f", r: "\r", '"': '"', "\\": "\\" }[c] ?? bad();
      } else out += src[i];
    }
    i++;
    return out;
  };
  const value = (depth) => {
    if (src[i] === '"' || src[i] === "'") return string();
    if (src[i] === "[") {
      if (depth > 3) bad();
      const out = [];
      for (i++; ; ) {
        blank(true);
        if (src[i] === "]") { i++; return out; }
        out.push(value(depth + 1));
        blank(true);
        if (src[i] === ",") i++;
        else if (src[i] !== "]") bad();
      }
    }
    const word = /^[^\s,\]#]+/.exec(src.slice(i, i + 40))?.[0] ?? bad();
    i += word.length;
    if (word === "true" || word === "false") return word === "true";
    if (!/^[+-]?\d+(\.\d+)?(e[+-]?\d+)?$/i.test(word)) bad();
    return Number(word);
  };
  const key = () => {
    if (src[i] === '"' || src[i] === "'") return string();
    const k = /^[\w-]+/.exec(src.slice(i, i + 80))?.[0] ?? bad();
    i += k.length;
    return k;
  };
  for (;;) {
    blank(true);
    if (i >= src.length) return root;
    if (src[i] === "[") {
      const many = src[i + 1] === "[";
      i += many ? 2 : 1;
      const path = [];
      for (;;) {
        blank();
        path.push(key());
        blank();
        if (src[i] !== ".") break;
        i++;
      }
      if (!src.startsWith(many ? "]]" : "]", i)) bad();
      i += many ? 2 : 1;
      let at = root;
      const last = path.pop();
      for (const p of path) {
        at = at[p] ??= Object.create(null);
        if (Array.isArray(at)) at = at.at(-1);
        if (typeof at !== "object" || at === null) bad();
      }
      if (many) {
        at[last] ??= [];
        if (!Array.isArray(at[last])) bad();
        at[last].push((table = Object.create(null)));
      } else {
        if (last in at) bad();
        table = at[last] = Object.create(null);
      }
    } else {
      const k = key();
      blank();
      if (src[i++] !== "=" || k in table) bad();
      blank();
      table[k] = value(0);
    }
    blank();
    if (i < src.length && src[i] !== "\n" && src[i] !== "\r") bad();
  }
}

// name: [default, lowest, highest, whole number]
const NUMBERS = {
  icon_size: [40, 16, 128], spacing: [12, 0, 64], padding: [10, 0, 64], edge_distance: [8, 0, 500, true],
  corner_radius: [18, 0, 100], magnification: [1.25, 1, 2], opacity: [84, 0, 100, true],
};
const COLORS = { background: "#1e2026", border: "#4a4e5a", accent: "#4ca0ff", text: "#ebeef5" };
const CHOICES = { position: ["center", "left", "right"], edge: ["bottom", "left", "right"] };
const FLAGS = { open_windows: true, docko_icon: true, windows_icon: true, top_bar: false, widgets_on_top_bar: false, wave: false, clock: true, date: true };
// The optional [theme.look.style] table. Only values other than the usual ones are written, so older Docko versions still read simple styles.
const EXTRA = {
  choices: { date_format: ["", "full", "numbers", "iso"], mark: ["", "dot", "bar", "none"], speed: ["", "slow", "fast", "off"], gradient: ["", "across"] },
  colors: ["mark_color", "background_2"],
  flags: ["seconds", "hours_12", "bounce", "shadow", "blur"],
};
const CHARTS = ["cpu", "ram", "net_down", "net_up"];
const PARTS = { name: 40, icon: 8, text: 120, caption: 120, bar: 10, link: 300 };

// Docko up to 0.3.2 wrote Polish names. They are still read, but never written.
const OLD = {
  file: { szablon: "theme" },
  theme: { nazwa: "name", wyglad: "look", widzet: "widget" },
  look: { wielkosc_ikon: "icon_size", odstep: "spacing", margines: "padding", od_dolu: "edge_distance", zaokraglenie: "corner_radius", powiekszenie: "magnification", pozycja: "position", krawedz: "edge", tlo: "background", krycie: "opacity", obwodka: "border", akcent: "accent", tekst: "text", otwarte_okna: "open_windows", ikona_docko: "docko_icon", ikona_windows: "windows_icon", gorny_pasek: "top_bar", widzety_u_gory: "widgets_on_top_bar", fala: "wave", zegar: "clock", data: "date" },
  widget: { nazwa: "name", ikona: "icon", tekst: "text", opis: "caption", pasek: "bar", klik: "link" },
  choice: { srodek: "center", lewo: "left", prawo: "right", dol: "bottom", lewa: "left", prawa: "right", dysk: "disk", bateria: "battery" },
  data: { dysk: "disk", dysk_wolne: "disk_free", bateria: "battery", godzina: "time", data: "date", dzien: "day", tydzien: "week", dziala: "uptime", utwor: "track", wykonawca: "artist", glosnosc: "volume", pogoda: "weather", pogoda_opis: "weather_text", wydarzenie: "event", kiedy: "when" },
};
const swap = (names, word) => (Object.hasOwn(names, word) ? names[word] : word);
function modern(names, from) {
  const out = Object.create(null);
  for (const [k, v] of Object.entries(from)) {
    const name = swap(names, k);
    if (name in out) fail(`"${name}" is in this file twice.`);
    out[name] = v;
  }
  return out;
}

/** Also drops invisible characters that can reorder or hide text. */
const clean = (v, max) => typeof v === "string" ? Array.from(v.replace(/[\p{Cc}\p{Cf}\p{Zl}\p{Zp}]/gu, "")).slice(0, max).join("").trim() : "";

export function look(from = {}) {
  const out = {};
  for (const [k, [def, lo, hi, whole]] of Object.entries(NUMBERS)) {
    const v = from[k] ?? def;
    if (typeof v !== "number" || !Number.isFinite(v)) fail(`"${k}" has to be a number.`);
    out[k] = Math.min(hi, Math.max(lo, whole ? Math.round(v) : Math.round(v * 100) / 100));
  }
  for (const [k, def] of Object.entries(COLORS)) {
    const v = from[k] ?? def;
    if (typeof v !== "string" || !/^#[0-9a-f]{6}$/i.test(v)) fail(`"${k}" has to be a color like #1e2026.`);
    out[k] = v.toLowerCase();
  }
  for (const [k, all] of Object.entries(CHOICES)) {
    const v = swap(OLD.choice, from[k] ?? all[0]);
    if (!all.includes(v)) fail(`"${k}" has an unknown value.`);
    out[k] = v;
  }
  for (const [k, def] of Object.entries(FLAGS)) {
    const v = from[k] ?? def;
    if (typeof v !== "boolean") fail(`"${k}" has to be true or false.`);
    out[k] = v;
  }
  if (from.style !== undefined) {
    const s = style(from.style);
    if (Object.keys(s).length) out.style = s;
  }
  return out;
}

function style(from) {
  if (typeof from !== "object" || from === null || Array.isArray(from)) fail('"style" is damaged.');
  const out = {};
  const font = clean(from.font, 60).replace(/["'\\;{}<>]/g, "");
  if (font) out.font = font;
  const size = from.text_size ?? 100;
  if (typeof size !== "number" || !Number.isFinite(size)) fail('"text_size" has to be a number.');
  if (Math.round(size) !== 100) out.text_size = Math.min(130, Math.max(80, Math.round(size)));
  for (const [k, all] of Object.entries(EXTRA.choices)) {
    const v = from[k] ?? "";
    if (!all.includes(v)) fail(`"${k}" has an unknown value.`);
    if (v) out[k] = v;
  }
  for (const k of EXTRA.colors) {
    const v = from[k] ?? "";
    if (typeof v !== "string" || !/^(#[0-9a-f]{6})?$/i.test(v)) fail(`"${k}" has to be a color like #1e2026.`);
    if (v) out[k] = v.toLowerCase();
  }
  for (const k of EXTRA.flags) {
    const v = from[k] ?? false;
    if (typeof v !== "boolean") fail(`"${k}" has to be true or false.`);
    if (v) out[k] = v;
  }
  return out;
}

const words = (t) => t.replace(/\{(\w+)([:}])/g, (all, name, end) => (end === ":" ? (name === "dni_do" ? "{days_until:" : all) : `{${swap(OLD.data, name)}}`));

function widget(w) {
  if (typeof w !== "object" || w === null) fail("A widget in this file is damaged.");
  w = modern(OLD.widget, w);
  const out = {};
  for (const [k, max] of Object.entries(PARTS)) out[k] = clean(w[k], max);
  for (const k of ["text", "caption"]) out[k] = words(out[k]);
  out.bar = swap(OLD.choice, out.bar);
  if (!out.name || !(out.text || out.caption)) fail("A widget in this file has no name or text.");
  if (!/^[0-9a-f]{0,8}$/i.test(out.icon)) out.icon = "";
  // nobody reviews styles by hand, so a shared widget may only open Windows settings, never a website
  if (!/^ms-settings:[\w:-]*$/i.test(out.link)) out.link = "";
  const more = (Array.isArray(w.more) ? w.more : []).map((t) => words(clean(t, 120))).filter(Boolean).slice(0, 2);
  if (more.length) out.more = more;
  if (Number.isFinite(w.size) && w.size > 0 && Math.round(w.size) !== 100) out.size = Math.min(160, Math.max(70, Math.round(w.size)));
  if (typeof w.color === "string" && /^#[0-9a-f]{6}$/i.test(w.color)) out.color = w.color.toLowerCase();
  if (CHARTS.includes(w.chart)) out.chart = w.chart;
  return out;
}

/** All styles from a file made with Share in Docko. */
export function readStyles(text) {
  if (typeof text !== "string" || text.length > 65536) fail("This file is too large to be a style.");
  const list = modern(OLD.file, parseToml(text.replace(/^\uFEFF/, ""))).theme;
  if (!Array.isArray(list) || !list.length || list.length > 200) fail("This file has no Docko style in it.");
  return list.map((t) => {
    if (typeof t !== "object" || t === null) fail("This file has no Docko style in it.");
    t = modern(OLD.theme, t);
    if (typeof t.look !== "object" || t.look === null || Array.isArray(t.look)) fail("This file has no Docko style in it.");
    const name = clean(t.name, 40);
    if (!name) fail("The style needs a name.");
    const widgets = t.widget ?? [];
    if (!Array.isArray(widgets) || widgets.length > 20) fail("The style has too many widgets.");
    return { name, look: look(modern(OLD.look, t.look)), widgets: widgets.map(widget) };
  });
}

const quote = (s) => `"${s.replace(/["\\]/g, "\\$&")}"`;
const REAL = new Set(["icon_size", "spacing", "padding", "corner_radius", "magnification"]);

/** A file that Docko imports. Built from checked values, never copied from the original. */
export function writeStyle(s) {
  const put = ([k, v]) => `${k} = ${typeof v === "string" ? quote(v) : Array.isArray(v) ? `[${v.map(quote).join(", ")}]` : REAL.has(k) && Number.isInteger(v) ? v.toFixed(1) : v}`;
  return [
    "# Docko theme. In Docko: Settings > Themes > Import from file", "", "[[theme]]", `name = ${quote(s.name)}`, "", "[theme.look]",
    ...Object.entries(s.look).filter(([k]) => k !== "style").map(put), ...(s.look.style ? ["", "[theme.look.style]", ...Object.entries(s.look.style).map(put)] : []), ...s.widgets.flatMap((w) => ["", "[[theme.widget]]", ...Object.entries(w).filter(([, v]) => v).map(put)]), "",
  ].join("\n");
}

export const TITLE = "[Style] ";

/** The style inside a GitHub issue made with the form; exactly one per issue. */
export function readIssue(body) {
  const block = /```(?:toml)?[ \t]*\r?\n([\s\S]*?)\r?\n```/.exec(String(body ?? ""))?.[1] ?? fail("There is no style file in this issue.");
  const all = readStyles(block);
  if (all.length !== 1) fail("Publish one style at a time.");
  return all[0];
}

export function fileName(name) {
  const s = Array.from(name.toLowerCase().normalize("NFKD").replace(/\p{M}/gu, "").replace(/ł/g, "l").replace(/[^a-z0-9]+/g, "-")).join("").replace(/^-+|-+$/g, "");
  return `docko-${s || "style"}.toml`;
}
