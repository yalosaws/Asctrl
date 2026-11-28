import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { copyFileSync, existsSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import path from "node:path";

// Build redistributable notices from the actual locked Windows build and its bundled UI.
const root = path.resolve(import.meta.dirname, "..");
const output = path.resolve(process.argv[2]);
const manifest = path.join(root, "agent-app/src-tauri/Cargo.toml");
const metadata = JSON.parse(execFileSync("cargo", ["metadata", "--locked", "--format-version", "1",
  "--filter-platform", "x86_64-pc-windows-msvc", "--manifest-path", manifest], { encoding: "utf8", maxBuffer: 64 * 1024 * 1024 }));
const crates = metadata.packages.filter(p => p.source).sort((a, b) => a.id.localeCompare(b.id, "en"));
const crateDir = name => path.dirname(crates.find(p => p.name === name).manifest_path);
const additions = path.join(import.meta.dirname, "notices");
const index = ["Asctrl Windows driver third-party notices", "",
  "Each crates.io link provides the unmodified source for the listed version. The inventory includes build dependencies.",
  "License and notice files retain their upstream paths inside each package directory.", ""];

function copy(source, destination) {
  const target = path.join(output, destination);
  mkdirSync(path.dirname(target), { recursive: true });
  copyFileSync(source, target);
}
function copyNotices(directory, target) {
  for (const file of readdirSync(directory, { recursive: true, withFileTypes: true })) {
    if (!file.isFile() || !/^(licen[cs]e|copying|notice|copyright)(?:$|[.-])/i.test(file.name)) continue;
    const name = path.join(file.parentPath, file.name);
    copy(name, path.join(target, path.relative(directory, name)));
  }
}
// These registry subpackages omit their workspace license at the crate root.
const workspaceLicenses = {
  "alloc-stdlib": path.join(crateDir("alloc-no-stdlib"), "LICENSE"),
  "rquickjs-core": path.join(crateDir("rquickjs"), "LICENSE"),
  "rquickjs-sys": path.join(crateDir("rquickjs"), "LICENSE"),
  "selectors": path.join(crateDir("cssparser"), "LICENSE"), // MPL 2.0 text
  "webview2-com": path.join(additions, "webview2-rs-LICENSE.txt"),
  "webview2-com-macros": path.join(additions, "webview2-rs-LICENSE.txt"),
  "webview2-com-sys": path.join(additions, "webview2-rs-LICENSE.txt"),
};
for (const crate of crates) {
  const directory = path.dirname(crate.manifest_path);
  const target = `crates/${crate.name}-${crate.version}`;
  copyNotices(directory, target);
  if (crate.license_file) copy(path.resolve(directory, crate.license_file), path.join(target, "LICENSE-declared"));
  if (Object.hasOwn(workspaceLicenses, crate.name)) copy(workspaceLicenses[crate.name], path.join(target, "LICENSE-project"));
  index.push(`${crate.name} ${crate.version} | ${crate.license || "see license file"} | https://crates.io/crates/${crate.name}/${crate.version}`);
}
const sdk = "1.0.3800.47";
const loader = readFileSync(path.join(crateDir("webview2-com-sys"), "x64/WebView2LoaderStatic.lib"));
if (createHash("sha256").update(loader).digest("hex") !== "89c6b872783b8f6c3cedbff618adb42082d455c615453ae10cfc753f1e8f25d8") {
  throw new Error("The locked WebView2 loader changed. Update its SDK notices to match the shipped library.");
}
for (const file of ["LICENSE.txt", "NOTICE.txt"]) copy(path.join(additions, `WebView2-${sdk}-${file}`), path.join("WebView2-SDK", file));
const apiDir = path.join(root, "agent-app/node_modules/@tauri-apps/api");
const api = JSON.parse(readFileSync(path.join(apiDir, "package.json"), "utf8"));
copyNotices(apiDir, "tauri-apps-api");
const compiler = execFileSync("rustc", ["--version"], { encoding: "utf8" }).trim();
const sysroot = execFileSync("rustc", ["--print", "sysroot"], { encoding: "utf8" }).trim();
const stdNotices = path.join(sysroot, "share/doc/rust/COPYRIGHT-library.html");
if (existsSync(stdNotices)) copy(stdNotices, "Rust/COPYRIGHT-library.html");
index.push("", `Rust standard library | ${compiler} | https://doc.rust-lang.org/${compiler.split(" ")[1]}/copyright.html`,
  `@tauri-apps/api ${api.version} | https://www.npmjs.com/package/@tauri-apps/api/v/${api.version}`,
  `Microsoft WebView2 SDK loader ${sdk} | https://www.nuget.org/packages/Microsoft.Web.WebView2/${sdk}`,
  "webview2-rs workspace license | https://github.com/wravery/webview2-rs/blob/edc2caf886175ccaebe86078c9cfe1ae2a187328/LICENSE", "");
writeFileSync(path.join(output, "INDEX.txt"), index.join("\n"));
