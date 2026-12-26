// Run by .github/workflows/style.yml. The issue is read from the event file, never pasted into a command.
import { readFileSync } from "node:fs";
import { readIssue, StyleError } from "../../docs/style.mjs";

const { issue, repository } = JSON.parse(readFileSync(process.env.GITHUB_EVENT_PATH, "utf8"));
const base = `${process.env.GITHUB_API_URL}/repos/${repository.full_name}/issues/${issue.number}`;

async function call(method, path, body) {
  const r = await fetch(base + path, {
    method,
    headers: { Authorization: `Bearer ${process.env.GH_TOKEN}`, Accept: "application/vnd.github+json", "Content-Type": "application/json" },
    body: body && JSON.stringify(body),
  });
  if (!r.ok && !(method === "DELETE" && r.status === 404)) throw new Error(`${method} ${path}: ${r.status}`);
}

const had = issue.labels.some((l) => l.name === "style");
try {
  readIssue(issue.body);
  if (!had) {
    await call("POST", "/labels", { labels: ["style"] });
    await call("POST", "/comments", { body: "Your style is now in the gallery: https://facior.github.io/docko/#styles\n\nClose this issue to take it down." });
  }
} catch (e) {
  if (!(e instanceof StyleError)) throw e;
  await call("DELETE", "/labels/style");
  await call("POST", "/comments", { body: `This style can't be published yet: ${e.message}\n\nEdit the issue and it will be checked again.` });
}
