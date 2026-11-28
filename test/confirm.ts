// Asking first, on a real desktop: what can't be undone or sends something out waits for the person at the computer.
// Usage: node test/confirm.ts   (opens the bench window ~40 s; the overlay asks three times and the test answers it)
//
// 1. "Submit" sends something out: the overlay asks; the person says no: nothing happens, and the reply says so.
// 2. Asked again, the person says yes: it is done.
// 3. A checkbox is reversible: no question.
// 4. A declaration raises the level: "Agree" with effect: "irreversible" asks too, inside a program as well.
// 5. The action log has each click, its level and the answer.

import { execFile } from "node:child_process";
import { copyFileSync, existsSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { Suite, root } from "./desk.ts";

const log = path.join(tmpdir(), `asctrl-confirm-actions-${process.pid}.log`);
const s = new Suite("Confirm", { bench: true, env: { ASCTRL_CONFIRM: "external,irreversible", ASCTRL_ACTION_LOG: log } });
const { tech, say } = s;
const first = (t?: string) => (t ?? "").split("\n")[0];
const result = async () => (await tech.call("observe", { window: "Asctrl Bench", query: "Submitted" })).text ?? "";
/** The person answers the overlay's next question */
const person = (answer: "Allow" | "Deny") =>
  new Promise<string>((r) =>
    execFile("powershell.exe", ["-NoProfile", "-ExecutionPolicy", "Bypass", "-File", path.join(root, "test/answer.ps1"), "-Answer", answer, "-AgentPid", String(s.agent?.pid ?? 0)], (_e, out) => r(String(out).trim())),
  );
const refused = (data: unknown) => (data as { refused?: boolean } | undefined)?.refused === true;

// Kept beside the run's other output when a check fails, removed otherwise
s.after(() => {
  if (s.failures && existsSync(log)) copyFileSync(log, path.join(root, "test/out", path.basename(log)));
  rmSync(log, { force: true, maxRetries: 6, retryDelay: 100 });
});
const t0 = performance.now();
const at = () => `[${((performance.now() - t0) / 1000).toFixed(1)} s]`;

await s.run(async () => {
  await tech.connectLocalDriver({ launch: false, waitMs: 30_000 });
  await tech.call("wait_for", { appears: "Asctrl Bench", timeoutSec: 15 });
  const named = await tech.call("set_value", { window: "Asctrl Bench", target: "Name", value: "secret123", after: "none" });
  if (!named.ok) throw new Error(`could not type the name: ${named.error}`);

  // 1.
  let said = person("Deny");
  let r = await tech.call("click", { window: "Asctrl Bench", target: "Submit", after: "none" });
  let pressed = await said;
  say(pressed === "pressed Deny" && !r.ok && refused(r.data) && !/Submitted: /.test(await result()), `${at()} "Submit" waited for the person, who said no: nothing was done: ${first(r.error)}`);

  // 2.
  said = person("Allow");
  r = await tech.call("click", { window: "Asctrl Bench", target: "Submit", after: "none" });
  pressed = await said;
  say(pressed === "pressed Allow" && r.ok && /Submitted: secret123/.test(await result()), `${at()} asked again, the person said yes (${pressed}), and it was done: ${first(r.text ?? r.error)}`);

  // 3.
  const t = performance.now();
  r = await tech.call("click", { window: "Asctrl Bench", target: "Agree", after: "none" });
  say(r.ok && performance.now() - t < 3000, `${at()} a checkbox is reversible: no question (${Math.round(performance.now() - t)} ms)${r.ok ? "" : ": " + first(r.error)}`);

  // 4. Inside a program: the step waits for the answer like a single action does
  said = person("Deny");
  r = await tech.call("exec", { script: `return await attempt("click", { window: "Asctrl Bench", target: "Agree", effect: "irreversible", after: "none" });`, learn: false, waitSec: 60 });
  pressed = await said;
  say(pressed === "pressed Deny" && /did not allow/.test(r.text ?? ""), `${at()} declared irreversible inside a program, the checkbox asked first, and the no stopped it: ${first(r.text ?? r.error)}`);

  // 5.
  const lines = existsSync(log) ? readFileSync(log, "utf8").trim().split("\n").map((l) => JSON.parse(l)) : [];
  const clicks = lines.filter((l) => l.tool === "click").map((l) => `${l.effect}:${l.asked}:${l.ok}`).join(" | ");
  say(clicks === "external:false:false | external:true:true | reversible:null:true | irreversible:false:false", `${at()} the log has each click, its level and the answer: ${clicks}`);
});
