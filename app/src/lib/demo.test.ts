// The state machine the UI is allowed to rely on. These are the rules the Rust
// side must implement identically; a change here that Rust does not make is a
// disagreement between two backends, and the test is the place it shows.
import { describe, expect, it } from "vitest";
import { DemoBackend } from "./demo";
import type { CoreEvent } from "./types";

function backend() {
  const events: CoreEvent[] = [];
  const b = new DemoBackend((e) => events.push(e));
  return { b, events };
}

const item = async (b: DemoBackend, id: string) => {
  const all = (await b.invoke("get_downloads")) as Array<{ id: string; status: string }>;
  return all.find((d) => d.id === id)!;
};

describe("approval is a gate, not a suggestion", () => {
  it("a captured item is born pendingApproval and stays there", async () => {
    const { b } = backend();
    expect((await item(b, "d4")).status).toBe("pendingApproval");
    // Nothing in the simulator's tick may move a pending item: no clock, no
    // queue slot, no retry.
    await new Promise((r) => setTimeout(r, 700));
    expect((await item(b, "d4")).status).toBe("pendingApproval");
  });

  it("start on a pending item is refused, not silently upgraded", async () => {
    const { b } = backend();
    await expect(b.invoke("start_items", { ids: ["d4"] })).rejects.toThrow(/needs approval/);
    expect((await item(b, "d4")).status).toBe("pendingApproval");
  });

  it("approve is the only way out, and it queues rather than starts", async () => {
    const { b } = backend();
    await b.invoke("approve_items", { ids: ["d4"] });
    expect((await item(b, "d4")).status).toBe("queued");
  });

  it("reject cancels and never comes back", async () => {
    const { b } = backend();
    await b.invoke("reject_items", { ids: ["d9"] });
    expect((await item(b, "d9")).status).toBe("cancelled");
    await b.invoke("resume_items", { ids: ["d9"] });
    expect((await item(b, "d9")).status).toBe("cancelled");
  });
});

describe("transitions", () => {
  it("pause only touches what is running", async () => {
    const { b } = backend();
    await b.invoke("pause_items", { ids: ["d3", "d4"] });
    expect((await item(b, "d3")).status).toBe("completed");
    expect((await item(b, "d4")).status).toBe("pendingApproval");
  });

  it("retry only brings back a failure", async () => {
    const { b } = backend();
    await b.invoke("retry_items", { ids: ["d7", "d3"] });
    expect((await item(b, "d7")).status).toBe("starting");
    expect((await item(b, "d3")).status).toBe("completed");
  });

  it("an unknown command is an error, not a no-op", async () => {
    const { b } = backend();
    await expect(b.invoke("does_not_exist")).rejects.toThrow(/unknown command/);
  });
});

describe("settings", () => {
  it("a patch keeps what it does not touch", async () => {
    const { b } = backend();
    const next = (await b.invoke("update_settings", { patch: { theme: "light" } })) as { theme: string; maxConnections: number };
    expect(next.theme).toBe("light");
    expect(next.maxConnections).toBe(8);
  });
});
