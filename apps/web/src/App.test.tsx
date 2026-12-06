import { describe, expect, it } from "vitest";
import { render, screen } from "@testing-library/react";
import "@testing-library/jest-dom/vitest";
import { App } from "./App";

describe("Anything Web App", () => {
  it("renders browser sandbox notice, pairing room QR, and send/receive panels", () => {
    render(<App />);
    expect(screen.getByText("Anything Web")).toBeInTheDocument();
    expect(screen.getByText(/Browser Sandbox Notice/i)).toBeInTheDocument();
    expect(screen.getByText("1. Pairing Session")).toBeInTheDocument();
    expect(screen.getByText("2. Send Files or Folders")).toBeInTheDocument();
    expect(screen.getByText("3. Receive Files & Progress")).toBeInTheDocument();
  });
});
