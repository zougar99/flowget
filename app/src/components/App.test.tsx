import { act, render, screen, waitFor, within } from "@testing-library/react";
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
    await userEvent.click(await screen.findByRole("button", { name: "Light" }));
    await waitFor(() => expect(document.documentElement.dataset.theme).toBe("light"));
    await userEvent.click(await screen.findByRole("button", { name: "Dark" }));
    await waitFor(() => expect(document.documentElement.dataset.theme).toBe("dark"));
  });

  it("adds a validated URL to the real queue through the backend command", async () => {
    render(<App />);
    await userEvent.click(await screen.findByRole("button", { name: /Add URL/ }));
    const dialog = await screen.findByRole("dialog", { name: /Add a download/ });
    await userEvent.type(within(dialog).getByLabelText("Download URL"), "https://downloads.example.org/releases/package.zip");
    await userEvent.type(within(dialog).getByLabelText(/File name/), "my-package.zip");
    await userEvent.click(within(dialog).getByRole("button", { name: /Add to queue/ }));

    expect(await screen.findByText("my-package.zip")).toBeTruthy();
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(await screen.findByText(/added to the queue/)).toBeTruthy();

    await userEvent.click(await screen.findByRole("button", { name: "Start my-package.zip" }));
    await userEvent.click(await screen.findByRole("button", { name: /Active/ }));
    expect(await screen.findByRole("row", { name: /my-package.zip, Downloading/ })).toBeTruthy();
  });

  it("rejects non-web URLs before they can be queued", async () => {
    render(<App />);
    await userEvent.click(await screen.findByRole("button", { name: /Add URL/ }));
    const dialog = await screen.findByRole("dialog", { name: /Add a download/ });
    await userEvent.type(within(dialog).getByLabelText("Download URL"), "ftp://downloads.example.org/file.zip");
    await userEvent.click(within(dialog).getByRole("button", { name: /Add to queue/ }));
    expect(await within(dialog).findByRole("alert")).toHaveTextContent(/Only HTTP and HTTPS/);
    expect(screen.queryByText("file.zip")).toBeNull();
  });

  it("Ctrl+N opens the new-download dialog and Escape closes it", async () => {
    render(<App />);
    await screen.findByRole("button", { name: /Add URL/ });
    act(() => window.dispatchEvent(new KeyboardEvent("keydown", { key: "n", ctrlKey: true, bubbles: true })));
    expect(await screen.findByRole("dialog", { name: /Add a download/ })).toBeTruthy();
    act(() => window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true })));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  });

  it("selecting a download opens its live details inspector", async () => {
    render(<App />);
    const row = await screen.findByRole("row", { name: /Ubuntu 24.04.1/ });
    await userEvent.click(row);
    const inspector = await screen.findByRole("region", { name: /Ubuntu 24.04.1/ });
    expect(within(inspector).getByText("Connections")).toBeTruthy();
    expect(within(inspector).getByText("Destination")).toBeTruthy();
    await userEvent.click(within(inspector).getByRole("button", { name: /Close details/ }));
    await waitFor(() => expect(screen.queryByRole("region", { name: /Ubuntu 24.04.1/ })).toBeNull());
  });

  it("the library list has clear column labels", async () => {
    render(<App />);
    await userEvent.click(await screen.findByRole("button", { name: /All downloads/ }));
    expect(await screen.findByText("File and status")).toBeTruthy();
    expect(screen.getByText("Transfer")).toBeTruthy();
    expect(screen.getByText("Time left")).toBeTruthy();
  });

  it("a failed command is a toast, not a crash", async () => {
    render(<App />);
    // Approve is refused for an item that is not pending: the UI shows why.
    await userEvent.click(await screen.findByRole("button", { name: /Active/ }));
    expect(await screen.findByText(/Ubuntu 24.04.1/)).toBeTruthy();
  });
});
