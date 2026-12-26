import test from "node:test";
import assert from "node:assert/strict";
import { readStyles, writeStyle, readIssue, look, fileName, StyleError } from "../docs/style.mjs";

const file = (lines = "", rest = "") => `# Docko\n[[szablon]]\nnazwa = "Mój \\"styl\\""\n\n[szablon.wyglad]\njezyk = "en"\n${lines}\n${rest}`;
const one = (...a) => readStyles(file(...a))[0];
const refused = (f) => assert.throws(f, StyleError);

test("round trip keeps the look", () => {
  const s = one('wielkosc_ikon = 48.0\nkrycie = 55\ntlo = "#AABBCC"\nfala = true', "[[szablon.widzet]]\nnazwa = 'CPU'\ntekst = '{cpu}%'\nklik = 'ms-settings:about'");
  assert.equal(s.name, 'Mój "styl"');
  assert.deepEqual([s.look.wielkosc_ikon, s.look.krycie, s.look.tlo, s.look.fala, s.widgets[0].klik], [48, 55, "#aabbcc", true, "ms-settings:about"]);
  assert.deepEqual(readStyles(writeStyle(s))[0], s);
  assert.match(writeStyle(s), /wielkosc_ikon = 48\.0\n/);
});

test("foreign files are not trusted", () => {
  const s = one("wielkosc_ikon = 99999.0\nod_dolu = -9999\nprzypiete = ['C:\\zly.exe']\nchowaj_pasek = false", "[[szablon.widzet]]\nnazwa='z'\ntekst='z'\nklik='https://evil.example'");
  assert.deepEqual([s.look.wielkosc_ikon, s.look.od_dolu, s.widgets[0].klik], [128, 0, ""]);
  assert.ok(!/zly|evil|przypiete|chowaj/.test(writeStyle(s)));
  for (const l of ['tlo = "red;} body{"', 'tlo = "#12345"', "krycie = nan", "krycie = inf", 'fala = "x"', 'krawedz = "gora"']) refused(() => one(l));
});

test("broken or hostile text is refused", () => {
  for (const t of ["", "cokolwiek", "szablon = []", "[[szablon]]\nnazwa='a'", "x = [[[[[[1]]]]]]", "a = 'x", "[__proto__]\nx = 1\n[[szablon]]", "[szablon]\nnazwa = 'a'", "a = 1\na = 2"]) refused(() => readStyles(t));
  refused(() => readStyles("#".repeat(70000)));
  assert.equal({}.x, undefined);
  const hidden = readStyles("[[szablon]]\nnazwa = 'a\u202Eb\u200B<img>'\n[szablon.wyglad]")[0];
  assert.equal(hidden.name, "ab<img>");
});

test("issue holds exactly one style", () => {
  const text = writeStyle({ name: "A", look: look(), widgets: [] });
  assert.equal(readIssue(`### Style file\r\n\r\n\`\`\`toml\r\n${text.replaceAll("\n", "\r\n")}\r\n\`\`\`\r\n`).name, "A");
  refused(() => readIssue("hello"));
  refused(() => readIssue(null));
  refused(() => readIssue("```toml\n" + text + text.replace(/^#.*/, "") + "\n```"));
  assert.equal(fileName("Żółty ŁOŚ!"), "docko-zolty-los.toml");
  assert.equal(fileName("日本"), "docko-style.toml");
});
