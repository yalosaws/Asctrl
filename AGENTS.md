# Deploying Asctrl: notes for coding agents

Asctrl lets an AI agent see and operate a Windows PC. It has three parts: a **driver** (`asctrl-agent.exe`, the app on the PC being controlled), a **controller** (Node.js; serves MCP stdio, JSON Lines or Streamable HTTP to the agent) and an optional **relay** for remote PCs. [README.md](README.md) has the full reference; this file is the short path from a fresh checkout to a working setup.

Follow it top to bottom, doing **one** of 2a and 2b, never both. Each step ends with a check: stop and report if the check fails rather than guessing around it.

## 0. Ask first

- The driver works on the **interactive desktop of the signed-in user**. It cannot run in a service, an SSH session or a container. If you are not running on that user's desktop, say so and stop.
- Starting the driver shows an orb on the user's screen. Connecting, and every desktop test suite, can move the mouse, type and open windows. Actions that can't be undone or that send something out wait for the user to click Allow on the orb (`ASCTRL_CONFIRM=off` on the driver turns that off). **Ask the user before any of that**, and never run `npm test`, `npm run bench`, `npm run timing`, `npm run test:desktop` or `node test/<suite>.ts` without their go-ahead.

## 1. Check the machine

```powershell
[Environment]::OSVersion.Version          # Windows 10 or 11, x64 (tested on Windows 11)
```

The driver needs WebView2 (built into Windows 11; on Windows 10 install the Evergreen runtime). That is all a release package needs: it brings its own Node.js and an already built driver. Only building from source (2b) also needs Node.js 22.18 or newer (`node -v`; 24.5 or newer for `scripts\package.ps1`), Rust (`cargo -V`) and the Visual Studio C++ build tools.

## 2. Get Asctrl: 2a or 2b, not both

Take 2a whenever [Releases](https://github.com/yalosaws/Asctrl/releases) has `asctrl-<version>-windows-x64.zip`. Take 2b only when there is no release, or when the user wants to change or rebuild the driver. A release needs no compiling: do not build anything after 2a.

## 2a. Install from a release (preferred)

```powershell
$dir = "$env:LOCALAPPDATA\Programs\Asctrl"          # or a folder the user names
# Download asctrl-<version>-windows-x64.zip and SHA256SUMS from the release, then:
Get-FileHash -Algorithm SHA256 .\asctrl-<version>-windows-x64.zip   # must match SHA256SUMS
Expand-Archive .\asctrl-<version>-windows-x64.zip -DestinationPath $dir
```

Check: `$dir\runtime\node.exe`, `$dir\src\console\mcp-server.ts` and `$dir\driver\asctrl-agent.exe` exist. The controller is then `"$dir\runtime\node.exe" "$dir\src\console\mcp-server.ts"`. Go on to step 3; skip 2b.

## 2b. Or build from this checkout (no release, or changing the driver)

Skip this if you did 2a.

```powershell
npm ci                                   # controller dependencies
npm --prefix agent-app ci                # driver UI dependencies
cd agent-app; npx tauri build --no-bundle; cd ..
```

Check: `agent-app\src-tauri\target\release\asctrl-agent.exe` exists. The controller finds it there by itself (or set `ASCTRL_DRIVER_EXE` to its full path). The controller is then `node <checkout>\src\console\mcp-server.ts`. `--no-bundle` skips the installer; `.\scripts\package.ps1` builds every release file instead, into `dist\release\<version>\`.

## 3. Check the controller (nothing appears on screen)

```powershell
'{"op":"list"}' | node src\console\jsonl.ts        # 2b, in the checkout
'{"op":"list"}' | & "$dir\runtime\node.exe" "$dir\src\console\jsonl.ts"   # 2a
```

Check: one JSON line with `"ok":true` that lists five tools: `connect`, `query`, `act`, `exec`, `resume`.

## 4. Register it with the agent

MCP clients take a stdio server. Use absolute paths, so the agent can start from any folder:

```json
{
  "mcpServers": {
    "asctrl": {
      "command": "C:\\absolute\\path\\to\\node.exe",
      "args": ["C:\\absolute\\path\\to\\src\\console\\mcp-server.ts"]
    }
  }
}
```

For a release folder, `command` is its `runtime\node.exe`. For a checkout, it is the `node.exe` that `(Get-Command node).Source` prints. Agents without MCP use JSON Lines (`src\console\jsonl.ts`, see the README).

## 5. First connection (with the user's go-ahead)

Call `connect` with `{}`, then `query` with `{"what":"observe","args":{"max":10}}`. The controller starts the driver if it is not running; the orb appears and the observe result lists the controls of the foreground window. Check: the reply describes what is on the user's screen. End with `act` `{"do":"disconnect"}`.

## Remote PCs and hosted agents

Controlling another PC needs a relay on a server you control, behind TLS, with the driver and controller both pointed at it; hosted agents connect through the HTTP connector. Follow [Remote access (self-hosted)](README.md#remote-access-self-hosted) in the README: it is the authoritative order of steps, environment variables and commands. Never put the relay token, pairing codes or connector keys in a file that is committed or shared.

## When something fails

- `The driver app is not running and was not found`: the driver is not built (2b) or not at the expected path; set `ASCTRL_DRIVER_EXE`.
- `node` older than 22.18: the controller runs TypeScript directly and needs Node 22.18+ (24 recommended). Use a release package's `runtime\node.exe`, install a newer Node, or run `npm run build` and use the same paths under `dist\` with `.js` (Node 20.12+).
- Rust build fails with an out-of-memory style `rustc` error on a small machine: close other heavy programs and build again.
- See [Troubleshooting](README.md#troubleshooting) in the README for the rest.
