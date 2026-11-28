// Agent UI: no window, just a moving orb of light. Every UI element floats on a transparent fullscreen overlay.

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { center, hit, home, initGeo, isTauri, primary, snap, syncHits, type OverlayInfo } from "./geo";
import { orb } from "./orb";
import { bloom, ripple, sheen } from "./light";
import { collapse, expand, isShown, relayout as relayoutEdge } from "./edge";
import { fxEnd, fxPlan, fxStart, fxStep, recallPointers, workAbandoned, type FxEvent } from "./fx";
import { EASE, play, sleep, SPRING } from "./motion";
import { runDemo } from "./demo";
import { setSession } from "./think";
import { probe } from "./probe";
import { replay, type Line } from "./replay";

type Status = { asking?: boolean } & (
  | { state: "local" }
  | { state: "connecting" }
  | { state: "offline"; message?: string }
  | { state: "ready"; code: string }
  | { state: "connected"; techName: string; code: string }
);

const $ = <T extends HTMLElement = HTMLElement>(id: string) => document.getElementById(id) as T;

const codeCard = $("code-card");
const menu = $("menu");
const orbHit = $<HTMLButtonElement>("orb-hit");

let state: Status["state"] = "connecting";
let lastCode = "";
let entered = false;

// ---------------- Assist code ----------------

function renderCode(code: string) {
  if (code === lastCode) return;
  lastCode = code;
  const box = $("code");
  box.replaceChildren();
  box.setAttribute("aria-label", `Assist code ${code.split("").join(" ")}`);
  [...code].forEach((d, i) => {
    if (i === 3) box.append(Object.assign(document.createElement("span"), { className: "gap" }));
    const el = document.createElement("span");
    el.className = "digit";
    el.textContent = d;
    el.style.animationDelay = `${260 + i * 60}ms`;
    box.append(el);
  });
}

// ---------------- Panel visibility and position ----------------

// Panels sit next to the orb: position goes on `translate`, the show/hide scale on `transform`, so they don't interfere.
// Size is measured once when shown; layout is never read while the orb moves.
const consent = $("consent");
const PANELS: [HTMLElement, "left" | "below"][] = [
  [codeCard, "left"],
  [menu, "left"],
  [consent, "left"],
];
const sizes = new Map<HTMLElement, { w: number; h: number }>();

function placePanel(p: HTMLElement, prefer: "left" | "below") {
  const size = sizes.get(p);
  if (p.hidden || !size) return;
  const { w, h } = size;
  const work = primary().work;
  const o = orb.pos;
  let x: number;
  let y: number;
  if (prefer === "left" && o.x - w - 52 > work.x) {
    x = o.x - w - 44;
    y = o.y - h / 2;
  } else {
    x = o.x - w / 2;
    y = o.y + 48;
  }
  x = snap(Math.min(Math.max(x, work.x + 12), work.x + work.w - w - 12));
  y = snap(Math.min(Math.max(y, work.y + 12), work.y + work.h - h - 12));
  p.style.translate = `${x}px ${y}px`;
  // Scale origin points at the orb, so the panel appears to unfold from it
  p.style.transformOrigin = `${o.x - x}px ${o.y - y}px`;
}

orb.onMove(() => {
  for (const [p, prefer] of PANELS) placePanel(p, prefer);
});

// What each panel should be: one closing is not hidden until its animation ends, and asked to show again
// before then (a second question right after an answer), it has to come back rather than vanish
const wanted = new Map<HTMLElement, boolean>();
const panelShown = (p: HTMLElement) => wanted.get(p) ?? !p.hidden;

function showPanel(p: HTMLElement, on: boolean, interactive = false) {
  const prefer = PANELS.find(([q]) => q === p)?.[1] ?? "left";
  const was = panelShown(p);
  wanted.set(p, on);
  if (on === was) {
    if (on) {
      sizes.set(p, { w: p.offsetWidth, h: p.offsetHeight });
      placePanel(p, prefer);
    }
    return;
  }
  if (on) {
    p.getAnimations().forEach((a) => a.cancel());
    p.hidden = false;
    sizes.set(p, { w: p.offsetWidth, h: p.offsetHeight });
    placePanel(p, prefer);
    play(p, [{ opacity: 0, transform: "scale(.6)" }, { opacity: 1, transform: "scale(1)" }], { spring: SPRING.pop, fill: "none" });
    if (p !== menu) sheen(p, 260);
  } else {
    const a = play(p, [{ opacity: 1, transform: "scale(1)" }, { opacity: 0, transform: "scale(.7)" }], { duration: 220, easing: EASE.in });
    const done = () => {
      if (!wanted.get(p)) p.hidden = true;
    };
    a.finished.then(done, done);
  }
  if (interactive) hit(p, on);
}

// ---------------- Hover menu ----------------

let menuTimer: number | undefined;
function openMenu() {
  window.clearTimeout(menuTimer);
  resetQuit();
  showPanel(menu, true, true);
}
function closeMenuSoon() {
  window.clearTimeout(menuTimer);
  menuTimer = window.setTimeout(() => showPanel(menu, false, true), 500);
}
// Only a click opens the menu: hovering over the orb shows nothing, so the pointer passing by never pops it up
orbHit.addEventListener("click", () => (panelShown(menu) ? showPanel(menu, false, true) : openMenu()));
orbHit.addEventListener("mouseleave", closeMenuSoon);
menu.addEventListener("mouseenter", () => window.clearTimeout(menuTimer));
menu.addEventListener("mouseleave", closeMenuSoon);

const quitBtn = $<HTMLButtonElement>("btn-quit");
let quitArmed = false;
function resetQuit() {
  quitArmed = false;
  quitBtn.textContent = "Quit";
}
quitBtn.addEventListener("click", async () => {
  if (!quitArmed) {
    quitArmed = true;
    quitBtn.textContent = "Click again to quit";
    return;
  }
  showPanel(menu, false, true);
  orb.setMood("happy");
  await sleep(450);
  ripple(orb.pos, { size: 60, ms: 520, from: 1.8, to: 0.3 });
  orb.show(false);
  await sleep(500);
  if (isTauri) invoke("quit");
});
$("btn-end").addEventListener("click", () => {
  showPanel(menu, false, true);
  if (isTauri) invoke("disconnect");
  else render({ state: "ready", code: lastCode });
});
$("btn-code").addEventListener("click", () => {
  if (isTauri) invoke("new_code").catch(() => {});
});

// Asking before risky actions: on or off for as long as the driver runs; off only with no AI connected
const askingBtn = $<HTMLButtonElement>("btn-asking");
let asking = true;
function renderAsking(on: boolean) {
  asking = on;
  askingBtn.setAttribute("aria-checked", String(on));
  const locked = on && state === "connected";
  askingBtn.disabled = locked;
  $("asking-hint").hidden = !locked;
}
askingBtn.addEventListener("click", () => {
  if (askingBtn.disabled) return;
  if (isTauri) invoke("set_asking", { on: !asking }).catch(() => {});
  else renderAsking(!asking);
});

// ---------------- Question: an action that can't be undone or sends something out ----------------

type Ask = { techName: string; what: string; level: "irreversible" | "external"; timeoutSec: number };
let askTimer: number | undefined;

function showAsk(q: Ask) {
  $("consent-name").textContent = q.techName || "The AI";
  $("consent-ask").textContent = q.level === "external" ? "wants to send something out" : "wants to do something that can't be undone";
  $("act-what").textContent = q.what;
  showPanel(menu, false, true);
  showPanel(consent, true, true);
  orb.setMood("ask");
  orb.bump(1);
  const bar = $("timer-bar");
  const started = Date.now();
  window.clearInterval(askTimer);
  const tick = () => {
    const left = Math.max(0, q.timeoutSec - (Date.now() - started) / 1000);
    bar.style.transform = `scaleX(${left / q.timeoutSec})`;
    $("timer-sec").textContent = String(Math.ceil(left));
    if (left <= 0) window.clearInterval(askTimer);
  };
  tick();
  askTimer = window.setInterval(tick, 200);
}

function hideAsk() {
  window.clearInterval(askTimer);
  if (!panelShown(consent)) return;
  showPanel(consent, false, true);
  if (state === "connected") orb.setMood("idle");
}

async function answer(allow: boolean) {
  hideAsk();
  if (allow) {
    orb.setMood("happy");
    ripple(orb.pos, { size: 60, ms: 700 });
  }
  if (isTauri) await invoke("respond", { allow });
}
$("btn-allow").addEventListener("click", () => answer(true));
$("btn-deny").addEventListener("click", () => answer(false));

// ---------------- State machine ----------------

function render(s: Status) {
  const enteredController = state !== "connected" && s.state === "connected";
  const leftController = state === "connected" && s.state !== "connected";
  state = s.state;
  if (leftController && state !== "ready") void collapse();
  document.body.dataset.state = s.state;
  renderAsking(s.asking ?? asking);
  setSession(s.state);
  if (s.state !== "connected") workAbandoned();

  switch (s.state) {
    case "connecting":
      $("connection-status").textContent = "Connecting to your relay…";
      orb.setMood("ready");
      showPanel(codeCard, false);
      break;
    case "local":
    case "offline":
      $("connection-status").textContent = s.state === "local" ? "Local control only" : (s.message || "Relay offline");
      void recallPointers();
      orb.setMood(s.state === "local" ? "ready" : "offline");
      showPanel(codeCard, false);
      if (entered) orb.goTo(home(), "slow");
      break;
    case "ready":
      $("connection-status").textContent = "Ready for pairing";
      renderCode(s.code);
      if (leftController || isShown()) {
        void collapse().then(() => {
          orb.goTo(home(), "slow");
          if (state === "ready") showPanel(codeCard, true);
        });
      } else if (entered) {
        orb.goTo(home(), "slow");
        showPanel(codeCard, true);
      }
      orb.setMood("ready");
      break;
    case "connected":
      $("connection-status").textContent = `Connected to ${s.techName}`;
      showPanel(codeCard, false);
      if (enteredController || !isShown()) void expand().then(() => { if (state === "connected") orb.setMood("idle"); });
      else {
        orb.goTo(home(), "slow");
        orb.setMood("idle");
      }
      break;
  }
}

// ---------------- Entrance ----------------

async function entrance() {
  const c = center(primary().work);
  orb.place(c);
  await sleep(300);
  orb.show(true);
  bloom(c, { size: 380, ms: 950 });
  ripple(c, { size: 90, ms: 950, to: 3 });
  await sleep(1200);
  entered = true;
  // The state may have changed during the entrance; settle according to the current one
  if (state === "ready") {
    orb.goTo(home(), "slow");
    await sleep(650);
    if (state === "ready") showPanel(codeCard, true);
  } else if (state !== "connected") orb.goTo(home(), "slow");
}

// ---------------- Boot ----------------

async function fetchGeo() {
  let info: OverlayInfo | null = null;
  if (isTauri) {
    try {
      info = await invoke<OverlayInfo>("overlay_info");
    } catch {
      info = null;
    }
  }
  initGeo(info);
}

async function boot() {
  await fetchGeo();
  orb.place(center(primary().work));
  hit(orbHit, true);
  // Interactive regions: this query costs almost nothing when the layout has not changed
  window.setInterval(syncHits, 100);

  // Re-lay out after monitors are plugged/unplugged or resolution/scaling changes
  let relayout: number | undefined;
  let lastLayout = 0;
  const onGeoChange = () => {
    window.clearTimeout(relayout);
    relayout = window.setTimeout(async () => {
      if (Date.now() - lastLayout < 2000) return;
      lastLayout = Date.now();
      await fetchGeo();
      relayoutEdge();
      if (entered) orb.goTo(home(), "normal");
    }, 300);
  };
  window.addEventListener("resize", onGeoChange);

  if (isTauri) {
    await listen<Status>("status", (e) => render(e.payload));
    await listen<FxEvent>("fx", (e) => {
      const p = e.payload;
      if (p.phase === "plan") fxPlan(p);
      else if (p.phase === "start") fxStart(p);
      else if (p.phase === "step") fxStep(p);
      else fxEnd(p);
    });
    await listen<Ask | null>("ask", (e) => (e.payload ? showAsk(e.payload) : hideAsk()));
    $("admin-tag").hidden = !(await invoke<boolean>("is_admin"));
    render(await invoke<Status>("get_status"));
    // A question already up when the overlay (re)loads
    const q = await invoke<Ask | null>("get_question");
    if (q) showAsk(q);
    void entrance();
  } else if (probe.on) {
    // test/fxcheck.ts: a recorded log played through the real overlay, measured as it draws
    (window as unknown as Record<string, unknown>).fxReplay = (info: OverlayInfo | null, lines: Line[], tail = 9000) =>
      replay(info, lines, tail, () => {
        orb.place(center(primary().work));
        orb.show(true);
        render({ state: "connected", techName: "Replay", code: "000000" });
      });
  } else {
    document.body.classList.add("demo");
    void entrance();
    runDemo({ render });
  }
}

void boot();
