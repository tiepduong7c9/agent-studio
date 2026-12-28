// Reading bookmarks (CHAT-020). The store is the real acp/bookmarks-store.ts
// (driven in subjects.mjs); the rest is inline in
// src/renderer/src/components/AcpThread.tsx (`bookmarkLabel`, the `bookmarks`
// memo, `readingSpot`, `jumpToPrevious`), transcribed here — keep the two in
// step. The Rust port (app-rs/crates/core/src/bookmarks.rs) runs the same
// fixture: docs/rewrite/fixtures/bookmarks.json.

// AcpThread.tsx bookmarkLabel: the start of the message, or what the row is.
export function bookmarkLabel(item) {
  const clip = (t) => {
    const one = t.replace(/[#>*_`~]+/g, '').replace(/\s+/g, ' ').trim();
    return one.length > 70 ? `${one.slice(0, 69)}…` : one;
  };
  switch (item.kind) {
    case 'user': return clip(item.text) || 'Your message';
    case 'assistant': return clip(item.text) || 'Claude';
    case 'thought': return 'Thinking';
    case 'tool': return clip(item.title) || 'Tool call';
    case 'plan': return 'Plan';
    case 'permission': return 'Permission request';
    case 'elicitation': return 'Question';
    case 'notice': return clip(item.text);
    case 'interrupted': return 'Interrupted';
    case 'error': return clip(item.message) || 'Error';
  }
}

// The `bookmarks` memo: only stored bookmarks that still point at the message
// they were made on (the item exists and its label still starts the same).
export function visibleBookmarks(stored, items) {
  const order = new Map(items.map((it, i) => [it.id, i]));
  return stored
    .filter((b) => {
      const i = order.get(b.itemId);
      if (i === undefined) return false;
      const label = bookmarkLabel(items[i]);
      return label === b.label || label.startsWith(b.label.replace(/…$/, ''));
    })
    .map((b) => b.itemId);
}

// readingSpot: the first row whose bottom is more than 24 px below the top of
// the viewport, and how far the viewport top is into it (rows are
// `{ id, top, bottom }` in viewport coordinates, in thread order).
export function readingSpot(rows, viewportTop) {
  for (const r of rows) {
    if (r.bottom > viewportTop + 24) return { itemId: r.id, offset: Math.max(0, Math.round(viewportTop - r.top)) };
  }
  return null;
}

// jumpToPrevious: the nearest bookmark above the reading position (4 px of
// slack inside the same item); past the first, wrap to the last.
export function previousBookmark(bookmarks, itemIds, spot) {
  const order = new Map(itemIds.map((id, i) => [id, i]));
  const at = spot ? (order.get(spot.itemId) ?? Infinity) : Infinity;
  const above = bookmarks.filter((b) => {
    const i = order.get(b.itemId);
    return i < at || (i === at && b.offset < spot.offset - 4);
  });
  const target = above[above.length - 1] ?? bookmarks[bookmarks.length - 1];
  return target ? target.itemId : null;
}
