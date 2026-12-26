/** Scroll to a Settings anchor without placing the card beneath its sticky navigation. */
export function scrollSettingsSection(link: HTMLAnchorElement, reduceMotion: boolean, moveFocus = false): void {
  const nav = link.closest("nav.settings-nav");
  const anchor = document.getElementById(link.hash.slice(1));
  if (!nav?.parentElement || !anchor || anchor.parentElement !== nav.parentElement) return;

  // The navigation wraps at narrower widths. Measure its real height on
  // each activation, rather than baking in the height of a single row.
  const height = nav.getBoundingClientRect().height;
  if (!Number.isFinite(height) || height <= 0) return;
  anchor.style.scrollMarginTop = `${Math.ceil(height) + 8}px`;
  // Keyboard and assistive-technology activation should continue from
  // the destination card, not from the next link in the sticky navigation.
  if (moveFocus) {
    const card = anchor.nextElementSibling;
    const heading = card?.matches("section") ? card.querySelector("h2") : null;
    if (heading) {
      heading.tabIndex = -1;
      heading.focus({ preventScroll: true });
    }
  }
  const reduced = moveFocus || reduceMotion || window.matchMedia?.("(prefers-reduced-motion: reduce)").matches;
  anchor.scrollIntoView({ behavior: reduced ? "auto" : "smooth", block: "start" });
}
