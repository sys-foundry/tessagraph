import { defineConfig } from "@playwright/test";

/** v0.1.9 — Tessagraph E2E suite: the `webServer` starts the versioned
 * `scripts/e2e-serve.sh` script (temporary copy of `examples/acme-aeb` +
 * `tessagraph` binary on a dedicated port) and waits for `/api/bootstrap`. */
export default defineConfig({
  testDir: "./e2e",
  testIgnore: /z-load\.spec\.ts/,
  timeout: 120_000,
  expect: { timeout: 15_000 },
  fullyParallel: false,
  workers: 1,
  retries: 0,
  reporter: [["list"]],
  use: {
    viewport: { width: 1366, height: 768 },
    baseURL: "http://127.0.0.1:8140",
  },
  webServer: {
    command: "bash ../scripts/e2e-serve.sh 8140",
    url: "http://127.0.0.1:8140/api/bootstrap",
    reuseExistingServer: process.env.TG_REUSE === "1",
    timeout: 240_000,
  },
});
