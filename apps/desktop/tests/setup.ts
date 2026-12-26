import { cleanup } from "@testing-library/react";
import { afterEach, vi } from "vitest";

// jsdom has neither workers nor layout; the end-to-end tests cover the canvas.
vi.mock("../src/graph/GraphCanvas", () => import("./CanvasStub"));

Object.assign(HTMLDialogElement.prototype, {
  showModal(this: HTMLDialogElement) {
    this.open = true;
  },
  close(this: HTMLDialogElement) {
    this.open = false;
    this.dispatchEvent(new Event("close"));
  },
});

afterEach(() => {
  cleanup();
  localStorage.clear();
});
