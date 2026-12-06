import React from "react";
import { Pause, Play, RotateCcw, X, ArrowUpRight, ArrowDownLeft } from "lucide-react";
import { formatBytes, formatEta, formatSpeed, QueuedTransfer } from "@anything/shared";
import { Card } from "./Card";
import { Button } from "./Button";
import { ProgressBar, ProgressRing } from "./Progress";

export interface TransferQueuePanelProps {
  transfers: QueuedTransfer[];
  onPause?: (id: string) => void;
  onResume?: (id: string) => void;
  onCancel?: (id: string) => void;
  onRetry?: (id: string) => void;
  emptyLabel?: string;
}

export const TransferQueuePanel: React.FC<TransferQueuePanelProps> = ({
  transfers,
  onPause,
  onResume,
  onCancel,
  onRetry,
  emptyLabel = "No transfers in queue.",
}) => {
  if (transfers.length === 0) {
    return (
      <Card>
        <div style={{ textAlign: "center", padding: "20px 12px", color: "var(--any-text-muted)" }}>
          {emptyLabel}
        </div>
      </Card>
    );
  }

  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 10 }}>
      {transfers.map((tx) => {
        const pct =
          tx.total_bytes > 0
            ? Math.min(100, (tx.transferred_bytes / tx.total_bytes) * 100)
            : tx.state === "completed"
              ? 100
              : 0;
        const tone =
          tx.state === "completed"
            ? "success"
            : tx.state === "paused"
              ? "warning"
              : tx.state === "failed" || tx.state === "canceled" || tx.state === "rejected"
                ? "danger"
                : "accent";
        const headline =
          tx.item_names.length === 1
            ? tx.item_names[0]
            : `${tx.item_names[0] ?? "Transfer"} + ${Math.max(0, tx.file_count - 1)} more`;

        return (
          <Card key={tx.transfer_id} padding="14px 16px">
            <div style={{ display: "flex", alignItems: "center", gap: 14 }}>
              <ProgressRing percent={pct} tone={tone} />
              <div style={{ flex: 1, minWidth: 0 }}>
                <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: 8, flexWrap: "wrap" }}>
                  <div style={{ display: "flex", alignItems: "center", gap: 6, minWidth: 0 }}>
                    {tx.role === "sender" ? <ArrowUpRight size={15} /> : <ArrowDownLeft size={15} />}
                    <strong style={{ fontSize: 13.5, overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
                      {headline}
                    </strong>
                    <span className="any-badge">{tx.state.replace("_", " ")}</span>
                    {tx.resumed_from_bytes > 0 && (
                      <span className="any-badge any-badge--success">
                        Resumed {formatBytes(tx.resumed_from_bytes)}
                      </span>
                    )}
                  </div>
                  <span className="any-tabular" style={{ fontSize: 12, color: "var(--any-text-secondary)" }}>
                    {formatBytes(tx.transferred_bytes)} / {formatBytes(tx.total_bytes)}
                  </span>
                </div>

                <div style={{ marginTop: 8 }}>
                  <ProgressBar percent={pct} tone={tone} />
                </div>

                <div
                  style={{
                    display: "flex",
                    alignItems: "center",
                    justifyContent: "space-between",
                    gap: 8,
                    marginTop: 8,
                    fontSize: 12,
                    color: "var(--any-text-muted)",
                    flexWrap: "wrap",
                  }}
                >
                  <span>
                    {tx.role === "sender" ? "To" : "From"} <strong>{tx.peer_name}</strong>
                    {tx.state === "active" && (
                      <>
                        {" · "}
                        <span className="any-tabular">{formatSpeed(tx.speed_bytes_per_sec)}</span>
                        {" · ETA "}
                        <span className="any-tabular">{formatEta(tx.eta_seconds)}</span>
                      </>
                    )}
                    {tx.error && (
                      <span style={{ color: "var(--any-danger)", marginLeft: 8 }}>{tx.error}</span>
                    )}
                  </span>

                  <div style={{ display: "flex", alignItems: "center", gap: 6 }}>
                    {(tx.state === "active" || tx.state === "queued") && onPause && (
                      <Button size="sm" variant="secondary" onClick={() => onPause(tx.transfer_id)}>
                        <Pause size={12} /> Pause
                      </Button>
                    )}
                    {tx.state === "paused" && onResume && (
                      <Button size="sm" variant="primary" onClick={() => onResume(tx.transfer_id)}>
                        <Play size={12} /> Resume
                      </Button>
                    )}
                    {(tx.state === "failed" || tx.state === "canceled") && tx.role === "sender" && onRetry && (
                      <Button size="sm" variant="secondary" onClick={() => onRetry(tx.transfer_id)}>
                        <RotateCcw size={12} /> Retry
                      </Button>
                    )}
                    {!["completed", "canceled", "rejected"].includes(tx.state) && onCancel && (
                      <Button size="sm" variant="danger" onClick={() => onCancel(tx.transfer_id)}>
                        <X size={12} /> Cancel
                      </Button>
                    )}
                  </div>
                </div>
              </div>
            </div>
          </Card>
        );
      })}
    </div>
  );
};
