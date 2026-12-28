// What a chat image shows (MEDIA-002 placeholder, MEDIA-005 lightbox). In the
// Electron app this logic is written inline in ChatImage / ImageLightbox in
// src/renderer/src/components/ChatMedia.tsx (not exported, and the file
// imports React), so it is transcribed here expression by expression — keep
// the two in step. The Rust port (app-rs/crates/core/src/media.rs
// `image_view`, `lightbox_step`) runs the same cases from
// docs/rewrite/fixtures/chat-media.json.

// ChatImage, given the classified src. `hasWs`: a workspace is open for a
// file's root (fileWsId found one); `failed` / `failReason`: the <img> errored
// and what the media protocol answered (null when it said nothing).
export function chatImageView(src, alt, title, resolved, hasWs, failed, failReason) {
  const abs = resolved.kind === 'file' ? resolved.abs : undefined;
  const url = resolved.kind === 'file' ? (hasWs ? 'studio-media://…' : null) : resolved.kind === 'blocked' ? null : resolved.url;
  const shownSrc = resolved.kind === 'data' ? '' : (abs ?? src ?? '');
  const caption = alt || title || shownSrc || 'Image';
  let placeholder = null;
  if (!url || failed) {
    const why =
      resolved.kind === 'blocked' ? resolved.reason
      : !url ? 'No project folder is open'
      : `Couldn't load the image${failReason ? ` (${failReason})` : ''}`;
    placeholder = {
      alt: alt ? alt : null,
      text: `${why}${shownSrc ? `: ${shownSrc}` : ''}`,
      tooltip: shownSrc || null,
    };
  }
  return { shownSrc, caption, placeholder };
}

// ImageLightbox `go`: (index + d + count) % count, used only with count > 1.
export function lightboxStep(index, count, forward) {
  return (index + (forward ? 1 : -1) + count) % count;
}
