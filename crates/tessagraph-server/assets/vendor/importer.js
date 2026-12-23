// Tessagraph v0.1.1 — import Excel côté UI : file picker → POST
// `/api/import/xlsx?name=…` puis rechargement de la page (le serveur
// réingère le CSV dans tables/ et recharge ses caches avant de répondre).
// Fonction JS de la même nature que `bridge.js` (fonctionnalité, pas du
// build) — le chargement WASM, lui, est 100 % généré (build-web.sh).
// Exposé à la preuve headless : `window.__tgx_import_xlsx(bytes, name)`.
(function () {
  'use strict';

  function fail(status, body) {
    let msg = 'HTTP ' + status;
    try {
      const data = JSON.parse(body);
      if (data && data.message) msg = data.message;
    } catch (e) {
      // corps non JSON : le statut suffit
    }
    window.alert('Import impossible : ' + msg);
    throw new Error(msg);
  }

  async function send(bytes, name) {
    const resp = await fetch(
      '/api/import/xlsx?name=' + encodeURIComponent(name),
      {
        method: 'POST',
        headers: { 'Content-Type': 'application/octet-stream' },
        body: bytes,
      }
    );
    if (!resp.ok) fail(resp.status, await resp.text());
    const data = await resp.json();
    window.location.reload();
    return data;
  }

  window.__tgx_import_xlsx = send;

  window.__tgx_import_pick = function () {
    const input = document.createElement('input');
    input.type = 'file';
    input.accept = '.xlsx';
    input.onchange = function () {
      const file = input.files && input.files[0];
      if (!file) return;
      // Nom dérivé du fichier, déjà contraint à [A-Za-z0-9_-] (le serveur
      // revalide de toute façon — anti-traversal strict).
      const stem =
        file.name.replace(/\.xlsx$/i, '').replace(/[^A-Za-z0-9_-]/g, '_') ||
        'import';
      file.arrayBuffer().then(function (buf) {
        return send(buf, stem);
      });
    };
    input.click();
  };
})();
