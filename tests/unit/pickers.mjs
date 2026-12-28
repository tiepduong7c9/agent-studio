// The composer toolbar's mode / model / effort pickers (MODEL-001…MODEL-005).
// In the Electron app this is inline in src/renderer/src/components/AcpThread.tsx
// (`isLegacyModel`, `ModelMenu`, `ModeMenu`, `EffortMenu` and the
// `acp-input-row` JSX), transcribed here expression by expression — keep the two
// in step. The state the toolbar reads (acp_mode / acp_model / acp_effort
// events, setModeLocal …) is the real acp/store.ts, driven in subjects.mjs. The
// Rust port (app-rs/crates/core/src/models.rs) runs the same fixture:
// docs/rewrite/fixtures/pickers.json.

import { modelLabel } from '../../src/renderer/src/acp/buildThread.ts';

// AcpThread.tsx isLegacyModel: a version-pinned family id, not a rolling alias.
export const isLegacyModel = (id) => /^claude-(opus|sonnet|haiku)-\d/i.test(id) && !/\[1m\]$/i.test(id);

// ModelMenu: the current lineup first; legacy ids under "More models", which
// starts open when the current model is one of them.
export function modelMenu(modelState) {
  const primary = modelState.availableModels.filter((m) => !isLegacyModel(m.id));
  const legacy = modelState.availableModels.filter((m) => isLegacyModel(m.id));
  const currentIsLegacy = legacy.some((m) => m.id === modelState.currentModelId);
  return { primary: primary.map((m) => m.id), legacy: legacy.map((m) => m.id), startOpen: currentIsLegacy };
}

const items = (list, current) =>
  list.map((m) => ({ id: m.id, name: m.name, description: m.description || null, checked: m.id === current }));

// The acp-input-row JSX: which pickers show, their labels and rows.
export function toolbar({ modeState = null, modelState = null, effortState = null, model = null }) {
  const label = modelLabel(model); // `const model = modelLabel(thread?.model)`
  return {
    // `!modeState && !modelState && !model` → dimmed "Mode" / "Model" placeholders.
    placeholders: !modeState && !modelState && !label,
    mode: modeState
      ? {
          label: modeState.availableModes.find((m) => m.id === modeState.currentModeId)?.name ?? modeState.currentModeId,
          title: 'Permission mode',
          items: items(modeState.availableModes, modeState.currentModeId),
        }
      : null,
    model:
      modelState && modelState.availableModels.length > 0
        ? {
            kind: 'menu',
            label: modelState.availableModels.find((m) => m.id === modelState.currentModelId)?.name ?? label ?? 'Model',
            title: 'Model',
            items: items(modelState.availableModels, modelState.currentModelId),
            ...modelMenu(modelState),
          }
        : label
          ? { kind: 'pill', label }
          : null,
    effort:
      effortState && effortState.availableEfforts.length > 0
        ? {
            label: effortState.availableEfforts.find((e) => e.id === effortState.currentEffortId)?.name ?? 'Effort',
            title: 'Thinking effort',
            items: items(effortState.availableEfforts, effortState.currentEffortId),
          }
        : null,
  };
}
