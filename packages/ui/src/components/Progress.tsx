import React from "react";

export interface ProgressBarProps {
  percent: number;
  tone?: "accent" | "success" | "warning" | "danger";
}

export const ProgressBar: React.FC<ProgressBarProps> = ({
  percent,
  tone = "accent",
}) => {
  const clamped = Math.max(0, Math.min(100, percent));
  const toneClass = tone === "accent" ? "" : `any-progress-fill--${tone}`;
  return (
    <div
      className="any-progress-track"
      role="progressbar"
      aria-valuenow={Math.round(clamped)}
      aria-valuemin={0}
      aria-valuemax={100}
    >
      <div
        className={`any-progress-fill ${toneClass}`.trim()}
        style={{ width: `${clamped}%` }}
      />
    </div>
  );
};

export interface ProgressRingProps {
  percent: number;
  size?: number;
  strokeWidth?: number;
  tone?: "accent" | "success" | "warning" | "danger";
}

export const ProgressRing: React.FC<ProgressRingProps> = ({
  percent,
  size = 42,
  strokeWidth = 4,
  tone = "accent",
}) => {
  const clamped = Math.max(0, Math.min(100, percent));
  const r = (size - strokeWidth) / 2;
  const circ = 2 * Math.PI * r;
  const offset = circ - (clamped / 100) * circ;
  const color =
    tone === "success"
      ? "var(--any-success)"
      : tone === "warning"
        ? "var(--any-warning)"
        : tone === "danger"
          ? "var(--any-danger)"
          : "var(--any-accent)";

  return (
    <div style={{ position: "relative", width: size, height: size, flexShrink: 0 }}>
      <svg width={size} height={size} style={{ transform: "rotate(-90deg)" }}>
        <circle
          cx={size / 2}
          cy={size / 2}
          r={r}
          fill="none"
          stroke="var(--any-surface-muted)"
          strokeWidth={strokeWidth}
        />
        <circle
          cx={size / 2}
          cy={size / 2}
          r={r}
          fill="none"
          stroke={color}
          strokeWidth={strokeWidth}
          strokeDasharray={circ}
          strokeDashoffset={offset}
          strokeLinecap="round"
        />
      </svg>
      <span
        className="any-tabular"
        style={{
          position: "absolute",
          inset: 0,
          display: "flex",
          alignItems: "center",
          justifyContent: "center",
          fontSize: 10.5,
          fontWeight: 600,
        }}
      >
        {Math.round(clamped)}%
      </span>
    </div>
  );
};
