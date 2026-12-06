import React from "react";
import {
  Laptop,
  Smartphone,
  Monitor,
  Globe,
  Send,
  Activity,
  Trash2,
  ShieldCheck,
  ShieldOff,
} from "lucide-react";
import { DeviceRecord, Platform, platformLabel } from "@anything/shared";
import { Card } from "./Card";
import { Button } from "./Button";
import { ConnectionBadge, StatusIndicator } from "./StatusBadges";

export const PlatformIcon: React.FC<{ platform: Platform; size?: number }> = ({
  platform,
  size = 20,
}) => {
  switch (platform) {
    case "android":
    case "ios":
      return <Smartphone size={size} />;
    case "web":
      return <Globe size={size} />;
    case "linux":
    case "macos":
      return <Monitor size={size} />;
    default:
      return <Laptop size={size} />;
  }
};

export interface DeviceCardProps {
  device: DeviceRecord;
  selected?: boolean;
  onSelect?: () => void;
  onSend?: () => void;
  onPing?: () => void;
  onTrust?: () => void;
  onRevokeTrust?: () => void;
  onForget?: () => void;
}

export const DeviceCard: React.FC<DeviceCardProps> = ({
  device,
  selected = false,
  onSelect,
  onSend,
  onPing,
  onTrust,
  onRevokeTrust,
  onForget,
}) => {
  const primaryEndpoint = device.endpoints[0]?.addr ?? (device.relay_url ? "Relay tunnel" : "No route");

  return (
    <Card
      interactive={Boolean(onSelect)}
      onClick={onSelect}
      style={{
        borderColor: selected ? "var(--any-accent)" : undefined,
        boxShadow: selected ? "0 0 0 2px var(--any-accent-soft)" : undefined,
        cursor: onSelect ? "pointer" : "default",
      }}
    >
      <div style={{ display: "flex", alignItems: "flex-start", justifyContent: "space-between", gap: 12 }}>
        <div style={{ display: "flex", alignItems: "center", gap: 12, minWidth: 0 }}>
          <div
            style={{
              width: 40,
              height: 40,
              borderRadius: 11,
              background: "var(--any-surface-muted)",
              display: "flex",
              alignItems: "center",
              justifyContent: "center",
              color: "var(--any-text)",
              flexShrink: 0,
            }}
          >
            <PlatformIcon platform={device.platform} />
          </div>
          <div style={{ minWidth: 0 }}>
            <div style={{ display: "flex", alignItems: "center", gap: 8, flexWrap: "wrap" }}>
              <strong style={{ fontSize: 14.5, overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
                {device.display_name}
              </strong>
              <span className="any-badge">{platformLabel(device.platform)}</span>
            </div>
            <div style={{ display: "flex", alignItems: "center", gap: 10, marginTop: 4, flexWrap: "wrap" }}>
              <StatusIndicator status={device.status} />
              <span className="any-mono" style={{ fontSize: 11.5, color: "var(--any-text-muted)" }}>
                {device.fingerprint_short}
              </span>
              <span className="any-tabular" style={{ fontSize: 11.5, color: "var(--any-text-muted)" }}>
                {primaryEndpoint}
              </span>
            </div>
          </div>
        </div>

        <ConnectionBadge trusted={device.trusted} rttMs={device.rtt_ms} />
      </div>

      {(onSend || onPing || onTrust || onRevokeTrust || onForget) && (
        <div
          style={{ display: "flex", alignItems: "center", gap: 8, marginTop: 12, paddingTop: 12, borderTop: "1px solid var(--any-border)", flexWrap: "wrap" }}
          onClick={(e) => e.stopPropagation()}
        >
          {onSend && (
            <Button variant="primary" size="sm" onClick={onSend}>
              <Send size={13} />
              Send Files
            </Button>
          )}
          {onPing && (
            <Button variant="secondary" size="sm" onClick={onPing}>
              <Activity size={13} />
              Diagnostics
            </Button>
          )}
          {!device.trusted && onTrust && (
            <Button variant="secondary" size="sm" onClick={onTrust}>
              <ShieldCheck size={13} />
              Trust Device
            </Button>
          )}
          {device.trusted && onRevokeTrust && (
            <Button variant="ghost" size="sm" onClick={onRevokeTrust}>
              <ShieldOff size={13} />
              Revoke Trust
            </Button>
          )}
          {onForget && (
            <Button variant="danger" size="sm" onClick={onForget}>
              <Trash2 size={13} />
              Forget
            </Button>
          )}
        </div>
      )}
    </Card>
  );
};
