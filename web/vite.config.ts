import { defineConfig } from "vite";
import vue from "@vitejs/plugin-vue";
import tailwindcss from "@tailwindcss/vite";

// Direct output into the assets embedded by the Rust binary
// (crates/tessagraph-server/assets/web) — scripts/build-web.sh orchestrates
// everything, no manual copy. Everything is bundled locally (no CDN):
// the front is ready for a `default-src 'self'` CSP.
export default defineConfig({
  plugins: [
    vue({
      template: {
        compilerOptions: {
          // `revo-grid` is a Stencil web component (RevoGrid), not a
          // Vue component — compile without trying to resolve it.
          isCustomElement: (tag) => tag === "revo-grid",
        },
      },
    }),
    tailwindcss(),
  ],
  base: "/",
  build: {
    // Path relative to the `web/` directory — no Node API here.
    outDir: "../crates/tessagraph-server/assets/web",
    emptyOutDir: true,
    assetsDir: "assets",
    sourcemap: false,
  },
  server: {
    proxy: {
      // Development: /api proxied to the local Rust server.
      "/api": "http://127.0.0.1:8123",
    },
  },
});
