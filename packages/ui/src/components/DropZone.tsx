import React from "react";
import { FolderOpen, FilePlus2 } from "lucide-react";
import { Button } from "./Button";

export interface DropZoneProps {
  active?: boolean;
  onClick?: () => void;
  onDragOver?: (e: React.DragEvent) => void;
  onDragLeave?: (e: React.DragEvent) => void;
  onDrop?: (e: React.DragEvent) => void;
  onPickFiles?: () => void;
  onPickFolder?: () => void;
  title?: string;
  subtitle?: string;
}

export const DropZone: React.FC<DropZoneProps> = ({
  active = false,
  onClick,
  onDragOver,
  onDragLeave,
  onDrop,
  onPickFiles,
  onPickFolder,
  title = "Drag & drop files here to send",
  subtitle = "or click Send to choose files.",
}) => {
  return (
    <div
      className={`any-dropzone ${active ? "any-dropzone--active" : ""}`.trim()}
      style={onClick ? { cursor: "pointer" } : undefined}
      onClick={onClick}
      onDragOver={onDragOver}
      onDragLeave={onDragLeave}
      onDrop={onDrop}
    >
      <div
        style={{
          width: 42,
          height: 42,
          margin: "0 auto 8px",
          borderRadius: 12,
          background: "var(--any-accent-soft)",
          color: "var(--any-accent)",
          display: "flex",
          alignItems: "center",
          justifyContent: "center",
        }}
      >
        <FolderOpen size={20} />
      </div>
      <div style={{ fontSize: 14.5, fontWeight: 650 }}>{title}</div>
      <p style={{ margin: "3px 0 12px", fontSize: 12.5, color: "var(--any-text-muted)" }}>
        {subtitle}
      </p>
      {(onPickFiles || onPickFolder) && (
        <div style={{ display: "flex", justifyContent: "center", gap: 8, flexWrap: "wrap" }}>
          {onPickFiles && (
            <Button variant="primary" size="sm" onClick={onPickFiles}>
              <FilePlus2 size={14} />
              Browse Files
            </Button>
          )}
          {onPickFolder && (
            <Button variant="secondary" size="sm" onClick={onPickFolder}>
              <FolderOpen size={14} />
              Browse Folder
            </Button>
          )}
        </div>
      )}
    </div>
  );
};
