import test from "node:test";
import assert from "node:assert/strict";
import { inspect } from "./privacy.mjs";

test("private values are detected in source and binary data at either alignment", () => {
  const values = ["dev@"+"mail.invalid", "C:" + "/Users/"+"sample-user/code", "https://"+[192,168,1,2].join("."), "01-"+"sample-task", "ghp_"+"x".repeat(36), "private"+"-fixture"];
  for (const word of values) {
    for (const encoding of ["utf8","utf16le"]) for (const pad of [0,1]) {
      const data = Buffer.concat([Buffer.alloc(pad),Buffer.from(word,encoding)]);
      assert.ok(inspect(data, ["private-fixture"]).length);
    }
  }
});
test("bundled library credits pass", () => {
  assert.deepEqual(inspect(Buffer.from("appro"+"@openssl.org")), []);
});
test("anonymous authors and illustrative data pass", () => {
  assert.deepEqual(inspect(Buffer.from("42+sample@users.noreply.github.com demo@example.org C:/Users/demo/Data 128x128@2x.png 10.0.2.0")), []);
});
