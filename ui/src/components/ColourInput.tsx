import { useEffect, useRef, useState } from 'react';

interface ColourInputProps {
  id?: string;
  'aria-label'?: string;
  value: string;
  /** Called once per choice: when the picker is closed (the native `change` event), not while it is dragged. */
  onCommit: (value: string) => void;
}

/**
 * A colour picker that fires `input` events continuously while it is dragged. Those only update
 * the swatch; the command runs on the native `change` event, which comes when the choice is made.
 */
export function ColourInput({ id, 'aria-label': label, value, onCommit }: ColourInputProps) {
  const ref = useRef<HTMLInputElement>(null);
  const [draft, setDraft] = useState(value);
  const commit = useRef(onCommit);
  useEffect(() => {
    commit.current = onCommit;
  });
  const committed = useRef(value);
  // A new value from outside (the card was read again) replaces the swatch.
  const [seen, setSeen] = useState(value);
  if (seen !== value) {
    setSeen(value);
    setDraft(value);
  }
  useEffect(() => {
    committed.current = value;
  }, [value]);

  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    const onChange = () => {
      if (el.value !== committed.current) {
        committed.current = el.value;
        commit.current(el.value);
      }
    };
    el.addEventListener('change', onChange);
    return () => el.removeEventListener('change', onChange);
  }, []);

  return (
    <input
      ref={ref}
      id={id}
      type="color"
      aria-label={label}
      value={draft}
      onChange={(e) => setDraft(e.target.value)}
    />
  );
}
