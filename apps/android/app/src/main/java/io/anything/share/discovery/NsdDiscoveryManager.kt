package io.anything.share.discovery

import android.content.Context
import android.net.nsd.NsdManager
import android.net.nsd.NsdServiceInfo
import android.net.wifi.WifiManager
import io.anything.share.protocol.AnythingWire
import io.anything.share.protocol.DeviceAnnouncement
import io.anything.share.protocol.Platform
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.serialization.Serializable
import kotlinx.serialization.encodeToString
import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.Inet4Address
import java.net.InetAddress
import java.net.NetworkInterface
import java.util.concurrent.ConcurrentHashMap
import kotlin.coroutines.resume

data class DiscoveredPeer(
    val deviceId: String,
    val displayName: String,
    val platform: Platform,
    val fingerprintShort: String,
    val endpoints: Set<String>,
    val relayUrl: String? = null,
    val trusted: Boolean = false,
    val lastSeenMs: Long,
    val sourceLabel: String,
)

@Serializable
private data class UdpBeaconPacket(
    val magic: String,
    val scope: String? = null,
    val announcement: DeviceAnnouncement,
    val addrs: List<String>,
)

class NsdDiscoveryManager(
    private val context: Context,
    @Volatile var localAnnouncement: DeviceAnnouncement,
) {
    private val nsdManager = context.getSystemService(Context.NSD_SERVICE) as? NsdManager
    private val wifiManager = context.applicationContext.getSystemService(Context.WIFI_SERVICE) as? WifiManager
    private var multicastLock: WifiManager.MulticastLock? = null

    private val peersMap = ConcurrentHashMap<String, DiscoveredPeer>()
    private val _peers = MutableStateFlow<List<DiscoveredPeer>>(emptyList())
    val peers: StateFlow<List<DiscoveredPeer>> = _peers

    private val resolveQueue = Channel<NsdServiceInfo>(Channel.UNLIMITED)
    private var registrationListener: NsdManager.RegistrationListener? = null
    private var discoveryListener: NsdManager.DiscoveryListener? = null
    private var udpJob: Job? = null
    private var resolveJob: Job? = null

    fun start(scope: CoroutineScope) {
        acquireMulticastLock()
        startSequentialResolver(scope)
        registerNsd()
        browseNsd()
        startUdpFallback(scope)
    }

    fun updateAnnouncement(ann: DeviceAnnouncement) {
        localAnnouncement = ann
        runCatching {
            registrationListener?.let { nsdManager?.unregisterService(it) }
        }
        registerNsd()
    }

    fun stop() {
        udpJob?.cancel()
        resolveJob?.cancel()
        try {
            registrationListener?.let { nsdManager?.unregisterService(it) }
        } catch (_: Exception) {}
        try {
            discoveryListener?.let { nsdManager?.stopServiceDiscovery(it) }
        } catch (_: Exception) {}
        try {
            if (multicastLock?.isHeld == true) multicastLock?.release()
        } catch (_: Exception) {}
    }

    fun refreshNow(scope: CoroutineScope) {
        scope.launch(Dispatchers.IO) {
            sendBeaconOnce()
        }
    }

    fun upsertPeer(
        deviceId: String,
        displayName: String,
        platform: Platform,
        fingerprintShort: String,
        addrs: List<String>,
        sourceLabel: String,
        relayUrl: String? = null,
        trusted: Boolean? = null,
    ) {
        if (deviceId == localAnnouncement.device_id) return
        val cleanAddrs = addrs.map { it.trim() }.filter { it.isNotEmpty() && !it.startsWith("169.254.") }
        val localPrefixes = localSubnetPrefixes()
        peersMap.compute(deviceId) { _, existing ->
            val merged = ((existing?.endpoints ?: emptySet()) + cleanAddrs)
                .sortedBy { addrRank(it, localPrefixes) }
                .toCollection(LinkedHashSet())
            DiscoveredPeer(
                deviceId = deviceId,
                displayName = displayName,
                platform = platform,
                fingerprintShort = fingerprintShort,
                endpoints = merged,
                relayUrl = relayUrl?.takeIf { it.isNotBlank() } ?: existing?.relayUrl,
                trusted = trusted ?: existing?.trusted ?: false,
                lastSeenMs = System.currentTimeMillis(),
                sourceLabel = existing?.sourceLabel ?: sourceLabel,
            )
        }
        emitPeers()
    }

    fun markTrusted(deviceId: String, trusted: Boolean) {
        peersMap.computeIfPresent(deviceId) { _, existing ->
            existing.copy(trusted = trusted)
        }
        emitPeers()
    }

    fun removePeer(deviceId: String) {
        peersMap.remove(deviceId)
        emitPeers()
    }

    private fun emitPeers() {
        _peers.value = peersMap.values.sortedWith(
            compareByDescending<DiscoveredPeer> { it.trusted }.thenBy { it.displayName }
        )
    }

    private fun startSequentialResolver(scope: CoroutineScope) {
        resolveJob = scope.launch(Dispatchers.IO) {
            val mgr = nsdManager ?: return@launch
            for (svc in resolveQueue) {
                runCatching {
                    val resolved = suspendCancellableCoroutine<NsdServiceInfo?> { cont ->
                        @Suppress("DEPRECATION")
                        mgr.resolveService(svc, object : NsdManager.ResolveListener {
                            override fun onResolveFailed(serviceInfo: NsdServiceInfo, errorCode: Int) {
                                if (cont.isActive) cont.resume(null)
                            }

                            override fun onServiceResolved(resolvedInfo: NsdServiceInfo) {
                                if (cont.isActive) cont.resume(resolvedInfo)
                            }
                        })
                    }
                    if (resolved != null) {
                        val attrs = resolved.attributes
                        val devId = attrs["id"]?.decodeToString()
                        val host = resolved.host?.hostAddress
                        val ipsTxt = attrs["ips"]?.decodeToString()
                            ?.split(',')
                            ?.map { it.trim() }
                            ?.filter { it.isNotEmpty() }
                            ?: emptyList()
                        val combined = (ipsTxt + listOfNotNull(host?.let { "$it:${resolved.port}" })).distinct()
                        if (devId != null && combined.isNotEmpty()) {
                            val name = attrs["name"]?.decodeToString() ?: resolved.serviceName
                            val plat = Platform.fromLossy(attrs["plat"]?.decodeToString())
                            val fp = attrs["fp"]?.decodeToString() ?: ""
                            upsertPeer(devId, name, plat, fp, combined, "NSD/mDNS")
                        }
                    }
                }
            }
        }
    }

    private fun acquireMulticastLock() {
        try {
            multicastLock = wifiManager?.createMulticastLock("anything_mdns_lock")?.apply {
                setReferenceCounted(true)
                acquire()
            }
        } catch (_: Exception) {}
    }

    private fun registerNsd() {
        val mgr = nsdManager ?: return
        val ann = localAnnouncement
        val info = NsdServiceInfo().apply {
            serviceName = "anything-${ann.device_id.take(8)}"
            serviceType = AnythingWire.MDNS_SERVICE_TYPE
            port = ann.listen_port
            setAttribute("v", AnythingWire.PROTOCOL_VERSION.toString())
            setAttribute("id", ann.device_id)
            setAttribute("name", ann.display_name)
            setAttribute("plat", ann.platform.name.lowercase())
            setAttribute("fp", ann.fingerprint_short)
        }
        val listener = object : NsdManager.RegistrationListener {
            override fun onServiceRegistered(serviceInfo: NsdServiceInfo) {}
            override fun onRegistrationFailed(serviceInfo: NsdServiceInfo, errorCode: Int) {}
            override fun onServiceUnregistered(serviceInfo: NsdServiceInfo) {}
            override fun onUnregistrationFailed(serviceInfo: NsdServiceInfo, errorCode: Int) {}
        }
        registrationListener = listener
        try {
            mgr.registerService(info, NsdManager.PROTOCOL_DNS_SD, listener)
        } catch (_: Exception) {}
    }

    private fun browseNsd() {
        val mgr = nsdManager ?: return
        val listener = object : NsdManager.DiscoveryListener {
            override fun onDiscoveryStarted(regType: String) {}
            override fun onServiceFound(service: NsdServiceInfo) {
                if (service.serviceType != AnythingWire.MDNS_SERVICE_TYPE && !service.serviceType.contains("_anything")) return
                resolveQueue.trySend(service)
            }
            override fun onServiceLost(service: NsdServiceInfo) {}
            override fun onDiscoveryStopped(serviceType: String) {}
            override fun onStartDiscoveryFailed(serviceType: String, errorCode: Int) {}
            override fun onStopDiscoveryFailed(serviceType: String, errorCode: Int) {}
        }
        discoveryListener = listener
        try {
            mgr.discoverServices(AnythingWire.MDNS_SERVICE_TYPE, NsdManager.PROTOCOL_DNS_SD, listener)
        } catch (_: Exception) {}
    }

    private fun startUdpFallback(scope: CoroutineScope) {
        udpJob = scope.launch(Dispatchers.IO) {
            val port = AnythingWire.DEFAULT_DISCOVERY_UDP_PORT
            launch {
                try {
                    DatagramSocket(port).use { rx ->
                        rx.broadcast = true
                        val buf = ByteArray(4096)
                        while (isActive) {
                            val pkt = DatagramPacket(buf, buf.size)
                            rx.receive(pkt)
                            val raw = String(pkt.data, 0, pkt.length, Charsets.UTF_8)
                            val decoded = runCatching {
                                AnythingWire.json.decodeFromString<UdpBeaconPacket>(raw)
                            }.getOrNull() ?: continue
                            if (decoded.magic != "ANY1_BEACON") continue
                            val srcAddr = "${pkt.address.hostAddress}:${decoded.announcement.listen_port}"
                            upsertPeer(
                                decoded.announcement.device_id,
                                decoded.announcement.display_name,
                                decoded.announcement.platform,
                                decoded.announcement.fingerprint_short,
                                decoded.addrs + srcAddr,
                                "UDP Beacon",
                            )
                        }
                    }
                } catch (_: Exception) {}
            }

            launch {
                while (isActive) {
                    sendBeaconOnce()
                    delay(2500)
                }
            }
        }
    }

    private fun sendBeaconOnce() {
        val port = AnythingWire.DEFAULT_DISCOVERY_UDP_PORT
        val ann = localAnnouncement
        val localAddrs = localIpv4Addresses(ann.listen_port)
        val packet = UdpBeaconPacket(
            magic = "ANY1_BEACON",
            announcement = ann,
            addrs = localAddrs,
        )
        val bytes = AnythingWire.json.encodeToString(packet).toByteArray(Charsets.UTF_8)
        runCatching {
            val bcastTargets = LinkedHashSet<InetAddress>()
            bcastTargets.add(InetAddress.getByName("255.255.255.255"))
            val ifaces = NetworkInterface.getNetworkInterfaces()
            while (ifaces != null && ifaces.hasMoreElements()) {
                val iface = ifaces.nextElement()
                if (iface.isLoopback || !iface.isUp) continue
                for (ia in iface.interfaceAddresses) {
                    if (ia.address is Inet4Address && !ia.address.isLinkLocalAddress) {
                        ia.broadcast?.let { bcastTargets.add(it) }
                    }
                }
            }
            DatagramSocket().use { tx ->
                tx.broadcast = true
                for (target in bcastTargets) {
                    runCatching { tx.send(DatagramPacket(bytes, bytes.size, target, port)) }
                }
            }
        }
    }

    companion object {
        private fun localSubnetPrefixes(): Set<String> {
            val out = LinkedHashSet<String>()
            runCatching {
                val ifaces = NetworkInterface.getNetworkInterfaces() ?: return@runCatching
                for (iface in ifaces) {
                    if (iface.isLoopback || !iface.isUp) continue
                    for (addr in iface.inetAddresses) {
                        if (addr is Inet4Address && !addr.isLoopbackAddress && !addr.isLinkLocalAddress) {
                            val parts = (addr.hostAddress ?: continue).split('.')
                            if (parts.size == 4) {
                                out.add("${parts[0]}.${parts[1]}.${parts[2]}.")
                            }
                        }
                    }
                }
            }
            return out
        }

        private fun addrRank(addr: String, localPrefixes: Set<String> = emptySet()): Int {
            val ip = addr.substringBeforeLast(':')
            if (localPrefixes.any { ip.startsWith(it) }) return 0
            return when {
                ip.startsWith("192.168.") || ip.startsWith("10.") -> 2
                ip.startsWith("172.") -> 3
                ip.startsWith("100.") -> 4
                else -> 6
            }
        }

        fun localIpv4Addresses(port: Int): List<String> {
            val prioritized = mutableListOf<Pair<Int, String>>()
            val prefixes = localSubnetPrefixes()
            runCatching {
                val ifaces = NetworkInterface.getNetworkInterfaces() ?: return@runCatching
                for (iface in ifaces) {
                    if (iface.isLoopback || !iface.isUp) continue
                    val nameLower = iface.name.lowercase()
                    val isWifiOrHotspot = nameLower.contains("wlan") || nameLower.contains("ap") || nameLower.contains("softap")
                    for (addr in iface.inetAddresses) {
                        if (addr is Inet4Address && !addr.isLoopbackAddress && !addr.isLinkLocalAddress) {
                            val host = addr.hostAddress ?: continue
                            val ep = "$host:$port"
                            val baseRank = if (isWifiOrHotspot) 0 else 10
                            prioritized.add((baseRank + addrRank(ep, prefixes)) to ep)
                        }
                    }
                }
            }
            return prioritized.sortedBy { it.first }.map { it.second }.distinct()
        }
    }
}
