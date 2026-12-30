import test from "node:test";
import assert from "node:assert/strict";
import { secondaryActivity } from "../src/lib/format.ts";

const empty = {pending: [], tasks: []};
const workflow = {pending: [], tasks: [{state:"running"}]};
const playing = {has_media:true, playing:true};
const working = {status:"working", updated_at:20, agent:"codex"};
const waiting = {status:"waiting", updated_at:10, agent:"claude"};

test("a single activity or an inactive task never creates a second island", () => {
  assert.equal(secondaryActivity([],empty,playing,false),null);
  assert.equal(secondaryActivity([working],empty,null,false),null);
  assert.equal(secondaryActivity([{status:"done"}],empty,playing,false),null);
  assert.equal(secondaryActivity([],{pending:[],tasks:[{state:"running",dryRun:true}]},playing,false),null);
});

test("music is reachable alongside real work and during the short resume window", () => {
  assert.equal(secondaryActivity([working],empty,playing,false).kind,"media");
  assert.equal(secondaryActivity([],workflow,playing,false).kind,"media");
  const paused = {...playing,playing:false};
  assert.equal(secondaryActivity([],workflow,paused,true).kind,"media");
  assert.equal(secondaryActivity([],workflow,paused,false),null);
  assert.equal(secondaryActivity([],workflow,{...paused,has_media:false},true),null);
});

test("the satellite never duplicates the primary agent, and prioritizes attention", () => {
  assert.equal(secondaryActivity([waiting,working],empty,null,false).session,waiting);
  assert.equal(secondaryActivity([working,waiting],workflow,null,false).session,waiting);
  assert.equal(secondaryActivity([working],{pending:[{}],tasks:[]},null,false).session,working);
  assert.equal(secondaryActivity([working,waiting],workflow,playing,false).kind,"media");
});
