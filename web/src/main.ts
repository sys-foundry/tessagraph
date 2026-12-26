import { createApp } from "vue";
import App from "./App.vue";
import { boot } from "./store";
import "./style.css";

// RevoGrid : web component Stencil — le loader enregistre `<revo-grid>`;
// selon les versions l'enregistrement est un effet de bord de l'import ou
// passe par `defineCustomElements` / `applyPolyfills` (appelés s'ils
// existent — aucune hypothèse dure sur les exports).
import "@revolist/revogrid/loader";
import * as revoLoader from "@revolist/revogrid/loader";
const loaderApi = revoLoader as {
  defineCustomElements?: () => void;
  applyPolyfills?: () => Promise<void>;
};
// v0.1.5 : appel inconditionnel — en v4.35 `applyPolyfills` n'existe pas
// et le chaînage `.then` court-circuitait l'enregistrement des éléments.
void loaderApi.applyPolyfills?.();
loaderApi.defineCustomElements?.();

// Exposition lue seule pour les preuves headless (état du store) —
// v0.1.15 : `loadCompare` exposé aussi, pour tester la VRAIE voie du
// redline inline (le même code que le clic « Comparer » des Baselines).
import { store, loadCompare } from "./store";
(window as unknown as { __tg: { store: typeof store; loadCompare: typeof loadCompare } }).__tg = { store, loadCompare };

void boot().finally(() => {
  createApp(App).mount("#app");
});
