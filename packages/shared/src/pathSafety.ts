const RESERVED_WIN = new Set([
  "CON",
  "PRN",
  "AUX",
  "NUL",
  "COM1",
  "COM2",
  "COM3",
  "COM4",
  "COM5",
  "COM6",
  "COM7",
  "COM8",
  "COM9",
  "LPT1",
  "LPT2",
  "LPT3",
  "LPT4",
  "LPT5",
  "LPT6",
  "LPT7",
  "LPT8",
  "LPT9",
]);

export function isReservedWindowsName(component: string): boolean {
  const stem = component.split(".")[0].replace(/[ .]+$/g, "").toUpperCase();
  return RESERVED_WIN.has(stem);
}

export function sanitizeRelativePath(raw: string): string {
  if (!raw || raw.length > 1024) {
    throw new Error("Invalid relative path length");
  }
  if (raw.includes("\0") || raw.startsWith("/") || raw.startsWith("\\")) {
    throw new Error("Absolute or null-byte path rejected");
  }
  if (/^[a-zA-Z]:/.test(raw)) {
    throw new Error("Drive letter path rejected");
  }
  const segments = raw.replace(/\\/g, "/").split("/");
  if (segments.length > 64) {
    throw new Error("Path depth exceeds limit");
  }
  for (const seg of segments) {
    if (!seg || seg === "." || seg === "..") {
      throw new Error(`Unsafe path segment '${seg}' rejected`);
    }
    if (seg.endsWith(".") || seg.endsWith(" ")) {
      throw new Error("Trailing dot or space rejected");
    }
    if (/[\x00-\x1f\x7f<>:"|?*]/.test(seg)) {
      throw new Error("Disallowed filename character rejected");
    }
    if (isReservedWindowsName(seg)) {
      throw new Error(`Reserved Windows device filename '${seg}' rejected`);
    }
  }
  return segments.join("/");
}
