const shapes = {
  runBack: "M13 3 8 8l5 5zM7 3 2 8l5 5z",
  outBack: "M8 3 3 8h3v5h4V8h3z",
  back: "M11 3 5 8l6 5z",
  forward: "m5 3 6 5-6 5z",
  run: "m3 3 5 5-5 5zM9 3l5 5-5 5z",
  open: "m3 5 5 6 5-6z",
} as const;

export function Icon({ shape }: { shape: keyof typeof shapes }) {
  return (
    <svg width="14" height="14" viewBox="0 0 16 16" aria-hidden="true">
      <path d={shapes[shape]} fill="currentColor" />
    </svg>
  );
}

/** Marks every question about an earlier write. */
export function AskIcon() {
  return (
    <svg width="16" height="16" viewBox="0 0 16 16" aria-hidden="true">
      <path d="M13 12c0-4-3-6-8-6M8 2.5 4 6l4 3.5" fill="none" stroke="currentColor" strokeWidth="1.8" />
    </svg>
  );
}
