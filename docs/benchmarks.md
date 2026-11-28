# Release verification

The release target is Windows x64. The agent benchmark has ten tasks each in a browser, Windows Settings, Office and VS Code. Checks inspect file contents, form submissions or an answer against a machine reading. Controller tests and desktop-action benchmarks count separate assertions and must be reported separately.

## Test environment

- Windows 11 Pro, build 26200, Intel Core i7-12800HX.
- Node.js 24.20.0, Rust toolchain with Cargo 1.99.1.
- Agent runner: Claude Code 2.1.330 using the Sonnet model selected by the account. The recorded model ID for the current implementation is `claude-sonnet-5-5`.
- Runs take turns on the same interactive desktop. The first 40-task run started while packaging and native compilation were underway. Its wall times include model, system and network variation.
- The earlier November 18 single-machine benchmark reported 39/40. Each new full run and any targeted rerun should keep their individual scores.

## First full agent run

On November 28, 2026 in Taipei, the local-first build passed all 40 tasks in one run. The driver SHA-256 was `46628f8c92139bd60fe53a0690f9cb7468c5ce1dd038a8e01ea457b7e825dbdf`. This run preceded the private-CA changes and used the local connection. Tokens include cached input, cache creation, new input and output, as returned by the model runner.

| Area | Passed | Mean seconds per task | Mean model calls | Mean tokens |
| --- | ---: | ---: | ---: | ---: |
| Browser | 10/10 | 25.5 | 8.0 | 102,315 |
| Windows Settings | 10/10 | 16.1 | 3.7 | 36,572 |
| Word, Excel and PowerPoint | 10/10 | 60.7 | 14.2 | 274,889 |
| VS Code | 10/10 | 39.5 | 9.8 | 183,548 |

All 20 saved Office and VS Code tasks from this run also passed a second inspection. The grader checks Excel formulas and row pairings, presentation slide order, title placeholders, and bullet formatting inherited from the slide master. Four altered files served as negative controls. The grader rejected the constant substituted for a formula, the score paired with the wrong name, reordered slides, and a paragraph whose bullet was removed.

To recheck saved artifacts, run `node test/p0/recheck.ts test/out/p0-<timestamp>.jsonl --all-artifacts` while the benchmark fixture directory still exists. It writes a separate `.artifacts.jsonl` file and preserves the original results.

## Packaged driver repeat

A second independent full run, using the portable Node runtime, controller and driver, also passed 40/40. The driver SHA-256 was `c055104134e353b0de595f9a5dc03914e1b50a2d21337cef63af3e20c8655924`. Mean task time was 36.7 seconds with 8.8 model calls. All 20 saved Office and VS Code artifacts passed the subsequent structural checks.

The next candidate, `b1086fd05f43809e5ab290db30dc3741536bd516a874af42421a77dfa77a4b7d`, passed 40/40 on the first attempt and all 20 file rechecks. Its mean was 29.2 seconds per task, its 95th percentile was 74.3 seconds, and it averaged 8.7 model calls. These repeat runs show how much elapsed time varies on this desktop even when the success rate stays the same.

The first attempt at a matched older-checkout run completed the ten browser and ten Settings tasks. Every subsequent response reported a Claude Code subscription limit. The original log is preserved and excluded from the speed and success-rate comparison. The runner now saves a separate `.interrupted.json` receipt and stops when the provider reports this limit. An offline test reproduced the provider's successful exit status and verified that it produced zero task scores.

## Controller and desktop verification

The first packaged driver passed 11 of 15 desktop suites. Two failures involved clipboard restoration, one involved a pending VS Code updater and one involved a Chrome for Testing installation without sandbox read permission. Each retest uses the same behavioral assertions. The extension suite subsequently passed with a sandbox-readable test installation, including opening an existing tab, cross-site frames and operating a covered window.

The final portable driver passed all 15 desktop integration suites in 282.1 seconds of summed suite time. This included the skills suite with the optional storage path unset, self-hosted TLS pairing, the Chromium extension, and the native clipboard integration test.

All 71 default native unit tests passed, including the regression that separates clipboard text from activity-wait metadata. Clippy passed with warnings treated as errors. TypeScript compilation and all nine controller regressions passed. The separate Windows native clipboard test passed after the driver began marking its temporary paste data. It checked text restoration, a newer copy of identical text and the handling of rich formats. The test wrapper restored and verified the clipboard formats it saved before the run.

The server archive installed its production dependencies in a fresh directory and passed 37 HTTP and controller checks. The unpacked Windows portable distribution ran from a different working directory with the relay and driver overrides unset. Its bundled runtime discovered the five tool schemas, started its own driver, connected locally, evaluated a program returning 42 and disconnected. The portable driver SHA-256 for this check was `b43caee8d4744d77974d1bd9b8a3d9869c514e0feabc5a5b2ce2225800f86ae5`.

A Python standard-library client launched the extracted controller from an unrelated directory. Over MCP stdio it completed initialization, listed the five tools and exited cleanly. Over JSON Lines it sent malformed JSON, listed tools, called an unknown tool and successfully listed tools again in the same process. These checks exercise the two interfaces an agent host can use without its own Windows integration.

The README's Caddy routes were exercised with Caddy 2.11.9, a freshly installed server archive and the portable driver. All services bound to loopback on independent ports. An unauthenticated HTTPS request received HTTP 401. An authenticated Streamable HTTP client listed five tools, paired through the private-CA WSS relay, executed a native program that returned 42 and disconnected. Both TLS connections used certificate verification.

The NSIS installer contains the same native executable as the portable package except for Tauri's three-byte installer-type marker (`UNK` becomes `NSS`). The installer is unsigned. A Windows shell confirmation stopped the install/uninstall smoke test before installation on this host.

The source ZIP was extracted into an empty directory and built without Git metadata, installed dependencies or an existing Cargo target directory. The README commands produced all six release files. All five payloads matched their entries in `SHA256SUMS`. The rebuilt source ZIP reproduced all 138 input files byte for byte. The separately rebuilt portable ZIP cold-started its own driver, executed a program returning 42 and disconnected.

### Desktop operations

The portable driver (`b43caee8…`) passed all 14 desktop benchmark tasks in 11.3 seconds of summed task time. Average tool round trips were 76 ms for five observations, 43 ms for four text reads, 55 ms for six screenshots, and 311 ms for eight clicks. These samples include dispatch and result collection. A five-action program in the separate timing suite ran in 445, 430 and 441 ms in its default mode. The clipboard wrapper verified all pre-test formats after the benchmark.

### Local controller startup

A fresh JSON Lines process listed its five tool schemas and exited. Each build received one warm-up followed by 12 measured launches, alternating the launch order in each pair. Both used the portable Node runtime. Skipping the Windows registry lookup for relay credentials in local-only mode reduced the median from 372 to 312 ms. The sample 95th percentiles were 606 and 359 ms.

### Comparing agent products

The P0 measurements use Claude Code as the model runner and Asctrl as its computer interface. No product-to-product success rate follows from them. Anthropic documents its native CLI computer-use mode as interactive and macOS-only. The Windows desktop app is a separate interface. [Claude Code computer-use requirements](https://code.claude.com/docs/en/computer-use)

An attempted same-machine test using the bundled OpenAI Windows Computer Use interface stopped before the first observation. Both the Node REPL and the desktop automation REPL reported `failed to write kernel assets` (Windows error 3) on initialization and again after a session reset. No timing or success score was recorded for that interface.

Full reruns are in progress. Per-task timings, assertions and raw results are written to `test/out/`. The redistribution packages exclude local configuration and raw benchmark logs.
