import { defineConfig } from "@playwright/test";

/** v0.1.9 — suite E2E Tessagraph : le `webServer` lance le script versionné
 * `scripts/e2e-serve.sh` (copie temporaire de `examples/acme-aeb` + binaire
 * `tessagraph` sur un port dédié) et attend `/api/bootstrap`. */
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
