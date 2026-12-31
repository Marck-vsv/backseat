import type { ReactNode } from "react";

const ICONS = {
  screen: (
    <>
      <rect x="3" y="4" width="18" height="12" rx="2" />
      <path d="M12 16 V20 M8 20 H16" />
    </>
  ),
  sound: <path d="M4 9 H8 L13 5 V19 L8 15 H4 Z M16.5 9 Q18.5 12 16.5 15 M19 6.5 Q22.5 12 19 17.5" />,
  link: (
    <path d="M10 14 L14 10 M8.5 11.5 L6 14 A3.6 3.6 0 0 0 11 19 L13.5 16.5 M15.5 12.5 L18 10 A3.6 3.6 0 0 0 13 5 L10.5 7.5" />
  ),
  controller: (
    <path d="M7 8 H17 A5 5 0 0 1 21 17 Q19 18 17 15 H7 Q5 18 3 17 A5 5 0 0 1 7 8 Z M8 10 V13 M6.5 11.5 H9.5 M16 11.5 H16.1" />
  ),
  lock: (
    <>
      <rect x="5" y="11" width="14" height="10" rx="2" />
      <path d="M8 11 V7 A4 4 0 0 1 16 7 V11" />
    </>
  ),
  pause: <path d="M9 6 V18 M15 6 V18" />,
  arrow: <path d="M5 12 H19 M13 6 L19 12 L13 18" />,
  code: <path d="M8 7 L3 12 L8 17 M16 7 L21 12 L16 17 M13.5 5 L10.5 19" />,
  info: (
    <>
      <circle cx="12" cy="12" r="9" />
      <path d="M12 11 V16 M12 8 V8.1" />
    </>
  ),
  left: <path d="M15 5 L8 12 L15 19" />,
  right: <path d="M9 5 L16 12 L9 19" />,
};

export type IconName = keyof typeof ICONS;

interface IconProps {
  name: IconName;
  size: number;
  width?: number;
}

export const Icon = ({ name, size, width = 1.8 }: IconProps) => (
  <svg
    className="icon"
    width={size}
    height={size}
    viewBox="0 0 24 24"
    fill="none"
    stroke="currentColor"
    strokeWidth={width}
    strokeLinecap="round"
    strokeLinejoin="round"
    aria-hidden="true"
  >
    {ICONS[name]}
  </svg>
);

/** Sits on the line of the text beside it, instead of in its middle. */
export const LineIcon = (props: IconProps) => (
  <span>
    <Icon {...props} />
  </span>
);

export const WindowsLogo = () => (
  <svg className="icon" width="20" height="20" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
    <path d="M3 5.2 L10.8 4.1 V11.4 H3 Z M12.2 3.9 L21 2.6 V11.4 H12.2 Z M3 12.6 H10.8 V19.9 L3 18.8 Z M12.2 12.6 H21 V21.4 L12.2 20.1 Z" />
  </svg>
);

export const PEOPLE = {
  you: { color: "#8A5A1C", text: "#7D5016" },
  ana: { name: "Ana", color: "#A4506C", text: "#8E3F5B" },
  teo: { name: "Téo", color: "#36739B", text: "#2C648A" },
  lia: { name: "Lia", color: "#86672F", text: "#73571F" },
  rui: { name: "Rui", color: "#5C6788", text: "#5C6788" },
};

interface AvatarProps {
  name: string;
  color: string;
  size: "small" | "list" | "medium" | "large";
}

export const Avatar = ({ name, color, size }: AvatarProps) => (
  <span className="avatar" data-size={size} style={{ background: color }} aria-hidden="true">
    {name[0]}
  </span>
);

interface BalloonProps {
  size: "code" | "medium" | "large";
  label: string;
  color: string;
  className?: string;
  children: ReactNode;
}

export const Balloon = ({ size, label, color, className = "", children }: BalloonProps) => (
  <div className={`balloon ${className}`} data-size={size}>
    <span className="balloon-tail" aria-hidden="true" />
    <div className="balloon-label" style={{ color }}>
      {label}
    </div>
    <div className="balloon-text">{children}</div>
  </div>
);
