import { defineConfig } from "@playwright/test";

// Runs the production bundle in Chromium, under the application's content
// security policy, with a real engine process for every page.
export default defineConfig({
  testDir: "e2e",
  fullyParallel: true,
  forbidOnly: !!process.env["CI"],
  reporter: process.env["CI"] ? [["list"], ["html", { open: "never" }]] : "list",
  use: { baseURL: "http://127.0.0.1:4179", viewport: { width: 1360, height: 860 }, trace: "retain-on-failure" },
  webServer: {
    command: "npx vite preview --mode browser --outDir dist-browser",
    url: "http://127.0.0.1:4179",
    reuseExistingServer: false,
  },
});
