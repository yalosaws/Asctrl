// The built package (dist/, from `npm run build`) on the Node.js running this: plain JavaScript, so it runs on Node
// versions that can't run the TypeScript source (20.12+, 22 before 22.18). Nothing appears on screen.
// Usage: npm run build && node test/dist.mjs
//
// 1. JSON Lines lists the five tools.
// 2. The relay refuses to start without a token, and starts with one.
// 3. Access keys are added and listed (the key store's writer lock, with or without node:sqlite).
// 4. The HTTP connector starts against the relay, serves its icon and metadata, and turns away a request without a key.

import { execFile, spawn } from "node:child_process";
import { existsSync, mkdtempSync, rmSync } from "node:fs";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import path from "node:path";
import { promisify } from "node:util";

const root = path.resolve(import.meta.dirname, "..");
const dist = (f) => path.join(root, "dist", f);
if (!existsSync(dist("console/mcp-server.js"))) {
  console.error("No dist/: run `npm run build` first");
  process.exit(1);
}
const data = mkdtempSync(path.join(tmpdir(), "asctrl-dist-"));
const env = { ...process.env, ASCTRL_DATA_DIR: data, RELAY_TOKEN: "", RELAY_ALLOW_NO_TOKEN: "" };
const children = [];
let failures = 0;
const say = (ok, line) => {
  if (!ok) failures++;
  console.log(`${ok ? "✓" : "✗"} ${line}`);
};
const freePort = () =>
  new Promise((resolve) => {
    const s = createServer().listen(0, "127.0.0.1", () => {
      const { port } = s.address();
      s.close(() => resolve(port));
    });
  });
/** Starts `file` and resolves with its output once a line matches `ready`, or rejects when it exits first */
const start = (file, extra, ready) =>
  new Promise((resolve, reject) => {
    const child = spawn(process.execPath, [dist(file)], { env: { ...env, ...extra } });
    children.push(child);
    let out = "";
    const take = (b) => {
      out += b;
      if (ready.test(out)) resolve(out);
    };
    child.stdout.on("data", take);
    child.stderr.on("data", take);
    child.on("exit", (code) => reject(new Error(`${file} exited (${code}): ${out.trim()}`)));
    setTimeout(() => reject(new Error(`${file} did not start: ${out.trim()}`)), 15_000);
  });

try {
  console.log(`Node ${process.versions.node}`);

  // 1.
  const jsonl = spawn(process.execPath, [dist("console/jsonl.js")], { env });
  let listed = "";
  jsonl.stdout.on("data", (b) => (listed += b));
  jsonl.stdin.end('{"op":"list"}\n');
  await new Promise((r) => jsonl.on("exit", r));
  const reply = JSON.parse(listed.split("\n")[0] || "{}");
  const names = (reply.tools ?? reply.result?.tools ?? []).map((t) => t.name).sort().join(",");
  say(reply.ok === true && names === "act,connect,exec,query,resume", `JSON Lines lists the five tools: ${names || listed.trim().slice(0, 200)}`);

  // 2.
  const refused = await promisify(execFile)(process.execPath, [dist("relay/server.js")], { env }).then(
    () => null,
    (e) => e,
  );
  say(refused?.code === 1 && /RELAY_TOKEN/.test(refused.stderr + refused.stdout), "the relay refuses to start without RELAY_TOKEN");
  const relayPort = await freePort();
  const relayOut = await start("relay/server.js", { PORT: String(relayPort), RELAY_TOKEN: "dist-test-token" }, /listening/);
  say(/token required/.test(relayOut), `with a token it starts: ${relayOut.trim().split("\n")[0]}`);

  // 3.
  const keys = (...args) => promisify(execFile)(process.execPath, [dist("console/mcp-http.js"), "keys", ...args], { env });
  const added = await keys("add", "dist-test");
  const listedKeys = await keys("list");
  say(/asc_/.test(added.stdout) && /dist-test/.test(listedKeys.stdout), "access keys are added and listed");

  // 4.
  const httpPort = await freePort();
  await start("console/mcp-http.js", { PORT: String(httpPort), RELAY_URL: `ws://127.0.0.1:${relayPort}`, RELAY_TOKEN: "dist-test-token" }, /listening on/);
  const base = `http://127.0.0.1:${httpPort}`;
  const icon = await fetch(`${base}/favicon.ico`);
  const meta = await fetch(`${base}/.well-known/oauth-authorization-server`);
  const anon = await fetch(`${base}/mcp`, { method: "POST", headers: { "content-type": "application/json" }, body: "{}" });
  say(icon.status === 200 && meta.status === 200 && anon.status === 401, `the HTTP connector serves its icon (${icon.status}) and metadata (${meta.status}), and turns away a request without a key (${anon.status})`);
} catch (e) {
  console.error(e);
  failures++;
} finally {
  for (const c of children) c.kill();
  await new Promise((r) => setTimeout(r, 300));
  rmSync(data, { recursive: true, force: true, maxRetries: 6, retryDelay: 100 });
  console.log(failures ? `\n${failures} check(s) failed` : "\nAll checks passed");
  process.exit(failures ? 1 : 0);
}
