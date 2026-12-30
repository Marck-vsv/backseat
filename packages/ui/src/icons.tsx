import type { ReactNode } from "react";

const Icon = ({ children }: { children: ReactNode }) => (
  <svg viewBox="0 0 24 24" width="20" height="20" aria-hidden="true">
    {children}
  </svg>
);

export const SoundIcon = ({ off }: { off: boolean }) => (
  <Icon>
    <path className="solid" d="M4 9v6h4l5 4V5L8 9z" />
    <path d={off ? "m17 9.5 5 5m0-5-5 5" : "M16.5 8.5a5 5 0 0 1 0 7M19 6a8.5 8.5 0 0 1 0 12"} />
  </Icon>
);

export const ExpandIcon = () => (
  <Icon>
    <path d="M9 4H4v5m11-5h5v5M9 20H4v-5m11 5h5v-5" />
  </Icon>
);

export const StopIcon = () => (
  <Icon>
    <path d="M3 5h18v12H3zM8 21h8M9.5 8.5l5 5m0-5-5 5" />
  </Icon>
);
