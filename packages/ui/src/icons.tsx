import type { ReactNode } from "react";

interface IconProps {
  size?: number;
  width?: number;
  color?: string;
  children: ReactNode;
}

function Icon({ size = 20, width = 2, color = "currentColor", children }: IconProps) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke={color}
      strokeWidth={width}
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
    >
      {children}
    </svg>
  );
}

export const SoundIcon = ({ off }: { off: boolean }) => (
  <Icon size={21}>
    <path d="M4 9 H8 L13 5 V19 L8 15 H4 Z" />
    <path d={off ? "M17 10 L21 14 M21 10 L17 14" : "M16.5 9 Q18.5 12 16.5 15 M19 6.5 Q22.5 12 19 17.5"} />
  </Icon>
);

/** Takes the window, or gives it back. */
export const SizeIcon = ({ enlarged }: { enlarged: boolean }) => (
  <Icon size={21}>
    <rect x="2.5" y="5" width="19" height="14" rx="2" />
    <path
      d={
        enlarged
          ? "M6 12 H10 M8 10 L10 12 L8 14 M18 12 H14 M16 10 L14 12 L16 14"
          : "M10 12 H6 M8 10 L6 12 L8 14 M14 12 H18 M16 10 L18 12 L16 14"
      }
    />
  </Icon>
);

/** One large picture over a row of small ones. */
export const FocusIcon = () => (
  <Icon size={21}>
    <rect x="3" y="4" width="18" height="10" rx="2" />
    <path d="M3.5 19 H7 M10.25 19 H13.75 M17 19 H20.5" />
  </Icon>
);

export const StreamsIcon = () => (
  <Icon size={21}>
    <rect x="3" y="8" width="14" height="11" rx="2" />
    <path d="M7 4.5 H19 A2 2 0 0 1 21 6.5 V15" />
  </Icon>
);

/** Takes the whole screen, or gives it back. */
export const FullScreenIcon = ({ full }: { full: boolean }) => (
  <Icon size={19}>
    <path
      d={
        full
          ? "M9 4 V9 H4 M15 4 V9 H20 M9 20 V15 H4 M15 20 V15 H20"
          : "M4 9 V4 H9 M20 9 V4 H15 M4 15 V20 H9 M20 15 V20 H15"
      }
    />
  </Icon>
);

export const StopIcon = ({ size = 19 }: { size?: number }) => (
  <Icon size={size}>
    <path d="M6 6 L18 18 M18 6 L6 18" />
  </Icon>
);

export const LeaveIcon = () => (
  <Icon>
    <path d="M10 4 H5 V20 H10 M10 12 H21 M17 8 L21 12 L17 16" />
  </Icon>
);

export const TransmitIcon = () => (
  <Icon>
    <rect x="3" y="4" width="18" height="13" rx="2" />
    <path d="M8 21 H16 M12 14 V8 M9 10.5 L12 7.5 L15 10.5" />
  </Icon>
);

export const InviteIcon = () => (
  <Icon>
    <circle cx="10" cy="8" r="4" />
    <path d="M3 20 Q3 14 10 14 Q13 14 15 15.5 M19 14 V20 M16 17 H22" />
  </Icon>
);

export const LinkIcon = () => (
  <Icon>
    <path d="M10 14 A4 4 0 0 0 15.7 14 L19 10.7 A4 4 0 0 0 13.3 5 L12 6.3 M14 10 A4 4 0 0 0 8.3 10 L5 13.3 A4 4 0 0 0 10.7 19 L12 17.7" />
  </Icon>
);

export const SettingsIcon = () => (
  <Icon size={21}>
    <path d="M4 7 H13 M19 7 H20 M4 17 H5 M11 17 H20" />
    <circle cx="16" cy="7" r="3" />
    <circle cx="8" cy="17" r="3" />
  </Icon>
);

export const KeyIcon = () => (
  <Icon size={30} color="var(--accent)">
    <circle cx="8" cy="15" r="4" />
    <path d="M11 12 L20 3 M16 7 L19 10" />
  </Icon>
);

export const LockIcon = () => (
  <Icon size={18} width={2.2}>
    <rect x="5" y="11" width="14" height="10" rx="2" />
    <path d="M8 11 V7 A4 4 0 0 1 16 7 V11" />
  </Icon>
);

export const Logo = ({ size = 26 }: { size?: number }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" aria-hidden="true">
    <path d="M5 2 H19 Q23 2 23 6 V14 Q23 18 19 18 H12 L6 23 V18 H5 Q1 18 1 14 V6 Q1 2 5 2 Z" fill="var(--action)" />
    <path d="M8.5 6.8 V13.2 M5.3 10 H11.7" stroke="var(--on-action)" strokeWidth="2.4" />
    <circle cx="15.6" cy="11.8" r="1.6" fill="var(--on-action)" />
    <circle cx="18.8" cy="8.2" r="1.6" fill="var(--on-action)" />
  </svg>
);
