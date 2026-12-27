import test from "node:test";
import assert from "node:assert/strict";
import { readNotes } from "../docs/notes.mjs";

test("only the English points", () => {
  assert.deepEqual(readNotes("- One\r\n- Two: a - b\r\n\r\n---\r\n\r\n- Jeden\r\n"), { points: ["One", "Two: a - b"], text: "" });
});

test("a release without points or without text", () => {
  assert.deepEqual(readNotes("First public release."), { points: [], text: "First public release." });
  assert.deepEqual(readNotes(null), { points: [], text: "" });
});
