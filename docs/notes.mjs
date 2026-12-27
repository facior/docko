// Patch notes from the text of a release on GitHub. English comes first, Polish after a line with ---
export function readNotes(body) {
  const english = String(body ?? "").replace(/\r/g, "").split(/\n\s*---\s*\n/)[0];
  const points = [], text = [];
  for (const line of english.split("\n").map((l) => l.trim()).filter(Boolean)) {
    if (/^[-*] /.test(line)) points.push(line.slice(2).trim());
    else text.push(line);
  }
  return { points, text: text.join(" ") };
}
