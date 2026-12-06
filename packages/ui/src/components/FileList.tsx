import React from "react";
import { File, FileArchive, FileAudio, FileImage, FileText, FileVideo, X } from "lucide-react";
import { formatBytes } from "@anything/shared";

export interface FilePreviewItem {
  name: string;
  sizeBytes?: number;
  path?: string;
}

export const FilePreviewBadge: React.FC<{ name: string }> = ({ name }) => {
  const ext = name.split(".").pop()?.toLowerCase() ?? "";
  let icon = <File size={16} />;
  if (["png", "jpg", "jpeg", "webp", "gif", "svg"].includes(ext)) icon = <FileImage size={16} />;
  else if (["mp4", "mkv", "mov", "webm"].includes(ext)) icon = <FileVideo size={16} />;
  else if (["mp3", "wav", "flac", "ogg"].includes(ext)) icon = <FileAudio size={16} />;
  else if (["zip", "tar", "gz", "7z", "rar"].includes(ext)) icon = <FileArchive size={16} />;
  else if (["txt", "md", "pdf", "json", "csv", "doc", "docx"].includes(ext)) icon = <FileText size={16} />;

  return (
    <span
      style={{
        width: 32,
        height: 32,
        borderRadius: 8,
        background: "var(--any-surface-muted)",
        display: "inline-flex",
        alignItems: "center",
        justifyContent: "center",
        color: "var(--any-text-secondary)",
        flexShrink: 0,
      }}
    >
      {icon}
    </span>
  );
};

export interface FileListProps {
  items: FilePreviewItem[];
  onRemove?: (index: number) => void;
  emptyLabel?: string;
}

export const FileList: React.FC<FileListProps> = ({
  items,
  onRemove,
  emptyLabel = "No files selected yet.",
}) => {
  if (items.length === 0) {
    return (
      <div style={{ padding: "16px 0", fontSize: 13, color: "var(--any-text-muted)", textAlign: "center" }}>
        {emptyLabel}
      </div>
    );
  }

  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
      {items.map((item, idx) => (
        <div
          key={`${item.path ?? item.name}-${idx}`}
          style={{
            display: "flex",
            alignItems: "center",
            justifyContent: "space-between",
            gap: 10,
            padding: "8px 10px",
            borderRadius: 10,
            background: "var(--any-surface-muted)",
          }}
        >
          <div style={{ display: "flex", alignItems: "center", gap: 10, minWidth: 0 }}>
            <FilePreviewBadge name={item.name} />
            <div style={{ minWidth: 0 }}>
              <div style={{ fontSize: 13, fontWeight: 500, overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
                {item.name}
              </div>
              {item.path && (
                <div style={{ fontSize: 11.5, color: "var(--any-text-muted)", overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
                  {item.path}
                </div>
              )}
            </div>
          </div>

          <div style={{ display: "flex", alignItems: "center", gap: 8, flexShrink: 0 }}>
            {item.sizeBytes != null && (
              <span className="any-tabular" style={{ fontSize: 12, color: "var(--any-text-secondary)" }}>
                {formatBytes(item.sizeBytes)}
              </span>
            )}
            {onRemove && (
              <button
                type="button"
                className="any-btn any-btn--ghost any-btn--sm"
                aria-label={`Remove ${item.name}`}
                onClick={() => onRemove(idx)}
              >
                <X size={14} />
              </button>
            )}
          </div>
        </div>
      ))}
    </div>
  );
};
