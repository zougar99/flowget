import { afterEach, describe, expect, it, vi } from "vitest";

describe("backend selection", () => {
  afterEach(() => {
    vi.unstubAllEnvs();
    vi.resetModules();
  });

  it("fails closed outside Tauri in production instead of returning demo data", async () => {
    vi.stubEnv("PROD", true);
    vi.resetModules();
    const { api } = await import("./api");
    await expect(api.bootstrap()).rejects.toThrow(/backend unavailable/i);
  });
});
