import type { ReactNode } from "react";

interface IconProps {
  className?: string;
}

function Svg({ className = "icon", children }: { className?: string; children: ReactNode }) {
  return (
    <svg className={className} viewBox="0 0 16 16" fill="none" stroke="currentColor"
      strokeWidth="1.65" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true" focusable="false">
      {children}
    </svg>
  );
}

export function SidebarIcon({ className }: IconProps) {
  return <Svg className={className}>
    <rect x="1.5" y="2" width="13" height="12" rx="2" />
    <path d="M6 2v12M3.5 5H4M3.5 8H4" />
  </Svg>;
}

export function PromptIcon({ className }: IconProps) {
  return <Svg className={className}>
    <rect x="1.5" y="2.5" width="13" height="11" rx="2" />
    <path d="m4.5 6 2 2-2 2m4 .1h3" />
  </Svg>;
}

export function BrandMark() {
  return (
    <svg className="brand-mark" viewBox="0 0 28 28" fill="none" aria-hidden="true" focusable="false">
      <rect width="28" height="28" rx="7" className="brand-bg" />
      <rect x="5" y="6" width="16" height="14" rx="2.5" className="brand-card" />
      <rect x="7" y="8.2" width="6" height="1.8" rx="0.9" className="brand-bar" />
      <rect x="7" y="11.5" width="4" height="6.5" rx="1" className="brand-lane" />
      <rect x="12.2" y="11.5" width="4" height="6.5" rx="1" className="brand-lane" />
      <circle cx="20.5" cy="19.5" r="5.5" className="brand-badge" />
      <path d="M18.1 19.6l1.6 1.6 3.2-3.4" className="brand-check" strokeWidth="1.9" strokeLinecap="round" strokeLinejoin="round" />
    </svg>
  );
}

export function InboxIcon({ className }: IconProps) {
  return <Svg className={className}>
    <path d="M1.5 9 4 3h8l2.5 6v3.5a1 1 0 0 1-1 1h-11a1 1 0 0 1-1-1Z" />
    <path d="M1.5 9H6a2 2 0 0 0 4 0h4.5" />
  </Svg>;
}

export function CardsIcon({ className }: IconProps) {
  return <Svg className={className}>
    <rect x="1.75" y="1.75" width="4.8" height="4.8" rx="1" />
    <rect x="9.45" y="1.75" width="4.8" height="4.8" rx="1" />
    <rect x="1.75" y="9.45" width="4.8" height="4.8" rx="1" />
    <rect x="9.45" y="9.45" width="4.8" height="4.8" rx="1" />
  </Svg>;
}

export function SelectTasksIcon({ className }: IconProps) {
  return <Svg className={className}>
    <rect x="1.75" y="1.75" width="12.5" height="12.5" rx="2" />
    <path d="m4.6 8 2.3 2.4 4.6-5" />
  </Svg>;
}

export function ListIcon({ className }: IconProps) {
  return <Svg className={className}>
    <path d="M2 3.5h.5M2 8h.5M2 12.5h.5M5.5 3.5H14M5.5 8H14M5.5 12.5H14" />
  </Svg>;
}

export function QuickTaskIcon({ className }: IconProps) {
  return <Svg className={className}><path d="M9.5 1.5 2.75 9H7l-.5 5.5L13.25 7H9z" /></Svg>;
}

export function SearchIcon({ className }: IconProps) {
  return (
    <Svg className={className}>
      <circle cx="7.2" cy="7.2" r="4.7" />
      <path d="M10.8 10.8L14 14" />
    </Svg>
  );
}

export function SettingsIcon({ className }: IconProps) {
  return (
    <Svg className={className}>
      <path d="M2.2 4.5h3.3M9.5 4.5h4.3M2.2 11.5h6.3M12.5 11.5h1.3" />
      <circle cx="7.5" cy="4.5" r="1.8" />
      <circle cx="10.5" cy="11.5" r="1.8" />
    </Svg>
  );
}

export function RefreshIcon({ className }: IconProps) {
  return (
    <Svg className={className}>
      <path d="M13.5 8a5.5 5.5 0 1 1-1.4-3.7" />
      <path d="M13.5 2.5v2.8h-2.8" />
    </Svg>
  );
}

export function ArchiveIcon({ className }: IconProps) {
  return (
    <Svg className={className}>
      <rect x="2" y="2.8" width="12" height="3" rx="0.8" />
      <path d="M3.2 5.8v6.8a1 1 0 0 0 1 1h7.6a1 1 0 0 0 1-1V5.8" />
      <path d="M6.5 9h3" />
    </Svg>
  );
}

export function DashboardIcon({ className }: IconProps) {
  return <Svg className={className}>
    <rect x="1.75" y="1.75" width="5" height="7" rx="1.1" />
    <rect x="9.25" y="1.75" width="5" height="4" rx="1.1" />
    <rect x="1.75" y="11.25" width="5" height="3" rx="1.1" />
    <rect x="9.25" y="8.25" width="5" height="6" rx="1.1" />
  </Svg>;
}

export function BoardIcon({ className }: IconProps) {
  return (
    <Svg className={className}>
      <rect x="2.2" y="2.5" width="11.6" height="11" rx="1.6" />
      <path d="M6 2.5v11M10 2.5v11" />
    </Svg>
  );
}

export function PlusIcon({ className }: IconProps) {
  return (
    <Svg className={className}>
      <path d="M8 3.2v9.6M3.2 8h9.6" />
    </Svg>
  );
}

export function CloseIcon({ className }: IconProps) {
  return (
    <Svg className={className}>
      <path d="M4 4l8 8M12 4l-8 8" />
    </Svg>
  );
}

export function ChevronDownIcon({ className }: IconProps) {
  return (
    <Svg className={className}>
      <path d="M4.2 6.2L8 10l3.8-3.8" />
    </Svg>
  );
}

export function CheckIcon({ className }: IconProps) {
  return (
    <Svg className={className}>
      <path d="M3.2 8.4l3.1 3.1 6.5-6.8" />
    </Svg>
  );
}

export function ClockIcon({ className }: IconProps) {
  return (
    <Svg className={className}>
      <circle cx="8" cy="8" r="5.5" />
      <path d="M8 5v3.2l2.1 1.4" />
    </Svg>
  );
}

export function CalendarIcon({ className }: IconProps) {
  return (
    <Svg className={className}>
      <rect x="2.5" y="3.5" width="11" height="10" rx="1.8" />
      <path d="M5.5 2v3M10.5 2v3M2.5 7h11" />
    </Svg>
  );
}

export function WeekIcon({ className }: IconProps) {
  return (
    <Svg className={className}>
      <rect x="2.5" y="3.5" width="11" height="10" rx="1.8" />
      <path d="M5.5 2v3M10.5 2v3M2.5 7h11M5 10h1m1.5 0h1m1.5 0h1" />
    </Svg>
  );
}

export function BugIcon({ className }: IconProps) {
  return (
    <Svg className={className}>
      <rect x="4.3" y="3.8" width="7.4" height="9.4" rx="3.7" />
      <path d="m6 4.3-1-2m5 2 1-2M4.4 7.7 2 6.4m2.3 3.3L2 10.7m9.6-3L14 6.4m-2.3 3.3 2.3 1M8 7.3v5.8" />
    </Svg>
  );
}

export function EditIcon({ className }: IconProps) {
  return (
    <Svg className={className}>
      <path d="M10.9 2.7a1.5 1.5 0 0 1 2.1 2.1L6.2 11.6l-2.9.8.8-2.9 6.8-6.8Z" />
    </Svg>
  );
}

export function PlayIcon({ className }: IconProps) {
  return (
    <Svg className={className}>
      <path d="M4.5 3.3l8.2 4.7-8.2 4.7V3.3Z" />
    </Svg>
  );
}

export function ReturnIcon({ className }: IconProps) {
  return (
    <Svg className={className}>
      <path d="M5.5 4.2L2.5 7.2l3 3" />
      <path d="M2.8 7.2h6.7a3.5 3.5 0 0 1 0 7H7" />
    </Svg>
  );
}

export function UndoIcon({ className }: IconProps) {
  return (
    <Svg className={className}>
      <path d="M4.5 5.5H2.2V3.2" />
      <path d="M2.6 5.5a5.6 5.6 0 1 1-.2 4.8" />
    </Svg>
  );
}

export function EyeIcon({ className }: IconProps) {
  return (
    <Svg className={className}>
      <path d="M1.8 8s2.3-4.2 6.2-4.2S14.2 8 14.2 8s-2.3 4.2-6.2 4.2S1.8 8 1.8 8Z" />
      <circle cx="8" cy="8" r="1.7" />
    </Svg>
  );
}

export function ClearIcon({ className }: IconProps) {
  return (
    <Svg className={className}>
      <path d="M4.5 4.5l7 7M11.5 4.5l-7 7" />
    </Svg>
  );
}

export function FolderIcon({ className }: IconProps) {
  return (
    <Svg className={className}>
      <path d="M2 4.5a1.3 1.3 0 0 1 1.3-1.3h3.2l1.3 1.5h4.9A1.3 1.3 0 0 1 14 6v5.7a1.3 1.3 0 0 1-1.3 1.3H3.3A1.3 1.3 0 0 1 2 11.7V4.5Z" />
    </Svg>
  );
}

export function BranchIcon({ className }: IconProps) {
  return (
    <Svg className={className}>
      <circle cx="5" cy="3.8" r="1.5" />
      <circle cx="11.5" cy="5.5" r="1.5" />
      <circle cx="5" cy="12.2" r="1.5" />
      <path d="M5 5.3v5.4M11.5 7a3.2 3.2 0 0 1-3.2 3.2H6.5" />
    </Svg>
  );
}

export function TrashIcon({ className }: IconProps) {
  return (
    <Svg className={className}>
      <path d="M2.8 4.5h10.4M6 4.5V3.1a.8.8 0 0 1 .8-.8h2.4a.8.8 0 0 1 .8.8v1.4" />
      <path d="M4.2 4.5l.6 8.1a1 1 0 0 0 1 .9h4.4a1 1 0 0 0 1-.9l.6-8.1" />
    </Svg>
  );
}

export function BookmarkIcon({ className }: IconProps) {
  return <Svg className={className}>
    <path d="M3.5 14V3a1 1 0 0 1 1-1h7a1 1 0 0 1 1 1v11L8 11z" />
  </Svg>;
}

export function PinIcon({ className }: IconProps) {
  return <Svg className={className}>
    <path d="m9 2 5 5m-6-4 5 5-3 1.5-1.5 3.5-5.5-5.5L6.5 6zM6 10l-4 4" />
  </Svg>;
}
