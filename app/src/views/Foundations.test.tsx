import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { Foundations } from "./Foundations";

describe("the token browser", () => {
  it("renders every Core palette and both modes", () => {
    render(<Foundations />);
    expect(screen.getByText("Core Colors / primary")).toBeTruthy();
    expect(screen.getByText("Core Colors / gray")).toBeTruthy();
    expect(screen.getByText("Color System, both modes side by side")).toBeTruthy();
    // Both mode panels exist, and each carries its attribute so the sample
    // colours are the mode's, not the page's.
    expect(document.querySelectorAll('[data-theme="dark"]').length).toBeGreaterThan(0);
    expect(document.querySelectorAll('[data-theme="light"]').length).toBeGreaterThan(0);
  });

  it("shows all five button types and all five states", () => {
    render(<Foundations />);
    for (const t of ["Primary", "Secondary", "Tertiary", "Danger", "Warning"]) {
      expect(screen.getAllByText(t).length).toBeGreaterThan(0);
    }
    for (const s of ["Default", "Hover", "Pressed", "Focus", "Disabled"]) {
      expect(screen.getAllByText(s).length).toBe(1);
    }
  });
});
