// End-to-end WSS pairing with a private CA, a TLS terminator, the relay and the Windows driver.
// Requires openssl on PATH. All sockets and certificate trust stay local to this fixture.
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import net, { type AddressInfo } from "node:net";
import { tmpdir } from "node:os";
import path from "node:path";
import tls from "node:tls";
import { TechClient } from "../src/console/tech-client.ts";
import { driverExecutable, owned } from "./fixtures.ts";

const root = path.resolve(import.meta.dirname, "..");
const dir = mkdtempSync(path.join(tmpdir(), "asctrl-wss-"));
const token = "asctrl-fixture-" + process.pid;
process.env.RELAY_TOKEN = token;
process.env.RELAY_HOST = "127.0.0.1";
const { startRelay } = await import("../src/relay/server.ts");
const relay = startRelay(0);
let proxy: tls.Server | undefined;
let driver: ReturnType<typeof spawn> | undefined;
let client: TechClient | undefined;
try {
  await once(relay, "listening");
  const port = (relay.address() as AddressInfo).port;
  const ssl = (...args: string[]) => execFileSync("openssl", args, { cwd: dir, stdio: "pipe", windowsHide: true });
  ssl("req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "1", "-subj", "/CN=Asctrl fixture CA",
    "-addext", "basicConstraints=critical,CA:TRUE", "-keyout", "ca.key", "-out", "ca.pem");
  ssl("req", "-newkey", "rsa:2048", "-nodes", "-subj", "/CN=localhost", "-keyout", "server.key", "-out", "server.csr");
  writeFileSync(path.join(dir, "leaf.ext"), "subjectAltName=DNS:localhost\nbasicConstraints=CA:FALSE\nextendedKeyUsage=serverAuth\n");
  ssl("x509", "-req", "-in", "server.csr", "-CA", "ca.pem", "-CAkey", "ca.key", "-CAcreateserial",
    "-days", "1", "-extfile", "leaf.ext", "-out", "server.pem");
  proxy = tls.createServer({ cert: readFileSync(path.join(dir, "server.pem")), key: readFileSync(path.join(dir, "server.key")) }, (socket) => {
    const upstream = net.connect(port, "127.0.0.1");
    socket.on("error", () => upstream.destroy());
    upstream.on("error", () => socket.destroy());
    socket.on("close", () => upstream.destroy());
    upstream.on("close", () => socket.destroy());
    socket.pipe(upstream).pipe(socket);
  });
  proxy.listen(0, "127.0.0.1");
  await once(proxy, "listening");
  const url = `wss://localhost:${(proxy.address() as AddressInfo).port}/relay`;
  client = new TechClient(url, "WSS fixture", token);
  await assert.rejects(client.connect("123456"), /certificate|issuer/i);
  console.log("PASS untrusted relay certificate refused");
  tls.setDefaultCACertificates([...tls.getCACertificates("default"), readFileSync(path.join(dir, "ca.pem"), "utf8")]);
  const registered = new Promise<void>((resolve, reject) => {
    const timer = setTimeout(() => reject(new Error("Driver did not register over WSS")), 25_000);
    relay.on("connection", (socket) => socket.once("message", (raw) => {
      if (JSON.parse(raw.toString()).type === "agent_hello") { clearTimeout(timer); resolve(); }
    }));
  });
  driver = owned(() => spawn(driverExecutable(root), ["--code", "123456", "--relay", url], {
    env: { ...process.env, ASCTRL_RELAY_CA_FILE: path.join(dir, "ca.pem"), ASCTRL_LOCAL_FILE: path.join(dir, "local.json"), ASCTRL_BROWSER_PIPE: `asctrl-tls-${process.pid}` },
    stdio: "ignore",
  }));
  await registered;
  await client.connect("123456");
  assert.equal(client.local, false);
  assert.ok((await client.call("timeline", {})).ok);
  console.log("PASS driver and controller paired through TLS and executed a read");
} finally {
  client?.disconnect();
  if (driver?.pid && driver.exitCode === null) {
    const exited = once(driver, "exit");
    driver.kill();
    await exited;
  }
  for (const ws of relay.clients) ws.terminate();
  relay.close();
  proxy?.close();
  rmSync(dir, { recursive: true, force: true });
}
