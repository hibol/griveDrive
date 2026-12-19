import { test } from "node:test";
import assert from "node:assert/strict";
import { transferPercent } from "./format.ts";

test("percentage of a file being sent", () => {
  assert.equal(transferPercent(25, 100), 25);
  assert.equal(transferPercent(1, 3), 33);
});

test("unknown size gives no percentage", () => {
  assert.equal(transferPercent(500, 0), null);
});

test("percentage stays between 0 and 100", () => {
  assert.equal(transferPercent(200, 100), 100);
  assert.equal(transferPercent(-5, 100), 0);
});
