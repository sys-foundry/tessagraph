import { defineConfig } from "vitest/config";

/** v0.1.9 — Vitest : UNIQUEMENT les unitaires front (src/__tests__) ; la
 * suite E2E Playwright (web/e2e/*.spec.ts) a son propre runner. */
export default defineConfig({
  test: {
    include: ["src/__tests__/**/*.test.ts"],
    environment: "node",
  },
});
