import { defineConfig } from "vite";
import vue from "@vitejs/plugin-vue";
import tailwindcss from "@tailwindcss/vite";

// Sortie DIRECTE dans les assets embarqués par le binaire Rust
// (crates/tessagraph-server/assets/web) — scripts/build-web.sh orchestre
// le tout, aucune copie manuelle. Tout est bundlé localement (aucun CDN) :
// le front est prêt pour une CSP `default-src 'self'`.
export default defineConfig({
  plugins: [
    vue({
      template: {
        compilerOptions: {
          // `revo-grid` est un web component Stencil (RevoGrid), pas un
          // composant Vue — compiler sans essayer de le résoudre.
          isCustomElement: (tag) => tag === "revo-grid",
        },
      },
    }),
    tailwindcss(),
  ],
  base: "/",
  build: {
    // Chemin relatif au répertoire `web/` — pas d'API Node ici.
    outDir: "../crates/tessagraph-server/assets/web",
    emptyOutDir: true,
    assetsDir: "assets",
    sourcemap: false,
  },
  server: {
    proxy: {
      // Développement : /api proxifié vers le serveur Rust local.
      "/api": "http://127.0.0.1:8123",
    },
  },
});
