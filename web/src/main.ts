import { createApp } from "vue";
import App from "./App.vue";
import { startSession } from "./session";
import { boot } from "./store";
import "./style.css";

// RevoGrid: a Stencil web component — the loader registers `<revo-grid>`;
// depending on the version the registration is a side effect of the import
// or goes through `defineCustomElements` / `applyPolyfills` (called when
// present — no hard assumption on the exports).
import "@revolist/revogrid/loader";
import * as revoLoader from "@revolist/revogrid/loader";
const loaderApi = revoLoader as {
  defineCustomElements?: () => void;
  applyPolyfills?: () => Promise<void>;
};
// v0.1.5: unconditional call — in v4.35 `applyPolyfills` does not exist
// and the `.then` chaining short-circuited the element registration.
void loaderApi.applyPolyfills?.();
loaderApi.defineCustomElements?.();

// Read-only exposure for headless evidence (store state) —
// v0.1.15: `loadCompare` exposed too, to test the REAL path of the
// inline redline (the same code as the Baselines "Compare" click).
import { store, loadCompare } from "./store";
(window as unknown as { __tg: { store: typeof store; loadCompare: typeof loadCompare } }).__tg = { store, loadCompare };

// A server that does not answer about accounts is handled by `boot`, which says
// what is wrong.
void startSession()
  .catch(() => true)
  .then((open) => (open ? boot() : undefined))
  .finally(() => {
    createApp(App).mount("#app");
  });
