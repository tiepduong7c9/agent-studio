import type { MouseEvent, ReactNode } from 'react'

/** A full-width strip under the title bar: red for errors, orange for things
 *  waiting on you. Several stack in render order. */
export function Banner({
  tone,
  children,
  onClick,
  onDismiss,
  dismissTitle = 'Dismiss',
  title
}: {
  tone: 'error' | 'warning'
  children: ReactNode
  /** Makes the whole strip clickable. */
  onClick?: () => void
  onDismiss?: () => void
  dismissTitle?: string
  title?: string
}) {
  return (
    <div
      className={`banner banner-${tone} ${onClick ? 'clickable' : ''}`}
      role={tone === 'error' ? 'alert' : 'status'}
      title={title}
      onClick={onClick}
    >
      {children}
      {onDismiss && (
        <button
          className="banner-dismiss codicon codicon-close"
          title={dismissTitle}
          aria-label={dismissTitle}
          onClick={(e: MouseEvent) => {
            e.stopPropagation()
            onDismiss()
          }}
        />
      )}
    </div>
  )
}
