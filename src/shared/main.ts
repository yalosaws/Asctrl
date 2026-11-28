// Whether a module is the script node was started with (import.meta.main, which Node 22 lacks)
import { realpathSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

export function isMain(moduleUrl: string): boolean {
  const started = process.argv[1];
  if (!started) return false;
  let file: string;
  try {
    file = realpathSync(path.resolve(started));
  } catch {
    return false;
  }
  const self = fileURLToPath(moduleUrl);
  return process.platform === "win32" ? file.toLowerCase() === self.toLowerCase() : file === self;
}
