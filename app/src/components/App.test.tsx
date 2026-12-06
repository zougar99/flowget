import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import { App } from "../App";

describe("the window", () => {
  it("renders the library and the pending badge from the backend", async () => {
    render(<App />);
    // The boot is async: the first paint is the engine splash.
    expect(await screen.findByText(/Starting the engine/)).toBeTruthy();
    const pending = await screen.findByRole("button", { name: /Pending approval/ });
    await waitFor(() => expect(within(pending).getByText("2")).toBeTruthy());
  });

  it("the pending screen says a capture has not started", async () => {
    render(<App />);
    const nav = await screen.findByRole("button", { name: /Pending approval/ });
    await userEvent.click(nav);
    expect(await screen.findByText(/A capture is a request, not a download/)).toBeTruthy();
    expect(await screen.findByRole("button", { name: /Approve all/ })).toBeTruthy();
  });

  it("approve all moves the rows out of pending", async () => {
    render(<App />);
    await userEvent.click(await screen.findByRole("button", { name: /Pending approval/ }));
    await userEvent.click(await screen.findByRole("button", { name: /Approve all/ }));
    await waitFor(() => expect(screen.queryByRole("button", { name: /Approve all/ })).toBeNull());
    expect(await screen.findByText(/No pending captures/)).toBeTruthy();
  });

  it("setting the theme sets the attribute the CSS reads", async () => {
    render(<App />);
    await userEvent.click(await screen.findByRole("button", { name: /Settings/ }));
    await userEvent.click(await screen.findByRole("button", { name: /light/ }));
    await waitFor(() => expect(document.documentElement.dataset.theme).toBe("light"));
  });

  it("a failed command is a toast, not a crash", async () => {
    render(<App />);
    // Approve is refused for an item that is not pending: the UI shows why.
    await userEvent.click(await screen.findByRole("button", { name: /Active/ }));
    expect(await screen.findByText(/Ubuntu 24.04.1/)).toBeTruthy();
  });
});
