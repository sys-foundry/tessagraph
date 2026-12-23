//! Pont minimal des widgets feuilles (TipTap / RevoGrid) — AUCUNE logique
//! métier ni appel API ici : le bridge monte les widgets, lit leurs
//! événements dans une file `window.__almq` (consommée par un poller Rust)
//! et reçoit les valeurs à afficher par `setTiptap` / `setGrid`.
(function () {
  if (window.__alm) return;
  const W = { ti: {}, grids: {} };
  // L'objet est poussé DIRECTEMENT (pas de stringification) : le poller
  // Rust stringify la file entière puis la parse — un seul encodage, sinon
  // le Rust reçoit des chaînes JSON au lieu d'objets et ignore tout.
  function emit(obj) {
    (window.__almq = window.__almq || []).push(obj);
  }
  // Nettoyage du HTML collé depuis Excel / Word : styles inline, classes,
  // scripts et attributs parasites supprimés — TipTap + Markdown
  // sérialisent ensuite le tableau en GFM propre (`| Col1 | Col2 |`).
  function cleanHtml(html) {
    const tpl = document.createElement('template');
    tpl.innerHTML = html;
    tpl.content.querySelectorAll('style, script, meta, link').forEach((n) => n.remove());
    tpl.content.querySelectorAll('*').forEach((el) => {
      el.removeAttribute('style');
      el.removeAttribute('class');
      [...el.attributes]
        .filter((a) => a.name.startsWith('o') || a.name.startsWith('data-'))
        .forEach((a) => el.removeAttribute(a.name));
    });
    return tpl.innerHTML;
  }
  W.initTiptap = function (hostId, md, itemKey, pane) {
    const existing = W.ti[hostId];
    if (existing) {
      const alive = existing.view && existing.view.dom && existing.view.dom.isConnected;
      if (alive) return;
      try { existing.destroy(); } catch (e) { /* déjà détruit */ }
      delete W.ti[hostId];
    }
    const host = document.getElementById(hostId);
    if (!host || !window.Tiptap) return;
    const T = window.Tiptap;
    const ed = new T.core.Editor({
      element: host,
      content: md || '',
      extensions: [
        T.StarterKit,
        T.Markdown,
        T.Table.configure({ resizable: true }),
        T.TableRow,
        T.TableHeader,
        T.TableCell,
      ],
      editorProps: { transformPastedHTML: cleanHtml },
    });
    W.ti[hostId] = ed;
    ed.on('update', () => {
      // `@tiptap/markdown` 3.x expose editor.getMarkdown() sur l'éditeur
      // (l'ancien storage.markdown.getMarkdown() du paquet communautaire
      // n'existe plus — il renvoyait '' et vidait le corps).
      const md = ed.getMarkdown ? String(ed.getMarkdown()) : '';
      emit({ cb: 'tiptap', id: itemKey, md: md, pane: pane || 'primary' });
    });
  };
  W.setTiptap = function (hostId, md) {
    const ed = W.ti[hostId];
    if (!ed) return;
    const cur = ed.getMarkdown ? String(ed.getMarkdown()) : '';
    if (cur === md) return;
    try {
      ed.commands.setContent(md || '', { emitUpdate: false });
    } catch (e) {
      try { ed.commands.setContent(md || ''); } catch (e2) { /* no-op */ }
    }
  };
  // Mise en forme TipTap pilotée par la sous-barre RSX (v1.83.0) — pur
  // passage de commande d'édition TipTap, aucune logique métier.
  W.fmt = function (hostId, action) {
    const ed = W.ti[hostId];
    if (!ed) return 'noeditor';
    const c = ed.commands;
    if (action === 'bold') c.toggleBold();
    else if (action === 'italic') c.toggleItalic();
    else if (action === 'h2') c.toggleHeading({ level: 2 });
    else if (action === 'list') c.toggleBulletList();
    else if (action === 'table') c.insertTable({ rows: 3, cols: 3, withHeaderRow: true });
    else return 'unknown';
    return 'ok';
  };
  // Grilles MULTI-INSTANCES (Split View) : une grille par panneau, ID DOM
  // distinct — aucun conflit d'instance.
  W.initGrid = function (gridId, cols, rows) {
    const existing = W.grids[gridId];
    if (existing && existing.isConnected) {
      existing.columns = cols;
      existing.source = rows;
      return;
    }
    const host = document.getElementById(gridId);
    if (!host || !window.customElements.get('revo-grid')) return;
    const g = document.createElement('revo-grid');
    host.innerHTML = '';
    host.appendChild(g);
    W.grids[gridId] = g;
    const pane = gridId.indexOf('secondary') >= 0 ? 'secondary' : 'primary';
    const rowFromDetail = (d) => {
      if (d == null) return 0;
      if (d.rowId != null) return d.rowId;
      if (d.row != null) return d.row;
      return 0;
    };
    const emitEdit = (name) => (ev) => {
      const d = ev.detail || {};
      const list = Array.isArray(d.data) ? d.data : [d];
      for (const it of list) {
        emit({
          cb: 'grid',
          pane,
          ev: name,
          row: rowFromDetail(it),
          col: it.prop != null ? it.prop : it.col != null ? it.col : 0,
          val: String(it.val != null ? it.val : it.value != null ? it.value : ''),
        });
      }
    };
    g.addEventListener('afteredit', emitEdit('afteredit'));
    g.addEventListener('afterautofill', emitEdit('afterautofill'));
    // Sélection d'une ligne → objet sélectionné du panneau (liens
    // inter-panneaux). Les grilles émettent des détails variables selon
    // la version : parser tolerant, sélection vide ignorée.
    const emitSel = (ev) => {
      const d = ev.detail || {};
      if (d.rows && typeof d.rows === 'object') {
        const keys = Object.keys(d.rows);
        if (keys.length === 0) return;
        emit({ cb: 'gridsel', pane, row: rowFromDetail({ rowId: keys[0] }) });
        return;
      }
      emit({ cb: 'gridsel', pane, row: rowFromDetail(d) });
    };
    g.addEventListener('selectionChanged', emitSel);
    g.addEventListener('rowclick', emitSel);
    // Attendre l'upgrade stencil (asynchrone) avant d'assigner les
    // propriétés : une assignation avant upgrade est écrasée par le
    // prototype et la grille reste vide.
    customElements.whenDefined('revo-grid').then(() => {
      g.columns = cols;
      g.source = rows;
    });
  };
  W.setGrid = function (gridId, rows) {
    const g = W.grids[gridId];
    if (!g) return;
    g.source = rows;
  };
  window.__alm = W;
})();
