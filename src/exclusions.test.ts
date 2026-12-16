// Run with `npm test` (Node's built-in test runner, no extra dependency).
import assert from "node:assert/strict";
import { test } from "node:test";
import { child, nodeState, normalize, toggle } from "./exclusions.ts";

test("normalize", () => {
  assert.equal(normalize("a//b/"), "/a/b");
  assert.equal(normalize("/"), "");
  assert.equal(normalize(""), "");
  assert.equal(child("", "Videos"), "/Videos");
  assert.equal(child("/Videos", "raw cuts"), "/Videos/raw cuts");
});

test("states", () => {
  const list = ["/Videos/raw", "/tmp"];
  assert.equal(nodeState(list, "/tmp"), "excluded");
  assert.equal(nodeState(list, "/tmp/cache"), "inherited");
  assert.equal(nodeState(list, "/Videos"), "partial");
  assert.equal(nodeState(list, "/Videos/final"), "included");
  assert.equal(nodeState(list, "/Videos/raw"), "excluded");
  assert.equal(nodeState(list, ""), "partial");
  assert.equal(nodeState([], ""), "included");
});

test("a name that merely starts like an excluded one is not under it", () => {
  assert.equal(nodeState(["/Vid"], "/Videos"), "included");
  assert.equal(nodeState(["/Videos"], "/Vid"), "included");
});

test("excluding a folder replaces the entries below it", () => {
  assert.deepEqual(toggle(["/a/b", "/a/c", "/z"], "/a"), ["/a", "/z"]);
});

test("toggling an excluded folder includes it again", () => {
  assert.deepEqual(toggle(["/a", "/z"], "/a"), ["/z"]);
});

test("an inherited folder cannot be re-included", () => {
  assert.deepEqual(toggle(["/a"], "/a/b"), ["/a"]);
});

test("the input list is not modified", () => {
  const list = ["/a/b"];
  toggle(list, "/a");
  assert.deepEqual(list, ["/a/b"]);
});

test("special characters are plain text", () => {
  const name = "[x] *odd* {name}\\";
  assert.deepEqual(toggle([], `/${name}`), [`/${name}`]);
});
