import react from "@vitejs/plugin-react";
import { defineConfig } from "vitest/config";
import { engineBridge } from "./bridge.ts";

// `--mode browser` runs the interface in an ordinary browser against
// `codeatlas serve`, for development and end-to-end tests. The bridge exists
// only in that mode and is never part of the application.
export default defineConfig(({ mode }) => ({
  plugins: [react(), ...(mode === "browser" ? [engineBridge()] : [])],
  server: { host: "127.0.0.1", port: 5173, strictPort: true },
  preview: { host: "127.0.0.1", port: 4179, strictPort: true },
  build: {
    target: ["es2022", "safari16", "chrome110"],
    outDir: mode === "browser" ? "dist-browser" : "dist",
    // The files are read from disk, so one larger file costs nothing.
    chunkSizeWarningLimit: 700,
  },
  test: {
    environment: "jsdom",
    include: ["tests/**/*.test.{ts,tsx}"],
    setupFiles: ["tests/setup.ts"],
  },
}));
