import Foundation
import Network

public struct DiscoveredApplePeer: Identifiable, Hashable {
    public let id: String
    public let displayName: String
    public let platform: AnythingPlatform
    public let endpointDescription: String
    public let endpoint: NWEndpoint
}

/// Native Apple Network.framework Bonjour browser & encrypted listener (`_anything._tcp`).
@MainActor
public final class AppleDiscoveryService: ObservableObject {
    @Published public var peers: [DiscoveredApplePeer] = []
    @Published public var listeningPort: UInt16 = AnythingWireConstants.defaultListenPort
    @Published public var statusText: String = "Ready on Wi-Fi"

    private var browser: NWBrowser?
    private var listener: NWListener?
    private let queue = DispatchQueue(label: "io.anything.network")

    public init() {}

    public func start(identity: DeviceIdentity, displayName: String) {
        startListener(identity: identity, displayName: displayName)
        startBrowser(localDeviceId: identity.deviceId)
    }

    public func refresh(localDeviceId: String) {
        browser?.cancel()
        startBrowser(localDeviceId: localDeviceId)
        statusText = "Refreshed nearby Bonjour discovery"
    }

    public func stop() {
        browser?.cancel()
        listener?.cancel()
    }

    private func startListener(identity: DeviceIdentity, displayName: String) {
        do {
            let params = NWParameters.tcp
            let l = try NWListener(using: params)
            let txt = NWTXTRecord([
                "v": "1",
                "id": identity.deviceId,
                "name": displayName,
                "plat": "ios",
                "fp": identity.fingerprintShort,
            ])
            l.service = NWListener.Service(
                name: "anything-\(String(identity.deviceId.prefix(8)))",
                type: AnythingWireConstants.mdnsServiceType,
                txtRecord: txt
            )
            l.stateUpdateHandler = { [weak self] state in
                Task { @MainActor in
                    if case .ready = state, let port = l.port?.rawValue {
                        self?.listeningPort = port
                        self?.statusText = "Listening on :\(port)"
                    }
                }
            }
            l.newConnectionHandler = { conn in
                conn.start(queue: self.queue)
            }
            l.start(queue: queue)
            self.listener = l
        } catch {
            statusText = "Listener failed: \(error.localizedDescription)"
        }
    }

    private func startBrowser(localDeviceId: String) {
        let descriptor = NWBrowser.Descriptor.bonjourWithTXTRecord(
            type: AnythingWireConstants.mdnsServiceType,
            domain: "local."
        )
        let b = NWBrowser(for: descriptor, using: .tcp)
        b.browseResultsChangedHandler = { [weak self] results, _ in
            var mapped: [DiscoveredApplePeer] = []
            for r in results {
                var id = UUID().uuidString
                var name = "Anything Device"
                var plat = AnythingPlatform.unknown
                if case let .bonjour(txt) = r.metadata {
                    if let dId = txt["id"], dId == localDeviceId { continue }
                    if let dId = txt["id"] { id = dId }
                    if let n = txt["name"] { name = n }
                    if let p = txt["plat"] { plat = AnythingPlatform(lossy: p) }
                }
                mapped.append(
                    DiscoveredApplePeer(
                        id: id,
                        displayName: name,
                        platform: plat,
                        endpointDescription: "\(r.endpoint)",
                        endpoint: r.endpoint
                    )
                )
            }
            Task { @MainActor in
                self?.peers = mapped
            }
        }
        b.start(queue: queue)
        self.browser = b
    }
}
