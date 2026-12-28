import { type MouseEvent, type ReactNode, type SyntheticEvent, useState } from 'react'
import { Tag } from 'lucide-react'
import type { SessionMeta } from '../../../shared/acp'
import { tagColorVar, tagLabel, useTagsStore, type SessionTag } from '../tags-store'
import { useViewPrefsStore } from '../view-prefs-store'
import { ContextMenu, type MenuItem } from './ContextMenu'
import { ConfirmDialog } from './Dialogs'
import { TagsDialog } from './TagsDialog'
import { GENERIC_CHARACTER, characterLabel, useCharactersStore, type Character } from '../characters-store'
import { CharacterAvatar } from './CharacterAvatar'
import { CharactersDialog } from './CharactersDialog'
import { useAgentSettingsStore } from './AgentSettingsDialog'
import { useAgentTransferStore } from './AgentTransferDialog'

// Session actions shared by the board's cards and the title bar — the same
// menu the old sessions sidebar row had.

/** The Tag submenu. One tag at a time, so it reads as a radio group: picking
 *  another replaces the current one, and picking the current one clears it. */
export function tagMenuItems(
  tags: SessionTag[],
  tag: string | undefined,
  onSetTag: (tagId: string | null) => void,
  onManageTags: () => void
): MenuItem[] {
  return [
    ...tags.map((t) => {
      const Icon = t.icon ?? Tag
      return {
        label: tagLabel(t),
        checked: tag === t.id,
        icon: <Icon size={13} strokeWidth={2.25} style={{ color: tagColorVar(t.color) }} />,
        run: () => onSetTag(tag === t.id ? null : t.id)
      }
    }),
    { separator: true as const },
    { label: 'No tag', checked: !tag, run: () => onSetTag(null) },
    { label: 'Manage tags…', run: onManageTags }
  ]
}

/** The Character submenu: the user's characters as a radio group, the generic
 *  fallback, and shortcuts to create or manage characters. */
export function characterMenuItems(
  characters: Character[],
  current: string | undefined,
  onAssign: (characterId: string | null) => void,
  onNew: () => void,
  onManage: () => void
): MenuItem[] {
  return [
    ...characters.map((c) => ({
      label: `${characterLabel(c)}${c.role.trim() ? ` · ${c.role.trim()}` : ''}`,
      checked: current === c.id,
      icon: <CharacterAvatar character={c} size={16} title="" />,
      run: () => onAssign(c.id)
    })),
    ...(characters.length ? [{ separator: true as const }] : []),
    {
      label: 'Generic',
      checked: !current,
      icon: <CharacterAvatar character={GENERIC_CHARACTER} size={16} title="" />,
      run: () => onAssign(null)
    },
    { separator: true as const },
    { label: 'New character…', run: onNew },
    { label: 'Manage characters…', run: onManage }
  ]
}

const menuAt = (e: MouseEvent, below: boolean): { x: number; y: number } => {
  e.preventDefault()
  e.stopPropagation()
  if (!below) return { x: e.clientX, y: e.clientY }
  const r = (e.currentTarget as HTMLElement).getBoundingClientRect()
  return { x: r.left, y: r.bottom + 2 }
}

/** A session's right-click menu: pin, read/unread, tag, rename, regenerate
 *  title, restart, delete. Rename is inline, so the caller renders the editor
 *  while `editing` is set and reports back through `commitRename`. */
export function useSessionMenu(s: SessionMeta, onDelete: () => void) {
  const pinned = useViewPrefsStore((st) => !!st.pinnedSessions[s.id])
  const unread = useViewPrefsStore((st) => !!st.unreadSessions[s.id])
  const tag = useViewPrefsStore((st) => st.sessionTag[s.id])
  const togglePin = useViewPrefsStore((st) => st.togglePin)
  const toggleUnread = useViewPrefsStore((st) => st.toggleUnread)
  const setSessionTag = useViewPrefsStore((st) => st.setSessionTag)
  const tags = useTagsStore((st) => st.tags)
  const characters = useCharactersStore((st) => st.characters)
  const characterId = useCharactersStore((st) => st.assignments[s.id])
  const [menu, setMenu] = useState<{ x: number; y: number } | null>(null)
  const [confirming, setConfirming] = useState(false)
  const [tagsOpen, setTagsOpen] = useState(false)
  /** Open characters dialog, and which character it starts on. */
  const [charactersOpen, setCharactersOpen] = useState<{ id?: string } | null>(null)
  const [editing, setEditing] = useState(false)
  const [busy, setBusy] = useState<'restarting' | 'generating title' | null>(null)

  const run = async (label: 'restarting' | 'generating title', fn: () => Promise<unknown>) => {
    setBusy(label)
    try {
      await fn()
    } finally {
      setBusy(null)
    }
  }

  const commitRename = (value: string) => {
    const name = value.trim()
    setEditing(false)
    if (name && name !== s.name) void window.studio.acp.rename(s.id, name)
  }

  const items: MenuItem[] = [
    { label: pinned ? 'Unpin' : 'Pin', run: () => togglePin(s.id) },
    { label: unread ? 'Mark as read' : 'Mark as unread', run: () => toggleUnread(s.id) },
    { label: 'Tag', submenu: tagMenuItems(tags, tag, (t) => setSessionTag(s.id, t), () => setTagsOpen(true)) },
    {
      label: 'Character',
      submenu: characterMenuItems(
        characters,
        characterId,
        (id) => useCharactersStore.getState().assign(s.id, id),
        () => {
          const store = useCharactersStore.getState()
          const id = store.addCharacter()
          store.assign(s.id, id)
          setCharactersOpen({ id })
        },
        () => setCharactersOpen({ id: characterId })
      )
    },
    ...(s.agentId
      ? [{ label: 'Agent settings…', run: () => useAgentSettingsStore.getState().open(s.agentId!, s.host ?? null) }]
      : []),
    // On the agent's front chat (not its tasks), so it isn't mistaken for Delete Session.
    ...(s.agentId && !s.agentTask
      ? [
          { label: 'Export agent…', run: () => useAgentTransferStore.getState().openExport(s.agentId!, s.host ?? null) },
          { label: 'Copy agent to host…', run: () => useAgentTransferStore.getState().openCopy(s.agentId!, s.host ?? null) },
          { label: 'Delete agent…', run: () => useAgentSettingsStore.getState().askDelete(s.agentId!, s.host ?? null) }
        ]
      : []),
    { separator: true },
    { label: 'Rename', run: () => setEditing(true) },
    {
      label: 'Regenerate title',
      enabled: !busy,
      run: () => void run('generating title', () => window.studio.acp.regenerateTitle(s.id))
    },
    // Re-spawns the adapter so it re-reads host-side config (e.g. new MCP
    // servers); the conversation reloads, but an in-flight turn is dropped.
    { label: 'Restart session', enabled: !busy, run: () => void run('restarting', () => window.studio.acp.restart(s.id)) },
    // The controller gets the agent-studio MCP tools to see and drive other
    // sessions. One at a time, local sessions only; switching restarts the
    // sessions involved (conversations reload) so their tools change.
    ...(s.host
      ? []
      : [
          {
            label: s.controller ? 'Remove Controller Role' : 'Make Controller Session',
            enabled: !busy,
            run: () => void run('restarting', () => window.studio.acp.setController(s.controller ? null : s.id))
          }
        ]),
    { separator: true },
    { label: 'Delete Session', run: () => setConfirming(true) }
  ]

  // The menu is portaled and the dialogs render in place, but React events
  // still bubble up the component tree — into the board card's onClick/Enter,
  // which would open the session. Fence them off; display:contents keeps the
  // wrapper out of the host's layout.
  const stop = (e: SyntheticEvent) => e.stopPropagation()
  const node: ReactNode = (
    <div style={{ display: 'contents' }} onClick={stop} onKeyDown={stop} onContextMenu={stop}>
      {menu && <ContextMenu x={menu.x} y={menu.y} items={items} onClose={() => setMenu(null)} />}
      {confirming && (
        <ConfirmDialog
          message="Delete this session?"
          detail={`This permanently ends the agent for “${s.name}”.`}
          confirmLabel="Delete"
          danger
          onConfirm={() => {
            setConfirming(false)
            onDelete()
          }}
          onCancel={() => setConfirming(false)}
        />
      )}
      {tagsOpen && <TagsDialog onClose={() => setTagsOpen(false)} />}
      {charactersOpen && <CharactersDialog initialId={charactersOpen.id} onClose={() => setCharactersOpen(null)} />}
    </div>
  )

  return {
    /** Open the menu at the cursor, or `below` the clicked element (a "…" button). */
    open: (e: MouseEvent, below = false) => setMenu(menuAt(e, below)),
    editing,
    cancelRename: () => setEditing(false),
    commitRename,
    busy,
    node
  }
}

/** A button that drops down the Tag menu for one session. */
export function TagButton({ sid, className, size = 14 }: { sid: string; className?: string; size?: number }) {
  const tag = useViewPrefsStore((st) => st.sessionTag[sid])
  const setSessionTag = useViewPrefsStore((st) => st.setSessionTag)
  const tags = useTagsStore((st) => st.tags)
  const resolved = tags.find((t) => t.id === tag)
  const [menu, setMenu] = useState<{ x: number; y: number } | null>(null)
  const [tagsOpen, setTagsOpen] = useState(false)
  const Icon = resolved?.icon ?? Tag
  return (
    <>
      <button
        className={className}
        title={resolved ? `Tag: ${tagLabel(resolved)}` : 'Tag this session'}
        onClick={(e) => setMenu(menuAt(e, true))}
      >
        <Icon size={size} strokeWidth={2} style={resolved ? { color: tagColorVar(resolved.color) } : undefined} />
      </button>
      {menu && (
        <ContextMenu
          x={menu.x}
          y={menu.y}
          items={tagMenuItems(tags, tag, (t) => setSessionTag(sid, t), () => setTagsOpen(true))}
          onClose={() => setMenu(null)}
        />
      )}
      {tagsOpen && <TagsDialog onClose={() => setTagsOpen(false)} />}
    </>
  )
}
