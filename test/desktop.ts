// Run desktop suites sequentially against the same driver. Optional arguments select suites by name.
import { spawn } from "node:child_process";
import { createHash } from "node:crypto";
import { release } from "node:os";
import { closeSync, mkdirSync, openSync, readFileSync, writeFileSync } from "node:fs";
import path from "node:path";
import { driverExecutable } from "./fixtures.ts";

const suites = ["selfhost", "e2e", "bench", "timing", "windows", "page", "programs", "skills", "presence",
  "tools", "log", "confirm", "run", "electron", "ext", "native"];
const selected = process.argv.length > 2 ? process.argv.slice(2) : suites;
if (selected.some((name) => !suites.includes(name))) throw new Error("Unknown suite. Available: " + suites.join(", "));
const root = path.resolve(import.meta.dirname, "..");
const stamp = new Date().toISOString().replace(/[:.]/g, "-");
const out = path.join(root, "test/out", "desktop-" + stamp);
mkdirSync(out, { recursive: true });
const driver = driverExecutable(root);
writeFileSync(path.join(out, "environment.json"), JSON.stringify({
  started: new Date().toISOString(), node: process.version, platform: process.platform, arch: process.arch,
  osRelease: release(), driverSha256: createHash("sha256").update(readFileSync(driver)).digest("hex"), suites: selected,
}, null, 2));
console.log("Desktop test logs: " + out);
const results: { suite: string; code: number; seconds: number }[] = [];
for (const suite of selected) {
  const pathToLog = path.join(out, suite + ".log");
  const fd = openSync(pathToLog, "wx");
  const guarded = ["native", "bench", "e2e"].includes(suite);
  const command = guarded ? "powershell.exe" : process.execPath;
  const args = guarded
    ? ["-NoProfile", "-ExecutionPolicy", "Bypass", "-File", "test/clipboard.ps1", suite]
    : [`test/${suite}.ts`];
  const started = Date.now();
  let code: number;
  try {
    console.log("Running " + suite);
    const child = spawn(command, args, {
      cwd: root, stdio: ["ignore", fd, fd], windowsHide: true,
      env: { ...process.env, ASCTRL_TEST_DRIVER: driver, ASCTRL_RELAY_URL: "",
        ASCTRL_BROWSER_PIPE: `asctrl-desktop-${process.pid}-${suite}`,
        ASCTRL_BROWSER_PROFILE: path.join(out, "profiles", suite),
        ASCTRL_ACTION_LOG: path.join(out, suite + "-actions.log") },
    });
    code = await new Promise<number>((resolve, reject) => {
      child.once("error", reject);
      child.once("close", (status) => resolve(status ?? 1));
    });
  } finally {
    closeSync(fd);
  }
  const seconds = (Date.now() - started) / 1000;
  results.push({ suite, code, seconds });
  writeFileSync(path.join(out, "results.json"), JSON.stringify(results, null, 2));
  console.log(`${code === 0 ? "PASS" : "FAIL"} ${suite} (${seconds.toFixed(1)}s), ${pathToLog}`);
}
if (results.some((r) => r.code !== 0)) process.exitCode = 1;
