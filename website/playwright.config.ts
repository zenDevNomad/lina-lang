import { defineConfig } from "@playwright/test";

export default defineConfig({
  testDir: "./tests",
  fullyParallel: true,
  workers: 3,
  timeout: 40_000,
  expect: { timeout: 8_000 },
  reporter: "line",
  projects: [
    // The phone version of the home page needs an H.264-capable browser.
    { name: "chrome", use: { browserName: "chromium", channel: "chrome" } },
    { name: "firefox", use: { browserName: "firefox" } },
    { name: "webkit", use: { browserName: "webkit" } },
  ],
  use: {
    viewport: { width: 1360, height: 855 },
    reducedMotion: "reduce",
    trace: "retain-on-failure",
  },
});
