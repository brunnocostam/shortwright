import assert from "node:assert/strict";
import { test } from "node:test";

import { activeWordIndex, groupIntoPages } from "./captions.ts";
import type { Word } from "./props.ts";

const w = (text: string, start: number, end: number): Word => ({ text, start, end });

test("groups words into pages of at most maxWords", () => {
  const words = [w("a", 0, 0.2), w("b", 0.2, 0.4), w("c", 0.4, 0.6), w("d", 0.6, 0.8)];
  const pages = groupIntoPages(words, { maxWords: 3, maxGap: 1 });
  assert.deepEqual(
    pages.map((p) => p.words.map((x) => x.text)),
    [["a", "b", "c"], ["d"]],
  );
});

test("a page spans from its first word start to its last word end", () => {
  const pages = groupIntoPages([w("a", 1, 1.2), w("b", 1.3, 1.5)], { maxWords: 3, maxGap: 1 });
  assert.equal(pages[0].start, 1);
  assert.equal(pages[0].end, 1.5);
});

test("a pause longer than maxGap starts a new page", () => {
  const words = [w("Maio", 0, 0.3), w("2005", 0.4, 0.9), w("Grêmio", 2.4, 2.8)];
  const pages = groupIntoPages(words, { maxWords: 3, maxGap: 0.5 });
  assert.deepEqual(
    pages.map((p) => p.words.map((x) => x.text)),
    [["Maio", "2005"], ["Grêmio"]],
  );
});

test("no words means no pages", () => {
  assert.deepEqual(groupIntoPages([], { maxWords: 3, maxGap: 0.5 }), []);
});

test("active word is the one being spoken, else the last one already spoken", () => {
  const words = [w("a", 1, 1.2), w("b", 1.5, 1.8)];
  assert.equal(activeWordIndex(words, 0.5), -1);
  assert.equal(activeWordIndex(words, 1.1), 0);
  assert.equal(activeWordIndex(words, 1.3), 0);
  assert.equal(activeWordIndex(words, 1.6), 1);
  assert.equal(activeWordIndex(words, 9), 1);
});
