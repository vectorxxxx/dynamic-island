import test from "node:test";
import assert from "node:assert/strict";
import { createIslandHover } from "../src/lib/islandHover.ts";

function setup(t) {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const phases = [];
  const hover = createIslandHover(phase => phases.push(phase));
  return { hover, phases, tick: ms => t.mock.timers.tick(ms) };
}

test("crossing the pill never opens it", t => {
  const { hover, phases, tick } = setup(t);
  hover.move(true);
  tick(90);
  hover.move(false);
  tick(1000);
  assert.deepEqual(phases, ["peek", "idle"]);
});

test("returning during grace cancels collapse", t => {
  const { hover, phases, tick } = setup(t);
  hover.move(true);
  tick(120);
  hover.move(false);
  tick(350);
  hover.move(true);
  tick(500);
  assert.deepEqual(phases, ["peek", "open"]);
  hover.move(false);
  tick(400);
  assert.equal(phases.at(-1), "idle");
});

test("click opens immediately and a hovered notification stays in reach", t => {
  const { hover, phases, tick } = setup(t);
  hover.move(true);
  hover.open();
  hover.move(false);
  hover.banner(true);
  tick(2000);
  assert.deepEqual(phases, ["peek", "open"]);
  hover.banner(false);
  tick(400);
  assert.equal(phases.at(-1), "idle");
  hover.banner(true);
  tick(500);
  assert.equal(phases.at(-1), "idle");
});

test("explicit reset or unmount cancels pending work", t => {
  const { hover, phases, tick } = setup(t);
  hover.move(true);
  hover.reset();
  tick(500);
  hover.move(true);
  hover.dispose();
  tick(500);
  assert.deepEqual(phases, ["peek", "idle", "peek"]);
});
