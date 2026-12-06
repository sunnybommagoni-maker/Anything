import React from "react";
import { ShieldCheck, Wifi, Globe, Radio } from "lucide-react";
import { DeviceStatus, ConnectionTier, tierLabel } from "@anything/shared";

export interface StatusIndicatorProps {
  status: DeviceStatus;
  label?: string;
}

export const StatusIndicator: React.FC<StatusIndicatorProps> = ({ status, label }) => {
  const color =
    status === "connected"
      ? "var(--any-success)"
      : status === "discovered"
        ? "var(--any-accent)"
        : status === "connecting" || status === "stale"
          ? "var(--any-warning)"
          : "var(--any-text-muted)";

  const text =
    label ??
    (status === "connected"
      ? "Connected"
      : status === "discovered"
        ? "Nearby"
        : status === "connecting"
          ? "Connecting"
          : status === "stale"
            ? "Unreachable"
            : "Offline");

  return (
    <span style={{ display: "inline-flex", alignItems: "center", gap: 6, fontSize: 12, color: "var(--any-text-secondary)" }}>
      <span
        style={{
          width: 7,
          height: 7,
          borderRadius: "50%",
          background: color,
          display: "inline-block",
        }}
      />
      {text}
    </span>
  );
};

export interface ConnectionBadgeProps {
  tier?: ConnectionTier;
  trusted?: boolean;
  rttMs?: number | null;
}

export const ConnectionBadge: React.FC<ConnectionBadgeProps> = ({
  tier,
  trusted,
  rttMs,
}) => {
  return (
    <span style={{ display: "inline-flex", alignItems: "center", gap: 6, flexWrap: "wrap" }}>
      {tier && (
        <span className={`any-badge ${tier === "turn_relay" ? "any-badge--warning" : "any-badge--accent"}`}>
          {tier === "direct_lan" && <Wifi size={12} />}
          {tier === "direct_peer_to_peer" && <Radio size={12} />}
          {(tier === "nat_traversal_p2p" || tier === "turn_relay") && <Globe size={12} />}
          {tierLabel(tier)}
        </span>
      )}
      {trusted && (
        <span className="any-badge any-badge--success">
          <ShieldCheck size={12} />
          Trusted
        </span>
      )}
      {rttMs != null && (
        <span className="any-badge any-tabular">{rttMs} ms</span>
      )}
    </span>
  );
};
