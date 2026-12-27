import { describe, expect, test } from "vitest";
import { formatBytes, formatRelative } from "./format";

describe("formatBytes", () => {
  test("megabytes use a comma", () => {
    expect(formatBytes(18_400_000)).toBe("18,4 MB");
  });
  test("bytes, KB and GB", () => {
    expect(formatBytes(512)).toBe("512 B");
    expect(formatBytes(4_200)).toBe("4,2 KB");
    expect(formatBytes(2_500_000_000)).toBe("2,5 GB");
  });
});

describe("formatRelative", () => {
  test("minutes ago", () => {
    const now = new Date("2026-11-20T21:40:00Z");
    const before = new Date(now.getTime() - 4 * 60_000);
    expect(formatRelative(before.toISOString(), now)).toBe("há 4 minutos");
  });
  test("yesterday and days", () => {
    const now = new Date("2026-11-20T12:00:00Z");
    expect(formatRelative("2026-11-19T12:00:00Z", now)).toBe("ontem");
    expect(formatRelative("2026-11-10T12:00:00Z", now)).toBe("há 10 dias");
  });
  test("no date", () => {
    expect(formatRelative(null)).toBe("nunca");
  });
});
