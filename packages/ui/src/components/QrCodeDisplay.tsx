import React, { useEffect, useState } from "react";
import QRCode from "qrcode";
import { Copy, Check, RefreshCw } from "lucide-react";
import { Button } from "./Button";
import { Card } from "./Card";

export interface QrSvgBoxProps {
  value: string;
  size?: number;
  ariaLabel?: string;
}

export const QrSvgBox: React.FC<QrSvgBoxProps> = ({
  value,
  size = 180,
  ariaLabel = "QR Code",
}) => {
  const [svgMarkup, setSvgMarkup] = useState<string>("");

  useEffect(() => {
    let active = true;
    QRCode.toString(value, { type: "svg", margin: 1, width: size - 12 })
      .then((svg) => {
        if (active) setSvgMarkup(svg);
      })
      .catch(() => {
        if (active) setSvgMarkup("");
      });
    return () => {
      active = false;
    };
  }, [value, size]);

  return (
    <div
      style={{
        width: size,
        height: size,
        padding: 6,
        borderRadius: 14,
        background: "#ffffff",
        border: "1px solid var(--any-border)",
        display: "flex",
        alignItems: "center",
        justifyContent: "center",
      }}
      aria-label={ariaLabel}
      dangerouslySetInnerHTML={{ __html: svgMarkup }}
    />
  );
};

export interface QrCodeDisplayProps {
  qrUri: string;
  shortCode: string;
  expiresAtUnixMs: number;
  onRefresh?: () => void;
}

export const QrCodeDisplay: React.FC<QrCodeDisplayProps> = ({
  qrUri,
  shortCode,
  expiresAtUnixMs,
  onRefresh,
}) => {
  const [svgMarkup, setSvgMarkup] = useState<string>("");
  const [copied, setCopied] = useState(false);
  const [secsLeft, setSecsLeft] = useState<number>(() =>
    Math.max(0, Math.round((expiresAtUnixMs - Date.now()) / 1000))
  );

  useEffect(() => {
    let active = true;
    QRCode.toString(qrUri, { type: "svg", margin: 1, width: 196 })
      .then((svg) => {
        if (active) setSvgMarkup(svg);
      })
      .catch(() => {
        if (active) setSvgMarkup("");
      });
    return () => {
      active = false;
    };
  }, [qrUri]);

  useEffect(() => {
    const tick = () => {
      setSecsLeft(Math.max(0, Math.round((expiresAtUnixMs - Date.now()) / 1000)));
    };
    tick();
    const id = window.setInterval(tick, 1000);
    return () => window.clearInterval(id);
  }, [expiresAtUnixMs]);

  const copyUri = async () => {
    try {
      await navigator.clipboard.writeText(qrUri);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1800);
    } catch {
      // Clipboard API unavailable in restricted test environment
    }
  };

  return (
    <Card padding="18px">
      <div style={{ display: "flex", flexDirection: "column", alignItems: "center", gap: 12 }}>
        <div
          style={{
            width: 208,
            height: 208,
            padding: 6,
            borderRadius: 14,
            background: "#ffffff",
            border: "1px solid var(--any-border)",
            display: "flex",
            alignItems: "center",
            justifyContent: "center",
          }}
          aria-label="Temporary QR pairing code"
          dangerouslySetInnerHTML={{ __html: svgMarkup }}
        />
        <div style={{ textAlign: "center" }}>
          <div style={{ fontSize: 11.5, color: "var(--any-text-muted)", textTransform: "uppercase", letterSpacing: "0.06em" }}>
            Temporary Pairing Code
          </div>
          <div className="any-mono" style={{ fontSize: 20, fontWeight: 700, letterSpacing: "0.08em", marginTop: 2 }}>
            {shortCode || "—"}
          </div>
          <div className="any-tabular" style={{ fontSize: 12, color: secsLeft <= 30 ? "var(--any-warning)" : "var(--any-text-muted)", marginTop: 4 }}>
            {secsLeft > 0 ? `Expires in ${secsLeft}s · Single-use token` : "Token expired — refresh to generate a new code"}
          </div>
        </div>
        <div style={{ display: "flex", gap: 8 }}>
          <Button size="sm" variant="secondary" onClick={copyUri}>
            {copied ? <Check size={13} /> : <Copy size={13} />}
            {copied ? "Copied URI" : "Copy Pairing URI"}
          </Button>
          {onRefresh && (
            <Button size="sm" variant="ghost" onClick={onRefresh}>
              <RefreshCw size={13} />
              Refresh
            </Button>
          )}
        </div>
      </div>
    </Card>
  );
};
