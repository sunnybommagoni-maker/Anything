import SwiftUI
import Network
import AnythingKit
#if os(iOS) || os(macOS)
import UniformTypeIdentifiers
#endif

@main
struct AnythingiOSApp: App {
    var body: some Scene {
        WindowGroup {
            ContentView()
        }
    }
}

enum IOSTab: String, CaseIterable {
    case home = "Home"
    case transfers = "Transfers"
    case devices = "Devices"
    case history = "History"
    case settings = "Settings"
}

struct IOSTransferEntry: Identifiable {
    let id: String
    var fileName: String
    var peerName: String
    var bytesTransferred: Int64
    var totalBytes: Int64
    var status: String
    var isSent: Bool
}

struct ContentView: View {
    @StateObject private var discovery = AppleDiscoveryService()
    @State private var identity = DeviceIdentity()
    @State private var deviceName = "iPhone"
    @State private var relayUrl = ""
    @State private var signalingUrl = ""
    @State private var selectedTab: IOSTab = .home
    @State private var showSendSheet = false
    @State private var showReceiveSheet = false
    @State private var showFileImporter = false
    @State private var pasteUri = ""
    @State private var manualHost = ""
    @State private var stagedUrls: [URL] = []
    @State private var manualPeers: [DiscoveredApplePeer] = []
    @State private var activeTransfers: [IOSTransferEntry] = []
    @State private var historyEntries: [IOSTransferEntry] = []

    private let bgColor = Color(red: 0.984, green: 0.976, blue: 1.0)
    private let lavender = Color(red: 0.953, green: 0.922, blue: 1.0)
    private let violet = Color(red: 0.478, green: 0.0, blue: 0.820)
    private let starLavender = Color(red: 0.780, green: 0.533, blue: 1.0)
    private let violetStart = Color(red: 0.608, green: 0.302, blue: 1.0)

    private var allPeers: [DiscoveredApplePeer] {
        discovery.peers + manualPeers.filter { m in !discovery.peers.contains(where: { $0.id == m.id }) }
    }

    var body: some View {
        NavigationStack {
            ZStack {
                bgColor.ignoresSafeArea()
                VStack(spacing: 0) {
                    HStack {
                        HStack(spacing: 10) {
                            AnythingBrandMark(primary: violet, starColor: starLavender)
                                .frame(width: 34, height: 34)
                            Text("Anything").font(.title3.bold())
                        }
                        Spacer()
                        Button { showReceiveSheet = true } label: {
                            Image(systemName: "qrcode.viewfinder").font(.title3)
                        }
                    }
                    .padding(.horizontal, 18)
                    .padding(.vertical, 10)

                    TabView(selection: $selectedTab) {
                        homeView
                            .tabItem { Label("Home", systemImage: "house") }
                            .tag(IOSTab.home)

                        transfersView
                            .tabItem { Label("Transfers", systemImage: "arrow.up.arrow.down") }
                            .tag(IOSTab.transfers)

                        devicesView
                            .tabItem { Label("Devices", systemImage: "laptopcomputer.and.iphone") }
                            .tag(IOSTab.devices)

                        historyView
                            .tabItem { Label("History", systemImage: "clock.arrow.circlepath") }
                            .tag(IOSTab.history)

                        settingsView
                            .tabItem { Label("Settings", systemImage: "gearshape") }
                            .tag(IOSTab.settings)
                    }
                    .tint(violet)
                }
            }
        }
        .onAppear {
            discovery.start(identity: identity, displayName: deviceName)
        }
        .fileImporter(
            isPresented: $showFileImporter,
            allowedContentTypes: [.item],
            allowsMultipleSelection: true
        ) { result in
            if case .success(let urls) = result {
                stagedUrls.append(contentsOf: urls)
                showSendSheet = true
            }
        }
        .sheet(isPresented: $showSendSheet) {
            NavigationStack {
                VStack(spacing: 14) {
                    Text("Send Files").font(.title3.bold())
                    Button("Pick Files") { showFileImporter = true }
                        .buttonStyle(.borderedProminent)
                        .tint(violet)
                    List {
                        Section("Staged Files (\(stagedUrls.count))") {
                            ForEach(stagedUrls, id: \.self) { url in
                                Text(url.lastPathComponent)
                            }
                        }
                        Section("Destination Device") {
                            if allPeers.isEmpty {
                                Text("No peers yet. Pair via QR or add IP in Devices tab.")
                                    .foregroundColor(.secondary)
                            } else {
                                ForEach(allPeers) { peer in
                                    Button("Queue Send to \(peer.displayName)") {
                                        let names = stagedUrls.map { $0.lastPathComponent }.joined(separator: ", ")
                                        activeTransfers.insert(
                                            IOSTransferEntry(
                                                id: UUID().uuidString,
                                                fileName: names.isEmpty ? "Selected Items" : names,
                                                peerName: peer.displayName,
                                                bytesTransferred: 0,
                                                totalBytes: Int64(stagedUrls.count),
                                                status: "Queued",
                                                isSent: true
                                            ),
                                            at: 0
                                        )
                                        stagedUrls.removeAll()
                                        showSendSheet = false
                                        selectedTab = .transfers
                                    }
                                }
                            }
                        }
                    }
                }
                .padding()
                .toolbar {
                    ToolbarItem(placement: .cancellationAction) {
                        Button("Close") { showSendSheet = false }
                    }
                }
            }
        }
        .sheet(isPresented: $showReceiveSheet) {
            VStack(spacing: 14) {
                Text("Receive & Pair").font(.title3.bold())
                Text("Device ID: \(identity.deviceId)").font(.caption.monospaced())
                Text("Fingerprint: \(identity.fingerprintShort)").font(.caption.monospaced())
                TextField("Paste anything://pair?... URI", text: $pasteUri)
                    .textFieldStyle(.roundedBorder)
                Button("Pair Device") {
                    if let parsed = try? PairingUriCodec.parseUri(pasteUri) {
                        let hostPort = parsed.addrs.first ?? (parsed.relay_url ?? "Relay")
                        if let ep = parsed.addrs.first, let colon = ep.lastIndex(of: ":"), let portVal = UInt16(ep[ep.index(after: colon)...]) {
                            let hostStr = String(ep[..<colon])
                            let peer = DiscoveredApplePeer(
                                id: parsed.device_id,
                                displayName: parsed.display_name,
                                platform: parsed.platform,
                                endpointDescription: hostPort,
                                endpoint: .hostPort(host: .init(hostStr), port: .init(rawValue: portVal)!)
                            )
                            manualPeers.append(peer)
                        }
                        pasteUri = ""
                        showReceiveSheet = false
                        discovery.statusText = "Paired with \(parsed.display_name)"
                    }
                }
                .buttonStyle(.borderedProminent)
                .tint(violet)

                Divider()
                TextField("Or add host:48720 manually", text: $manualHost)
                    .textFieldStyle(.roundedBorder)
                Button("Add IP Endpoint") {
                    let trimmed = manualHost.trimmingCharacters(in: .whitespacesAndNewlines)
                    if !trimmed.isEmpty {
                        let parts = trimmed.split(separator: ":")
                        let hostStr = String(parts.first ?? Substring(trimmed))
                        let portNum = parts.count > 1 ? (UInt16(parts[1]) ?? 48720) : 48720
                        if let p = NWEndpoint.Port(rawValue: portNum) {
                            manualPeers.append(
                                DiscoveredApplePeer(
                                    id: "manual-\(trimmed)",
                                    displayName: hostStr,
                                    platform: .windows,
                                    endpointDescription: "\(hostStr):\(portNum)",
                                    endpoint: .hostPort(host: .init(hostStr), port: p)
                                )
                            )
                        }
                        manualHost = ""
                        showReceiveSheet = false
                    }
                }
                .buttonStyle(.bordered)
            }
            .padding(24)
        }
    }

    private var homeView: some View {
        ScrollView {
            VStack(spacing: 16) {
                VStack(spacing: 4) {
                    Text("Share anything.").font(.title.bold())
                    Text("With any device.").font(.subheadline).foregroundColor(.secondary)
                }
                .padding(.top, 6)

                HStack(spacing: 12) {
                    Button { showSendSheet = true } label: {
                        VStack(spacing: 6) {
                            Image(systemName: "arrow.up.square").font(.title2)
                            Text("Send").font(.headline)
                            Text("Share files or folders").font(.caption).opacity(0.85)
                        }
                        .foregroundColor(.white)
                        .frame(maxWidth: .infinity)
                        .padding(18)
                        .background(LinearGradient(colors: [violetStart, violet], startPoint: .topLeading, endPoint: .bottomTrailing))
                        .cornerRadius(18)
                    }

                    Button { showReceiveSheet = true } label: {
                        VStack(spacing: 6) {
                            Image(systemName: "arrow.down.square").font(.title2).foregroundColor(violet)
                            Text("Receive").font(.headline).foregroundColor(.primary)
                            Text("Get files from other devices").font(.caption).foregroundColor(.secondary)
                        }
                        .frame(maxWidth: .infinity)
                        .padding(18)
                        .background(Color.white)
                        .cornerRadius(18)
                    }
                }

                HStack {
                    Label("Nearby Devices", systemImage: "dot.radiowaves.left.and.right").font(.headline)
                    Spacer()
                    Button("Refresh") {
                        discovery.refresh(localDeviceId: identity.deviceId)
                    }
                    .foregroundColor(violet)
                }

                VStack(spacing: 8) {
                    if allPeers.isEmpty {
                        Text(discovery.statusText).font(.subheadline).foregroundColor(.secondary).padding()
                    } else {
                        ForEach(allPeers) { peer in
                            HStack {
                                RoundedRectangle(cornerRadius: 10)
                                    .fill(lavender)
                                    .frame(width: 38, height: 38)
                                    .overlay(Image(systemName: "laptopcomputer"))
                                VStack(alignment: .leading) {
                                    Text(peer.displayName).font(.subheadline.bold())
                                    Text("\(peer.platform.rawValue.capitalized) • Online").font(.caption).foregroundColor(.secondary)
                                }
                                Spacer()
                                Button("Send") { showSendSheet = true }
                                    .buttonStyle(.bordered)
                            }
                            .padding(8)
                        }
                    }
                }
                .padding(8)
                .background(Color.white)
                .cornerRadius(16)

                RoundedRectangle(cornerRadius: 16)
                    .strokeBorder(style: StrokeStyle(lineWidth: 1.5, dash: [6, 5]))
                    .foregroundColor(violet.opacity(0.35))
                    .frame(height: 110)
                    .overlay(
                        VStack(spacing: 4) {
                            Image(systemName: "folder").font(.title2).foregroundColor(violet)
                            Text("Tap to select files").font(.subheadline.bold())
                            Text("pick documents or media").font(.caption).foregroundColor(.secondary)
                        }
                    )
                    .onTapGesture { showFileImporter = true }
            }
            .padding(16)
        }
    }

    private var transfersView: some View {
        List {
            if activeTransfers.isEmpty {
                Text("No active transfers. Select files from Home to begin.")
                    .foregroundColor(.secondary)
            } else {
                ForEach(activeTransfers) { tx in
                    VStack(alignment: .leading, spacing: 4) {
                        Text(tx.fileName).font(.headline)
                        Text("\(tx.isSent ? "To" : "From") \(tx.peerName) • \(tx.status)").font(.caption).foregroundColor(.secondary)
                    }
                }
            }
        }
    }

    private var devicesView: some View {
        List {
            if allPeers.isEmpty {
                Text("No nearby or paired devices found yet.")
                    .foregroundColor(.secondary)
            } else {
                ForEach(allPeers) { peer in
                    VStack(alignment: .leading) {
                        Text(peer.displayName).font(.headline)
                        Text(peer.endpointDescription).font(.caption).foregroundColor(.secondary)
                    }
                }
            }
        }
    }

    private var historyView: some View {
        List {
            if historyEntries.isEmpty {
                Text("No completed transfers recorded yet.")
                    .foregroundColor(.secondary)
            } else {
                ForEach(historyEntries) { item in
                    VStack(alignment: .leading) {
                        Text(item.fileName).font(.headline)
                        Text("\(item.isSent ? "Sent to" : "Received from") \(item.peerName) • \(item.status)").font(.caption).foregroundColor(.secondary)
                    }
                }
            }
        }
    }

    private var settingsView: some View {
        Form {
            Section("Identity") {
                TextField("Device Name", text: $deviceName)
                Text("Device ID: \(identity.deviceId)").font(.caption.monospaced())
                Text("Fingerprint: \(identity.fingerprintShort)").font(.caption.monospaced())
            }
            Section("Remote Anywhere Relay") {
                TextField("Relay WebSocket URL (wss://...)", text: $relayUrl)
                TextField("Signaling WebSocket URL (wss://...)", text: $signalingUrl)
            }
            Section("Transport & Security") {
                Text("CryptoKit Ed25519 + X25519 + ChaCha20-Poly1305 AEAD over Network.framework Bonjour (_anything._tcp) and Relay.")
                    .font(.caption)
                    .foregroundColor(.secondary)
            }
            Section("About") {
                Text("Anything v0.1.0 · Created by Yaswanth.B · MIT License")
                    .font(.caption)
                    .foregroundColor(.secondary)
            }
        }
    }
}

private struct AnythingBrandMark: View {
    let primary: Color
    let starColor: Color

    var body: some View {
        ZStack {
            RoundedRectangle(cornerRadius: 9)
                .fill(Color.white)
                .overlay(
                    RoundedRectangle(cornerRadius: 9)
                        .stroke(Color(red: 0.898, green: 0.824, blue: 0.984), lineWidth: 1.2)
                )
            Canvas { ctx, size in
                let sc = min(size.width, size.height) * 0.80 / 150.0
                let ox = (size.width - 150.0 * sc) / 2.0
                let oy = (size.height - 150.0 * sc) / 2.0
                func pt(_ x: CGFloat, _ y: CGFloat) -> CGPoint {
                    CGPoint(x: ox + x * sc, y: oy + y * sc)
                }

                var aPath = Path()
                aPath.move(to: pt(62, 6))
                aPath.addLine(to: pt(87, 6))
                aPath.addLine(to: pt(144, 143))
                aPath.addLine(to: pt(121, 143))
                aPath.addLine(to: pt(103, 101))
                aPath.addLine(to: pt(114, 101))
                aPath.addLine(to: pt(114, 87))
                aPath.addLine(to: pt(100, 87))
                aPath.addLine(to: pt(74.5, 24))
                aPath.addLine(to: pt(49, 87))
                aPath.addLine(to: pt(35, 87))
                aPath.addLine(to: pt(35, 101))
                aPath.addLine(to: pt(46, 101))
                aPath.addLine(to: pt(28, 143))
                aPath.addLine(to: pt(5, 143))
                aPath.closeSubpath()
                ctx.fill(aPath, with: .color(primary))

                var star = Path()
                let cx = 73.5, cy = 102.5, rOuter = 26.5, rInner = 13.8
                for i in 0..<10 {
                    let ang = -Double.pi / 2.0 + Double(i) * Double.pi / 5.0
                    let r = (i % 2 == 0) ? rOuter : rInner
                    let p = pt(cx + r * cos(ang), cy + r * sin(ang))
                    if i == 0 { star.move(to: p) } else { star.addLine(to: p) }
                }
                star.closeSubpath()
                ctx.fill(star, with: .color(starColor))
            }
        }
    }
}
