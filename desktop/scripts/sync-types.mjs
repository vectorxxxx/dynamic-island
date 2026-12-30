import { execFileSync } from "node:child_process";

execFileSync("cargo", ["test", "-p", "dynamic-island", "--lib", "ipc_contract"], {
  env: { ...process.env, ISLAND_EXPORT_TYPES: "1" },
  stdio: "inherit",
});
