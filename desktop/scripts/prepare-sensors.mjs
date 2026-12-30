import { execFileSync } from "node:child_process";
import { existsSync } from "node:fs";
import { fileURLToPath } from "node:url";

function prepareSensors() {
  const cwd = fileURLToPath(new URL("../sensors/", import.meta.url));
  if (process.env.SKIP_SENSORS_BUILD === "1" && existsSync(cwd + "bin/published/island-sensors.exe")) {
    console.log("[sensors] using cached bin/published/island-sensors.exe");
    return;
  }
  const dotnet = process.env.DOTNET_ROOT ? process.env.DOTNET_ROOT + "/dotnet.exe" : "dotnet.exe";
  const env = { ...process.env, DOTNET_CLI_TELEMETRY_OPTOUT: "1", DOTNET_NOLOGO: "1" };
  const run = (...args) => execFileSync(dotnet, args, { cwd, env, stdio: "inherit" });
  if (process.env.SKIP_SENSORS_RESTORE !== "1") {
    run("restore");
  }
  run("publish", "-c", "Release", "--no-restore", "-o", "bin/published");
}

if (process.platform === "win32") prepareSensors();
