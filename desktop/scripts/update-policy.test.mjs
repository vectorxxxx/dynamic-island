import test from "node:test";
import assert from "node:assert/strict";
import { updateAction } from "../src/lib/updates.ts";

const version = "0.10.2";
const prefs = { checkUpdates: true, installMode: "auto", skipped: "" };

test("manual and background checks both follow the selected update mode", () => {
  for (const source of ["manual", "background"]) {
    for (const installMode of ["auto", "download", "notify"]) {
      assert.equal(updateAction(source, { ...prefs, installMode }, version, false), installMode);
    }
  }
});

test("turning off scheduled checks still allows an explicit check", () => {
  const off = { ...prefs, checkUpdates: false };
  assert.equal(updateAction("background", off, version, false), "ignore");
  assert.equal(updateAction("manual", off, version, false), "auto");
});

test("manual checks can show a skipped or deferred update without installing it", () => {
  const skipped = { ...prefs, skipped: version };
  for (const source of ["manual", "background"]) {
    const expected = source === "manual" ? "notify" : "ignore";
    assert.equal(updateAction(source, skipped, version, false), expected);
    assert.equal(updateAction(source, prefs, version, true), expected);
    assert.equal(updateAction(source, skipped, "0.10.3", false), "auto");
  }
});
