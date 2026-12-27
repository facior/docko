import test from "node:test";
import assert from "node:assert/strict";
import { readStyles, writeStyle, readIssue, look, fileName, StyleError } from "../docs/style.mjs";

const file = (lines = "", rest = "") => `# Docko\n[[szablon]]\nnazwa = "Mój \\"styl\\""\n\n[szablon.wyglad]\njezyk = "en"\n${lines}\n${rest}`;
const one = (...a) => readStyles(file(...a))[0];
const refused = (f) => assert.throws(f, StyleError);

test("round trip keeps the look", () => {
  const s = one('wielkosc_ikon = 48.0\nkrycie = 55\ntlo = "#AABBCC"\nfala = true', "[[szablon.widzet]]\nnazwa = 'CPU'\ntekst = '{cpu}%'\nklik = 'ms-settings:about'");
  assert.equal(s.name, 'Mój "styl"');
  assert.deepEqual([s.look.icon_size, s.look.opacity, s.look.background, s.look.wave, s.widgets[0].link], [48, 55, "#aabbcc", true, "ms-settings:about"]);
  assert.deepEqual(readStyles(writeStyle(s))[0], s);
  assert.match(writeStyle(s), /icon_size = 48\.0\n/);
});

test("foreign files are not trusted", () => {
  const s = one("wielkosc_ikon = 99999.0\nod_dolu = -9999\nprzypiete = ['C:\\zly.exe']\nchowaj_pasek = false", "[[szablon.widzet]]\nnazwa='z'\ntekst='z'\nklik='https://evil.example'");
  assert.deepEqual([s.look.icon_size, s.look.edge_distance, s.widgets[0].link], [128, 0, ""]);
  assert.ok(!/zly|evil|przypiete|chowaj|pinned|hide/.test(writeStyle(s)));
  for (const l of ['tlo = "red;} body{"', 'tlo = "#12345"', "krycie = nan", "krycie = inf", 'fala = "x"', 'krawedz = "gora"']) refused(() => one(l));
});

test("additional look and widget options", () => {
  const s = readStyles(`[[theme]]
name = "A"
[theme.look]
[theme.look.style]
font = "Con;so{l}as"
text_size = 900
mark = "dot"
background_2 = "#AABBCC"
blur = true
seconds = false
[[theme.widget]]
name = "N"
text = "{net_down}"
more = ["{net_up}", "", "b", "c"]
size = 500
color = "red"
chart = "net_down"`)[0];
  assert.deepEqual(s.look.style, { font: "Consolas", text_size: 130, mark: "dot", background_2: "#aabbcc", blur: true });
  const { more, size, color, chart } = s.widgets[0];
  assert.deepEqual([more, size, color, chart], [["{net_up}", "b"], 160, undefined, "net_down"]);
  assert.deepEqual(readStyles(writeStyle(s))[0], s);
  assert.ok(!/style/.test(writeStyle({ name: "A", look: look({ style: { text_size: 100 } }), widgets: [] })));
  for (const l of ['mark = "x"', "blur = 1", 'mark_color = "red"']) refused(() => readStyles(`[[theme]]\nname = "A"\n[theme.look]\n[theme.look.style]\n${l}`));
  // paths and buttons from a hand-made file never come out
  assert.ok(!/evil|image|icons/.test(writeStyle(readStyles('[[theme]]\nname = "A"\n[theme.look]\nbackground_image = "evil.png"\n[[theme.look.icons]]\nitem = "evil"')[0])));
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

test("old Polish files come out in English", () => {
  const s = one("krawedz = 'lewa'\npozycja = 'prawo'\nzegar = false", "[[szablon.widzet]]\nnazwa = 'D'\ntekst = '{dysk_wolne} GB {dni_do:12-24} {x} {dysk'\npasek = 'dysk'");
  assert.deepEqual([s.look.edge, s.look.position, s.look.clock, s.widgets[0].text, s.widgets[0].bar], ["left", "right", false, "{disk_free} GB {days_until:12-24} {x} {dysk", "disk"]);
  const text = writeStyle(s);
  assert.match(text, /\[\[theme\]\]\nname = .*\n\n\[theme\.look\]\nicon_size = 40\.0\n/);
  assert.ok(!/szablon|nazwa|krawedz|wielkosc|dysk_/.test(text));
  assert.deepEqual(readStyles(text)[0], s);
  refused(() => one("zegar = true\nclock = false"));
});
