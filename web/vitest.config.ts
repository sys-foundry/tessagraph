import { defineConfig } from "vitest/config";
import vue from "@vitejs/plugin-vue";

/** v0.1.9 — Vitest : UNIQUEMENT les unitaires front (src/__tests__) ; la
 * suite E2E Playwright (web/e2e/*.spec.ts) a son propre runner. */
export default defineConfig({
  plugins: [vue()],
  test: {
    include: ["src/__tests__/**/*.test.ts"],
    environment: "node",
    // Paths from the root of the repository, as SonarCloud reads them.
    coverage: { include: ["src/**/*.{ts,vue}"], reporter: [["lcovonly", { projectRoot: ".." }]] },
  },
});
