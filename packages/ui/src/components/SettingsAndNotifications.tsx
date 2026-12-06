import React from "react";
import { Bell, X } from "lucide-react";
import { AppNotification } from "@anything/shared";
import { Card } from "./Card";

export interface SettingsPanelProps {
  title: string;
  description?: string;
  children: React.ReactNode;
}

export const SettingsPanel: React.FC<SettingsPanelProps> = ({
  title,
  description,
  children,
}) => (
  <Card padding="18px">
    <div style={{ marginBottom: 14 }}>
      <h3 style={{ margin: 0, fontSize: 14.5, fontWeight: 600 }}>{title}</h3>
      {description && (
        <p style={{ margin: "3px 0 0", fontSize: 12.5, color: "var(--any-text-muted)" }}>
          {description}
        </p>
      )}
    </div>
    <div style={{ display: "flex", flexDirection: "column", gap: 14 }}>{children}</div>
  </Card>
);

export interface SettingRowProps {
  label: string;
  hint?: string;
  control: React.ReactNode;
}

export const SettingRow: React.FC<SettingRowProps> = ({ label, hint, control }) => (
  <div
    style={{
      display: "flex",
      alignItems: "center",
      justifyContent: "space-between",
      gap: 16,
      paddingTop: 10,
      borderTop: "1px solid var(--any-border)",
      flexWrap: "wrap",
    }}
  >
    <div style={{ flex: "1 1 220px" }}>
      <div style={{ fontSize: 13.5, fontWeight: 500 }}>{label}</div>
      {hint && <div style={{ fontSize: 12, color: "var(--any-text-muted)" }}>{hint}</div>}
    </div>
    <div style={{ minWidth: 160 }}>{control}</div>
  </div>
);

export const ToggleSwitch: React.FC<{
  checked: boolean;
  onChange: (next: boolean) => void;
  label: string;
}> = ({ checked, onChange, label }) => (
  <button
    type="button"
    role="switch"
    aria-checked={checked}
    aria-label={label}
    onClick={() => onChange(!checked)}
    style={{
      width: 44,
      height: 24,
      borderRadius: 999,
      border: "1px solid var(--any-border-strong)",
      background: checked ? "var(--any-accent)" : "var(--any-surface-muted)",
      padding: 2,
      cursor: "pointer",
      display: "inline-flex",
      alignItems: "center",
      justifyContent: checked ? "flex-end" : "flex-start",
      transition: "background-color 150ms ease",
    }}
  >
    <span
      style={{
        width: 18,
        height: 18,
        borderRadius: "50%",
        background: "#ffffff",
        boxShadow: "0 1px 2px rgba(0,0,0,0.2)",
      }}
    />
  </button>
);

export const NotificationToast: React.FC<{
  notification: AppNotification;
  onDismiss: (id: string) => void;
}> = ({ notification, onDismiss }) => (
  <Card
    padding="12px 14px"
    style={{
      display: "flex",
      alignItems: "flex-start",
      gap: 10,
      boxShadow: "var(--any-shadow-md)",
      maxWidth: 360,
    }}
  >
    <Bell size={16} style={{ marginTop: 2, color: "var(--any-accent)", flexShrink: 0 }} />
    <div style={{ flex: 1, minWidth: 0 }}>
      <div style={{ fontSize: 13, fontWeight: 600 }}>{notification.title}</div>
      <div style={{ fontSize: 12, color: "var(--any-text-secondary)" }}>{notification.body}</div>
    </div>
    <button
      type="button"
      className="any-btn any-btn--ghost any-btn--sm"
      aria-label="Dismiss notification"
      onClick={() => onDismiss(notification.id)}
    >
      <X size={14} />
    </button>
  </Card>
);
