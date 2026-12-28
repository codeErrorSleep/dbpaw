import { useLayoutEffect, type RefObject } from "react";

export function useDraftFocus(
  container: RefObject<HTMLDivElement | null>,
  id: string | null,
  setPending: (id: string | null) => void,
  virtualizer: { scrollToIndex: (index: number) => void },
  lastIndex: number,
) {
  useLayoutEffect(() => {
    const root = container.current;
    if (!root || !id || lastIndex < 0) return;
    const selector = `input[data-draft-id="${id}"][data-draft-col-index="0"]`;
    // The virtual row may mount only after scrolling. Focus exactly once,
    // before typing can schedule another render or move to the next column.
    const focus = () => {
      const input = root.querySelector<HTMLInputElement>(selector);
      if (!input) return false;
      if (!root.querySelector(`input[data-draft-id="${id}"]:focus`)) {
        input.focus();
      }
      setPending(null);
      return true;
    };
    if (focus()) return;
    const observer = new MutationObserver(() => {
      if (focus()) observer.disconnect();
    });
    observer.observe(root, { childList: true, subtree: true });
    virtualizer.scrollToIndex(lastIndex);
    return () => observer.disconnect();
  }, [container, id, setPending, virtualizer, lastIndex]);
}
