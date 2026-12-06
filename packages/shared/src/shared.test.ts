import { describe, expect, it } from "vitest";
import {
  formatBytes,
  normalizeShortCode,
  parsePairingUri,
  renderPairingUri,
  sanitizeRelativePath,
} from "./index";

describe("@anything/shared", () => {
  it("formats byte sizes consistently", () => {
    expect(formatBytes(0)).toBe("0 B");
    expect(formatBytes(1024)).toBe("1.0 KB");
    expect(formatBytes(15 * 1024 * 1024)).toBe("15.0 MB");
  });

  it("roundtrips QR pairing URIs and short codes", () => {
    expect(normalizeShortCode("any 4829 k7m2")).toBe("ANY-4829-K7M2");
    const uri = renderPairingUri({
      protocol_version: 1,
      device_id: "dev123",
      display_name: "Test Laptop",
      platform: "windows",
      fingerprint_hex: "ab".repeat(32),
      addrs: ["192.168.1.5:48720"],
      relay_url: null,
      token_id: "tok1",
      pairing_secret_b64: "c2VjcmV0",
      short_code: "ANY-4829-K7M2",
      expires_at_unix_ms: 1_900_000_000_000,
    });
    const parsed = parsePairingUri(uri);
    expect(parsed.device_id).toBe("dev123");
    expect(parsed.addrs).toEqual(["192.168.1.5:48720"]);
  });

  it("blocks malicious path traversal and reserved names", () => {
    expect(sanitizeRelativePath("docs\\notes.txt")).toBe("docs/notes.txt");
    expect(() => sanitizeRelativePath("../secret.txt")).toThrow();
    expect(() => sanitizeRelativePath("C:\\Windows\\win.ini")).toThrow();
    expect(() => sanitizeRelativePath("sub/CON.txt")).toThrow();
  });
});
