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
  wielkosc_ikon: [40, 16, 128], odstep: [12, 0, 64], margines: [10, 0, 64], od_dolu: [8, 0, 500, true],
  zaokraglenie: [18, 0, 100], powiekszenie: [1.25, 1, 2], krycie: [84, 0, 100, true],
};
const COLORS = { tlo: "#1e2026", obwodka: "#4a4e5a", akcent: "#4ca0ff", tekst: "#ebeef5" };
const CHOICES = { pozycja: ["srodek", "lewo", "prawo"], krawedz: ["dol", "lewa", "prawa"] };
const FLAGS = { otwarte_okna: true, ikona_docko: true, ikona_windows: true, gorny_pasek: false, widzety_u_gory: false, fala: false, zegar: true, data: true };
const PARTS = { nazwa: 40, ikona: 8, tekst: 80, opis: 80, pasek: 10, klik: 300 };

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
    const v = from[k] ?? all[0];
    if (!all.includes(v)) fail(`"${k}" has an unknown value.`);
    out[k] = v;
  }
  for (const [k, def] of Object.entries(FLAGS)) {
    const v = from[k] ?? def;
    if (typeof v !== "boolean") fail(`"${k}" has to be true or false.`);
    out[k] = v;
  }
  return out;
}

function widget(w) {
  if (typeof w !== "object" || w === null) fail("A widget in this file is damaged.");
  const out = {};
  for (const [k, max] of Object.entries(PARTS)) out[k] = clean(w[k], max);
  if (!out.nazwa || !(out.tekst || out.opis)) fail("A widget in this file has no name or text.");
  if (!/^[0-9a-f]{0,8}$/i.test(out.ikona)) out.ikona = "";
  // nobody reviews styles by hand, so a shared widget may only open Windows settings, never a website
  if (!/^ms-settings:[\w:-]*$/i.test(out.klik)) out.klik = "";
  return out;
}

/** All styles from a file made with Share in Docko. */
export function readStyles(text) {
  if (typeof text !== "string" || text.length > 65536) fail("This file is too large to be a style.");
  const list = parseToml(text.replace(/^\uFEFF/, "")).szablon;
  if (!Array.isArray(list) || !list.length || list.length > 200) fail("This file has no Docko style in it.");
  return list.map((t) => {
    if (typeof t !== "object" || t === null || typeof t.wyglad !== "object" || Array.isArray(t.wyglad)) fail("This file has no Docko style in it.");
    const name = clean(t.nazwa, 40);
    if (!name) fail("The style needs a name.");
    const widgets = t.widzet ?? [];
    if (!Array.isArray(widgets) || widgets.length > 20) fail("The style has too many widgets.");
    return { name, look: look(t.wyglad), widgets: widgets.map(widget) };
  });
}

const quote = (s) => `"${s.replace(/["\\]/g, "\\$&")}"`;
const REAL = new Set(["wielkosc_ikon", "odstep", "margines", "zaokraglenie", "powiekszenie"]);

/** A file that Docko imports. Built from checked values, never copied from the original. */
export function writeStyle(s) {
  const put = ([k, v]) => `${k} = ${typeof v === "string" ? quote(v) : REAL.has(k) && Number.isInteger(v) ? v.toFixed(1) : v}`;
  return [
    "# Docko theme. In Docko: Settings > Themes > Import from file", "", "[[szablon]]", `nazwa = ${quote(s.name)}`, "", "[szablon.wyglad]",
    ...Object.entries(s.look).map(put), ...s.widgets.flatMap((w) => ["", "[[szablon.widzet]]", ...Object.entries(w).filter(([, v]) => v).map(put)]), "",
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
