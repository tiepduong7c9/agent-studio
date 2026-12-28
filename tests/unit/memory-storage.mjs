// An in-memory localStorage for stores that persist (zustand `persist`), so
// they can be driven under Node without "storage is unavailable" warnings.
// Import before the store modules.

if (!globalThis.localStorage) {
  const m = new Map();
  globalThis.localStorage = {
    getItem: (k) => (m.has(k) ? m.get(k) : null),
    setItem: (k, v) => m.set(k, String(v)),
    removeItem: (k) => m.delete(k),
    clear: () => m.clear(),
    key: (i) => [...m.keys()][i] ?? null,
    get length() { return m.size; },
  };
}
// zustand's persist reads `window.localStorage`; without a `window` it turns
// persistence off (no `store.persist`, no migrate). Only that one property.
if (!globalThis.window) globalThis.window = { localStorage: globalThis.localStorage };
