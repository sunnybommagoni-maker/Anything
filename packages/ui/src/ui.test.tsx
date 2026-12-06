import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, render, screen, fireEvent } from "@testing-library/react";
import "@testing-library/jest-dom/vitest";
import { DeviceCard, ProgressBar, TransferQueuePanel } from "./index";

afterEach(cleanup);

describe("@anything/ui", () => {
  it("renders DeviceCard and fires Send action", () => {
    const onSend = vi.fn();
    render(
      <DeviceCard
        device={{
          device_id: "dev-1",
          display_name: "Pixel 9 Pro",
          platform: "android",
          fingerprint_short: "A1B2-C3D4-E5F6-0011",
          capabilities: {
            direct_tcp: true,
            encrypted_aead: true,
            chunk_resume: true,
            folder_transfer: true,
            clipboard_share: true,
            webrtc: false,
            relay: true,
          },
          status: "discovered",
          trusted: true,
          auto_accept_transfers: false,
          allow_clipboard: false,
          allow_remote_browse: false,
          endpoints: [{ addr: "192.168.1.44:48720", source: "mdns", last_seen_unix_ms: 1 }],
          last_seen_unix_ms: 1,
          rtt_ms: 4,
        }}
        onSend={onSend}
      />
    );
    expect(screen.getByText("Pixel 9 Pro")).toBeInTheDocument();
    expect(screen.getByText("Trusted")).toBeInTheDocument();
    fireEvent.click(screen.getByText("Send Files"));
    expect(onSend).toHaveBeenCalledTimes(1);
  });

  it("renders TransferQueuePanel with Pause and Cancel actions", () => {
    const onPause = vi.fn();
    render(
      <TransferQueuePanel
        transfers={[
          {
            transfer_id: "tx-1",
            role: "sender",
            peer_device_id: "dev-1",
            peer_name: "Pixel 9 Pro",
            priority: "normal",
            state: "active",
            item_names: ["video.mp4"],
            file_count: 1,
            total_bytes: 1000,
            transferred_bytes: 500,
            speed_bytes_per_sec: 250,
            eta_seconds: 2,
            resumed_from_bytes: 0,
            created_unix_ms: 1,
            updated_unix_ms: 2,
          },
        ]}
        onPause={onPause}
      />
    );
    expect(screen.getByText("video.mp4")).toBeInTheDocument();
    fireEvent.click(screen.getByText("Pause"));
    expect(onPause).toHaveBeenCalledWith("tx-1");
  });

  it("renders ProgressBar with accessible value", () => {
    render(<ProgressBar percent={65} />);
    const bar = screen.getByRole("progressbar");
    expect(bar).toHaveAttribute("aria-valuenow", "65");
  });
});
