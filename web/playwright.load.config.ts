import { defineConfig } from "@playwright/test";

/** v0.1.14 — épreuve de charge : corpus 20k, port dédié 8150, timeouts élargis
 * (l'index Tantivy et le rendu de 20 000 objets demandent plusieurs minutes). */
export default defineConfig({
  testDir: "./e2e",
  testMatch: /z-load\.spec\.ts/,
  timeout: 600_000,
  expect: { timeout: 30_000 },
  fullyParallel: false,
  workers: 1,
  retries: 0,
  reporter: [["list"]],
  use: {
    viewport: { width: 1366, height: 768 },
    baseURL: "http://127.0.0.1:8150",
  },
  webServer: {
    command: "bash ../scripts/load-serve.sh 8150",
    url: "http://127.0.0.1:8150/api/bootstrap",
    reuseExistingServer: false,
    timeout: 600_000,
  },
});
