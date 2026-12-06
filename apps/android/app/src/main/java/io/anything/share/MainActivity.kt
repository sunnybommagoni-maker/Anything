package io.anything.share

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowForward
import androidx.compose.material.icons.filled.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.anything.share.discovery.DiscoveredPeer
import io.anything.share.permissions.PermissionManager
import io.anything.share.protocol.PairingUriCodec
import io.anything.share.protocol.Platform
import io.anything.share.qr.CameraXQrScannerView
import io.anything.share.qr.QrCodeHelper

enum class AndroidTab(val label: String) {
    Home("Home"),
    Transfers("Transfers"),
    Devices("Devices"),
    History("History"),
    Settings("Settings"),
}

private val BgAlabaster = Color(0xFFFBF9FF)
private val LavenderTile = Color(0xFFF3EBFF)
private val LavenderPill = Color(0xFFEAD9FF)
private val VioletPrimary = Color(0xFF7A00D1)
private val VioletStart = Color(0xFF9B4DFF)
private val VioletEnd = Color(0xFF7A00D1)
private val StarLavender = Color(0xFFC788FF)
private val InkDark = Color(0xFF11131B)
private val MutedSlate = Color(0xFF6B7085)
private val GreenOnline = Color(0xFF22C55E)

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val app = application as AnythingApplication
        val openSend = intent?.getStringExtra("open_tab") == "send"
        setContent {
            AnythingAndroidTheme {
                AnythingMainScreen(app = app, startWithSendSheet = openSend)
            }
        }
    }
}

@Composable
fun AnythingAndroidTheme(content: @Composable () -> Unit) {
    val scheme = lightColorScheme(
        primary = VioletPrimary,
        background = BgAlabaster,
        surface = Color.White,
        surfaceVariant = LavenderTile,
        onBackground = InkDark,
        onSurface = InkDark,
    )
    MaterialTheme(colorScheme = scheme, content = content)
}

@Composable
fun AnythingLogoMark(size: Dp = 32.dp) {
    Canvas(modifier = Modifier.size(size)) {
        val w = this.size.width
        val h = this.size.height
        val r = w * 0.23f
        drawRoundRect(
            color = Color.White,
            cornerRadius = CornerRadius(r, r),
        )
        drawRoundRect(
            color = Color(0xFFE5D2FB),
            cornerRadius = CornerRadius(r, r),
            style = Stroke(width = (w * 0.03f).coerceAtLeast(1.5f)),
        )
        val sc = (minOf(w, h) * 0.80f) / 150f
        val ox = (w - 150f * sc) / 2f
        val oy = (h - 150f * sc) / 2f
        fun px(x: Float) = ox + x * sc
        fun py(y: Float) = oy + y * sc

        val aPath = Path().apply {
            moveTo(px(62f), py(6f))
            lineTo(px(87f), py(6f))
            lineTo(px(144f), py(143f))
            lineTo(px(121f), py(143f))
            lineTo(px(103f), py(101f))
            lineTo(px(114f), py(101f))
            lineTo(px(114f), py(87f))
            lineTo(px(100f), py(87f))
            lineTo(px(74.5f), py(24f))
            lineTo(px(49f), py(87f))
            lineTo(px(35f), py(87f))
            lineTo(px(35f), py(101f))
            lineTo(px(46f), py(101f))
            lineTo(px(28f), py(143f))
            lineTo(px(5f), py(143f))
            close()
        }
        drawPath(aPath, color = VioletPrimary)

        val starPath = Path().apply {
            val cx = 73.5
            val cy = 102.5
            val rOuter = 26.5
            val rInner = 13.8
            for (i in 0 until 10) {
                val ang = -kotlin.math.PI / 2.0 + i * kotlin.math.PI / 5.0
                val rad = if (i % 2 == 0) rOuter else rInner
                val sx = px((cx + rad * kotlin.math.cos(ang)).toFloat())
                val sy = py((cy + rad * kotlin.math.sin(ang)).toFloat())
                if (i == 0) moveTo(sx, sy) else lineTo(sx, sy)
            }
            close()
        }
        drawPath(starPath, color = StarLavender)
    }
}

@Composable
fun DeviceTrioIllustration() {
    Canvas(modifier = Modifier.size(width = 210.dp, height = 74.dp)) {
        val w = size.width
        val h = size.height
        drawCircle(
            color = VioletPrimary.copy(alpha = 0.08f),
            radius = h * 0.68f,
            center = Offset(w * 0.5f, h * 0.52f),
        )
        drawRoundRect(
            color = LavenderTile,
            topLeft = Offset(w * 0.30f, h * 0.14f),
            size = Size(w * 0.40f, h * 0.68f),
            cornerRadius = CornerRadius(14f, 14f),
        )
        drawRoundRect(
            color = VioletPrimary,
            topLeft = Offset(w * 0.30f, h * 0.14f),
            size = Size(w * 0.40f, h * 0.68f),
            cornerRadius = CornerRadius(14f, 14f),
            style = Stroke(width = 5f),
        )
        drawLine(
            color = VioletPrimary,
            start = Offset(w * 0.24f, h * 0.85f),
            end = Offset(w * 0.76f, h * 0.85f),
            strokeWidth = 7f,
            cap = StrokeCap.Round,
        )
        drawRoundRect(
            color = BgAlabaster,
            topLeft = Offset(w * 0.16f, h * 0.36f),
            size = Size(w * 0.14f, h * 0.54f),
            cornerRadius = CornerRadius(11f, 11f),
        )
        drawRoundRect(
            color = VioletPrimary,
            topLeft = Offset(w * 0.16f, h * 0.36f),
            size = Size(w * 0.14f, h * 0.54f),
            cornerRadius = CornerRadius(11f, 11f),
            style = Stroke(width = 4.5f),
        )
        drawRoundRect(
            color = BgAlabaster,
            topLeft = Offset(w * 0.70f, h * 0.30f),
            size = Size(w * 0.17f, h * 0.60f),
            cornerRadius = CornerRadius(12f, 12f),
        )
        drawRoundRect(
            color = VioletPrimary,
            topLeft = Offset(w * 0.70f, h * 0.30f),
            size = Size(w * 0.17f, h * 0.60f),
            cornerRadius = CornerRadius(12f, 12f),
            style = Stroke(width = 4.5f),
        )
    }
}

private fun formatBytesSimple(b: Long): String = when {
    b < 1024L -> "$b B"
    b < 1024L * 1024L -> "%.1f KB".format(b / 1024.0)
    b < 1024L * 1024L * 1024L -> "%.1f MB".format(b / (1024.0 * 1024.0))
    else -> "%.2f GB".format(b / (1024.0 * 1024.0 * 1024.0))
}

private fun formatSpeedSimple(bps: Double): String = when {
    bps <= 0.0 -> ""
    bps < 1024.0 -> "${bps.toInt()} B/s"
    bps < 1024.0 * 1024.0 -> "%.1f KB/s".format(bps / 1024.0)
    else -> "%.1f MB/s".format(bps / (1024.0 * 1024.0))
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun AnythingMainScreen(app: AnythingApplication, startWithSendSheet: Boolean) {
    val context = LocalContext.current
    var currentTab by remember { mutableStateOf(AndroidTab.Home) }
    var permStatus by remember { mutableStateOf(PermissionManager.inspect(context)) }
    val peers by app.peers.collectAsState()
    val stagedUris by app.sharedUris.collectAsState()
    val sharedTextVal by app.sharedText.collectAsState()
    val transfersList by app.transfers.collectAsState()
    val pendingOffers by app.pendingOffers.collectAsState()
    val history by app.history.collectAsState()
    val clipboardList by app.clipboardItems.collectAsState()
    val alertsList by app.alerts.collectAsState()
    val statusMsg by app.statusMessage.collectAsState()
    val boundPort by app.boundPort.collectAsState()

    val savedName by app.deviceName.collectAsState()
    val savedRelay by app.relayUrl.collectAsState()
    val savedSignaling by app.signalingUrl.collectAsState()
    val savedAutoAccept by app.autoAcceptTrusted.collectAsState()

    var draftName by remember(savedName) { mutableStateOf(savedName) }
    var draftRelay by remember(savedRelay) { mutableStateOf(savedRelay) }
    var draftSig by remember(savedSignaling) { mutableStateOf(savedSignaling) }
    var draftAutoAccept by remember(savedAutoAccept) { mutableStateOf(savedAutoAccept) }

    var selectedPeer by remember { mutableStateOf<DiscoveredPeer?>(null) }
    var showSendSheet by remember { mutableStateOf(startWithSendSheet) }
    var showReceiveSheet by remember { mutableStateOf(false) }
    var showConnectDialog by remember { mutableStateOf(false) }
    var showAlertsDialog by remember { mutableStateOf(false) }

    var codeOrUriInput by remember { mutableStateOf("") }
    var manualAddrInput by remember { mutableStateOf("") }
    var manualNameInput by remember { mutableStateOf("") }
    var manualPlatform by remember { mutableStateOf(Platform.WINDOWS) }
    var clipDraft by remember(sharedTextVal) { mutableStateOf(sharedTextVal ?: "") }
    var qrPayload by remember { mutableStateOf(app.issueQrUri()) }
    var remoteTestStatus by remember { mutableStateOf<String?>(null) }
    var testingRemote by remember { mutableStateOf(false) }

    val permLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.RequestMultiplePermissions()
    ) {
        permStatus = PermissionManager.inspect(context)
    }

    val filePicker = rememberLauncherForActivityResult(
        ActivityResultContracts.OpenMultipleDocuments()
    ) { uris ->
        if (uris.isNotEmpty()) {
            app.enqueueSharedUris(uris)
            showSendSheet = true
        }
    }

    val folderPicker = rememberLauncherForActivityResult(
        ActivityResultContracts.OpenDocumentTree()
    ) { treeUri ->
        if (treeUri != null) {
            app.enqueueSharedUris(listOf(treeUri))
            showSendSheet = true
        }
    }

    val firstPendingOffer = pendingOffers.firstOrNull()

    Scaffold(
        containerColor = BgAlabaster,
        topBar = {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .background(Color.White.copy(alpha = 0.8f))
                    .statusBarsPadding()
                    .padding(horizontal = 18.dp, vertical = 12.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                    AnythingLogoMark(size = 32.dp)
                    Text("Anything", fontWeight = FontWeight.Bold, fontSize = 20.sp, color = InkDark)
                }
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                    IconButton(onClick = { showConnectDialog = true }) {
                        Icon(Icons.Default.QrCodeScanner, contentDescription = "Scan QR or Connect", tint = InkDark)
                    }
                    IconButton(onClick = { showAlertsDialog = true }) {
                        BadgedBox(
                            badge = {
                                val count = pendingOffers.size + alertsList.size.coerceAtMost(9)
                                if (pendingOffers.isNotEmpty() || count > 0) {
                                    Badge { Text("${if (pendingOffers.isNotEmpty()) pendingOffers.size else alertsList.size}") }
                                }
                            }
                        ) {
                            Icon(Icons.Default.NotificationsNone, contentDescription = "Alerts", tint = InkDark)
                        }
                    }
                }
            }
        },
        bottomBar = {
            NavigationBar(containerColor = Color.White, tonalElevation = 4.dp) {
                listOf(
                    AndroidTab.Home to Icons.Default.Home,
                    AndroidTab.Transfers to Icons.Default.SwapVert,
                    AndroidTab.Devices to Icons.Default.Devices,
                    AndroidTab.History to Icons.Default.History,
                    AndroidTab.Settings to Icons.Default.Settings,
                ).forEach { (tab, icon) ->
                    NavigationBarItem(
                        selected = currentTab == tab,
                        onClick = { currentTab = tab },
                        colors = NavigationBarItemDefaults.colors(
                            indicatorColor = LavenderPill,
                            selectedIconColor = VioletPrimary,
                            selectedTextColor = VioletPrimary,
                        ),
                        icon = { Icon(icon, contentDescription = tab.label) },
                        label = { Text(tab.label, fontSize = 11.sp) },
                    )
                }
            }
        }
    ) { pad ->
        Column(
            modifier = Modifier
                .padding(pad)
                .fillMaxSize()
                .background(
                    Brush.verticalGradient(
                        listOf(LavenderPill.copy(alpha = 0.55f), BgAlabaster, BgAlabaster)
                    )
                )
                .padding(horizontal = 16.dp, vertical = 10.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            if (!permStatus.discoveryGranted || !permStatus.notificationsGranted) {
                Surface(
                    shape = RoundedCornerShape(14.dp),
                    color = LavenderTile,
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Row(
                        modifier = Modifier.padding(12.dp),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text("Allow nearby & notification access", fontSize = 12.5.sp, modifier = Modifier.weight(1f))
                        TextButton(onClick = { permLauncher.launch(PermissionManager.allRuntimePermissions()) }) {
                            Text("Grant", fontWeight = FontWeight.Bold)
                        }
                    }
                }
            }

            when (currentTab) {
                AndroidTab.Home -> {
                    Column(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalAlignment = Alignment.CenterHorizontally,
                    ) {
                        Text("Share anything.", fontSize = 24.sp, fontWeight = FontWeight.ExtraBold, color = InkDark)
                        Text("With any device.", fontSize = 14.sp, color = MutedSlate)
                        Spacer(Modifier.height(8.dp))
                        DeviceTrioIllustration()
                    }

                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        Box(
                            modifier = Modifier
                                .weight(1f)
                                .clip(RoundedCornerShape(18.dp))
                                .background(Brush.linearGradient(listOf(VioletStart, VioletEnd)))
                                .clickable { showSendSheet = true }
                                .padding(16.dp),
                        ) {
                            Column(
                                modifier = Modifier.fillMaxWidth(),
                                horizontalAlignment = Alignment.CenterHorizontally,
                                verticalArrangement = Arrangement.spacedBy(6.dp),
                            ) {
                                Icon(Icons.Default.FileUpload, contentDescription = null, tint = Color.White, modifier = Modifier.size(26.dp))
                                Text("Send", color = Color.White, fontWeight = FontWeight.Bold, fontSize = 17.sp)
                                Text("Share files or folders", color = Color.White.copy(alpha = 0.88f), fontSize = 11.5.sp, textAlign = TextAlign.Center)
                            }
                        }

                        Surface(
                            modifier = Modifier
                                .weight(1f)
                                .clip(RoundedCornerShape(18.dp))
                                .border(1.dp, Color(0xFFE5D2FB), RoundedCornerShape(18.dp))
                                .clickable {
                                    qrPayload = app.issueQrUri()
                                    showReceiveSheet = true
                                },
                            color = Color.White,
                            shadowElevation = 2.dp,
                        ) {
                            Column(
                                modifier = Modifier.padding(16.dp),
                                horizontalAlignment = Alignment.CenterHorizontally,
                                verticalArrangement = Arrangement.spacedBy(6.dp),
                            ) {
                                Icon(Icons.Default.FileDownload, contentDescription = null, tint = VioletPrimary, modifier = Modifier.size(26.dp))
                                Text("Receive", color = InkDark, fontWeight = FontWeight.Bold, fontSize = 17.sp)
                                Text("Get files from other devices", color = MutedSlate, fontSize = 11.5.sp, textAlign = TextAlign.Center)
                            }
                        }
                    }

                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                            Icon(Icons.Default.Sensors, contentDescription = null, tint = InkDark, modifier = Modifier.size(18.dp))
                            Text("Nearby Devices", fontWeight = FontWeight.Bold, fontSize = 15.5.sp)
                        }
                        TextButton(onClick = { app.refreshDiscovery() }) {
                            Icon(Icons.Default.Refresh, contentDescription = null, modifier = Modifier.size(16.dp))
                            Spacer(Modifier.width(4.dp))
                            Text("Refresh", fontWeight = FontWeight.SemiBold)
                        }
                    }

                    Surface(
                        shape = RoundedCornerShape(16.dp),
                        color = Color.White,
                        border = androidx.compose.foundation.BorderStroke(1.dp, Color(0xFFE5D2FB)),
                        modifier = Modifier.weight(1f).fillMaxWidth(),
                    ) {
                        if (peers.isEmpty()) {
                            Box(Modifier.fillMaxSize().padding(18.dp), contentAlignment = Alignment.Center) {
                                Text(
                                    "$statusMsg\nTap QR scanner above to pair or connect remotely.",
                                    color = MutedSlate,
                                    fontSize = 13.sp,
                                    textAlign = TextAlign.Center,
                                )
                            }
                        } else {
                            LazyColumn(
                                contentPadding = PaddingValues(10.dp),
                                verticalArrangement = Arrangement.spacedBy(6.dp),
                            ) {
                                items(peers, key = { it.deviceId }) { peer ->
                                    NearbyDeviceListRow(peer = peer) {
                                        selectedPeer = peer
                                        showSendSheet = true
                                    }
                                }
                            }
                        }
                    }

                    Box(
                        modifier = Modifier
                            .fillMaxWidth()
                            .clip(RoundedCornerShape(16.dp))
                            .clickable { filePicker.launch(arrayOf("*/*")) }
                            .padding(2.dp)
                    ) {
                        Canvas(modifier = Modifier.matchParentSize()) {
                            drawRoundRect(
                                color = StarLavender.copy(alpha = 0.65f),
                                cornerRadius = CornerRadius(40f, 40f),
                                style = Stroke(
                                    width = 3f,
                                    pathEffect = PathEffect.dashPathEffect(floatArrayOf(14f, 10f), 0f),
                                ),
                            )
                        }
                        Column(
                            modifier = Modifier.fillMaxWidth().padding(vertical = 14.dp, horizontal = 16.dp),
                            horizontalAlignment = Alignment.CenterHorizontally,
                            verticalArrangement = Arrangement.spacedBy(4.dp),
                        ) {
                            Icon(Icons.Default.FolderOpen, contentDescription = null, tint = VioletPrimary, modifier = Modifier.size(26.dp))
                            Text("Tap to select files", fontWeight = FontWeight.Bold, fontSize = 14.sp, color = InkDark)
                            Text("or share from any app", fontSize = 11.5.sp, color = MutedSlate)
                        }
                    }
                }

                AndroidTab.Transfers -> {
                    Text("Transfers (${transfersList.size})", fontWeight = FontWeight.Bold, fontSize = 19.sp)
                    LazyColumn(
                        modifier = Modifier.weight(1f),
                        verticalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        if (transfersList.isEmpty()) {
                            item {
                                Surface(shape = RoundedCornerShape(14.dp), color = Color.White, modifier = Modifier.fillMaxWidth()) {
                                    Text("No transfers yet. Send or Receive files to monitor progress here.", modifier = Modifier.padding(16.dp), color = MutedSlate)
                                }
                            }
                        }
                        items(transfersList, key = { it.transferId }) { tx ->
                            val frac = if (tx.totalBytes > 0) tx.bytesTransferred.toFloat() / tx.totalBytes.toFloat() else if (tx.state == "Completed") 1f else 0f
                            ElevatedCard(modifier = Modifier.fillMaxWidth(), colors = CardDefaults.elevatedCardColors(containerColor = Color.White)) {
                                Column(Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                                    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                                        Text(tx.title, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
                                        Text(tx.state, color = if (tx.state == "Failed") Color(0xFFDC2626) else VioletPrimary, fontWeight = FontWeight.SemiBold, fontSize = 12.sp)
                                    }
                                    Text("${if (tx.isSent) "To" else "From"} ${tx.peerName}", fontSize = 12.sp, color = MutedSlate)
                                    LinearProgressIndicator(progress = { frac.coerceIn(0f, 1f) }, modifier = Modifier.fillMaxWidth())
                                    tx.error?.let { Text(it, fontSize = 12.sp, color = Color(0xFFDC2626)) }
                                    Row(horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
                                        val speedLabel = formatSpeedSimple(tx.speedBps)
                                        val detail = if (speedLabel.isNotEmpty() && tx.state == "Active") {
                                            "${formatBytesSimple(tx.bytesTransferred)} / ${formatBytesSimple(tx.totalBytes)} · $speedLabel"
                                        } else {
                                            "${formatBytesSimple(tx.bytesTransferred)} / ${formatBytesSimple(tx.totalBytes)}"
                                        }
                                        Text(detail, style = MaterialTheme.typography.bodySmall)
                                        Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                                            if (tx.state == "Active" && tx.isSent) {
                                                TextButton(onClick = { app.pauseTransfer(tx.transferId) }) { Text("Cancel") }
                                            }
                                            if (tx.state == "Failed" && tx.isSent && tx.targetPeer != null && tx.uris.isNotEmpty()) {
                                                TextButton(onClick = { app.retryTransfer(tx) }) { Text("Retry") }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        if (clipboardList.isNotEmpty()) {
                            item {
                                Text("Shared Text & Links", fontWeight = FontWeight.Bold, fontSize = 16.sp, modifier = Modifier.padding(top = 6.dp))
                            }
                            items(clipboardList, key = { it.id }) { clip ->
                                Surface(shape = RoundedCornerShape(12.dp), color = Color.White, modifier = Modifier.fillMaxWidth()) {
                                    Row(Modifier.padding(12.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.SpaceBetween) {
                                        Column(Modifier.weight(1f)) {
                                            Text(clip.text, fontSize = 13.sp)
                                            Text("${if (clip.isSent) "To" else "From"} ${clip.peerName}", fontSize = 11.5.sp, color = MutedSlate)
                                        }
                                        TextButton(onClick = {
                                            val cm = context.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
                                            cm.setPrimaryClip(ClipData.newPlainText("Anything", clip.text))
                                            app.statusMessage.value = "Copied snippet"
                                        }) { Text("Copy") }
                                    }
                                }
                            }
                        }
                    }
                }

                AndroidTab.Devices -> {
                    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
                        Text("Devices (${peers.size})", fontWeight = FontWeight.Bold, fontSize = 19.sp)
                        Row {
                            IconButton(onClick = { app.refreshDiscovery() }) {
                                Icon(Icons.Default.Refresh, contentDescription = "Refresh")
                            }
                            Button(onClick = { showConnectDialog = true }) { Text("Connect / Pair") }
                        }
                    }
                    LazyColumn(
                        modifier = Modifier.weight(1f),
                        verticalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        items(peers, key = { it.deviceId }) { peer ->
                            Surface(
                                shape = RoundedCornerShape(14.dp),
                                color = Color.White,
                                border = androidx.compose.foundation.BorderStroke(1.dp, Color(0xFFE5D2FB)),
                            ) {
                                Column(Modifier.padding(10.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                                    NearbyDeviceListRow(peer = peer) {
                                        selectedPeer = peer
                                        showSendSheet = true
                                    }
                                    Text(
                                        "${peer.sourceLabel} · ${peer.endpoints.firstOrNull() ?: if (peer.relayUrl != null) "Relay tunnel" else "Trusted"}",
                                        fontSize = 11.5.sp,
                                        color = MutedSlate,
                                        modifier = Modifier.padding(horizontal = 6.dp),
                                    )
                                    Row(horizontalArrangement = Arrangement.spacedBy(6.dp), modifier = Modifier.fillMaxWidth()) {
                                        TextButton(onClick = { app.pingPeer(peer) {} }) { Text("Ping") }
                                        if (!peer.trusted) {
                                            TextButton(onClick = { app.trustPeer(peer) {} }) { Text("Trust") }
                                        } else {
                                            val trustedRecord = app.trustStore.get(peer.deviceId)
                                            TextButton(onClick = {
                                                app.togglePeerAutoAccept(peer.deviceId, !(trustedRecord?.auto_accept_transfers ?: false))
                                            }) {
                                                Text(if (trustedRecord?.auto_accept_transfers == true) "Auto-Accept: ON" else "Auto-Accept: OFF")
                                            }
                                            TextButton(onClick = { app.revokeTrust(peer.deviceId) }) { Text("Revoke") }
                                        }
                                        TextButton(onClick = { app.forgetPeer(peer.deviceId) }) { Text("Forget") }
                                    }
                                }
                            }
                        }
                    }
                }

                AndroidTab.History -> {
                    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
                        Text("History (${history.size})", fontWeight = FontWeight.Bold, fontSize = 19.sp)
                        if (history.isNotEmpty()) {
                            TextButton(onClick = { app.clearHistory() }) { Text("Clear") }
                        }
                    }
                    LazyColumn(
                        modifier = Modifier.weight(1f),
                        verticalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        items(history, key = { "${it.id}-${it.timestampMs}" }) { item ->
                            ElevatedCard(modifier = Modifier.fillMaxWidth(), colors = CardDefaults.elevatedCardColors(containerColor = Color.White)) {
                                Column(Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                                    Text(item.title, fontWeight = FontWeight.SemiBold)
                                    Text("${if (item.isSent) "Sent to" else "From"} ${item.peerName} · ${formatBytesSimple(item.totalBytes)} · ${item.status}", color = MutedSlate, fontSize = 12.5.sp)
                                    item.savedLocation?.let { Text("Saved: $it", color = VioletPrimary, fontSize = 11.5.sp) }
                                }
                            }
                        }
                    }
                }

                AndroidTab.Settings -> {
                    Column(
                        modifier = Modifier.weight(1f).verticalScroll(rememberScrollState()),
                        verticalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        Text("Settings", fontWeight = FontWeight.Bold, fontSize = 19.sp)
                        OutlinedTextField(
                            value = draftName,
                            onValueChange = { draftName = it },
                            label = { Text("Device Name") },
                            modifier = Modifier.fillMaxWidth(),
                        )
                        OutlinedTextField(
                            value = draftRelay,
                            onValueChange = { draftRelay = it },
                            label = { Text("Long-Distance Relay Server URL (optional)") },
                            placeholder = { Text("ws://YOUR-PC-IP:48722") },
                            modifier = Modifier.fillMaxWidth(),
                        )
                        OutlinedTextField(
                            value = draftSig,
                            onValueChange = { draftSig = it },
                            label = { Text("Long-Distance Code Server URL (optional)") },
                            placeholder = { Text("ws://YOUR-PC-IP:48723") },
                            modifier = Modifier.fillMaxWidth(),
                        )
                        Row(
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            OutlinedButton(
                                enabled = !testingRemote,
                                onClick = {
                                    testingRemote = true
                                    remoteTestStatus = null
                                    app.testRemoteConnection(draftRelay, draftSig) { res ->
                                        testingRemote = false
                                        remoteTestStatus = res.getOrElse { "Failed: ${it.message}" }
                                    }
                                },
                            ) {
                                Text(if (testingRemote) "Testing..." else "Test Connection")
                            }
                            remoteTestStatus?.let { msg ->
                                Text(msg, fontSize = 12.sp, color = MutedSlate, modifier = Modifier.weight(1f))
                            }
                        }
                        Row(
                            Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.SpaceBetween,
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Text("Auto-accept from trusted devices", fontSize = 13.5.sp, modifier = Modifier.weight(1f))
                            Switch(checked = draftAutoAccept, onCheckedChange = { draftAutoAccept = it })
                        }
                        Button(
                            onClick = { app.saveSettings(draftName, draftRelay, draftSig, draftAutoAccept) },
                            modifier = Modifier.fillMaxWidth(),
                        ) {
                            Text("Save & Apply Settings")
                        }
                        Text("Listen Port: $boundPort · Saved to Downloads/Anything", fontFamily = FontFamily.Monospace, fontSize = 12.sp)
                        Text("Device ID: ${app.identity.deviceId}", fontFamily = FontFamily.Monospace, fontSize = 11.5.sp)
                        Text("Fingerprint: ${app.identity.fingerprintShort}", fontFamily = FontFamily.Monospace, fontSize = 11.5.sp)
                        Text(
                            "Security: Ed25519 + X25519 + ChaCha20-Poly1305 AEAD + BLAKE3 chunk integrity. Uses MediaStore Scoped Storage and Foreground Transfer Service.",
                            fontSize = 12.sp,
                            color = MutedSlate,
                        )
                        Text(
                            "Anything v0.1.0 · Created & signed by Yaswanth.B · MIT License",
                            fontSize = 12.sp,
                            fontWeight = FontWeight.Medium,
                            color = VioletPrimary,
                        )
                    }
                }
            }
        }
    }

    if (showSendSheet) {
        ModalBottomSheet(onDismissRequest = { showSendSheet = false }, containerColor = Color.White) {
            Column(Modifier.padding(18.dp).verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                Text("Send Files, Folders, or Text", fontWeight = FontWeight.Bold, fontSize = 18.sp)
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Button(onClick = { filePicker.launch(arrayOf("*/*")) }) { Text("Pick Files") }
                    OutlinedButton(onClick = { folderPicker.launch(null) }) { Text("Pick Folder") }
                    if (stagedUris.isNotEmpty()) {
                        TextButton(onClick = { app.sharedUris.value = emptyList() }) { Text("Clear (${stagedUris.size})") }
                    }
                }
                Text("Selected items: ${stagedUris.size}", fontWeight = FontWeight.Medium)
                Text("Select recipient:", fontWeight = FontWeight.Medium)
                if (peers.isEmpty()) {
                    Text("No peers discovered yet. Use QR scanner / Connect to pair.", fontSize = 12.5.sp, color = MutedSlate)
                }
                peers.forEach { p ->
                    val isSel = selectedPeer?.deviceId == p.deviceId
                    Surface(
                        shape = RoundedCornerShape(12.dp),
                        color = if (isSel) LavenderTile else BgAlabaster,
                        modifier = Modifier.fillMaxWidth().clickable { selectedPeer = p },
                    ) {
                        Row(Modifier.padding(12.dp), horizontalArrangement = Arrangement.SpaceBetween) {
                            Text(p.displayName, fontWeight = FontWeight.SemiBold)
                            Text(p.platform.name, fontSize = 12.sp, color = MutedSlate)
                        }
                    }
                }
                Button(
                    enabled = selectedPeer != null && stagedUris.isNotEmpty(),
                    onClick = {
                        selectedPeer?.let { p ->
                            app.sendUrisToPeer(p, stagedUris)
                            app.sharedUris.value = emptyList()
                            showSendSheet = false
                            currentTab = AndroidTab.Transfers
                        }
                    },
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Text("Start Encrypted Transfer")
                }

                HorizontalDivider()
                Text("Or Send Quick Text Snippet", fontWeight = FontWeight.Medium)
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                    OutlinedTextField(
                        value = clipDraft,
                        onValueChange = { clipDraft = it },
                        placeholder = { Text("Paste text or link...") },
                        modifier = Modifier.weight(1f),
                    )
                    OutlinedButton(
                        enabled = selectedPeer != null && clipDraft.isNotBlank(),
                        onClick = {
                            selectedPeer?.let { p ->
                                app.sendClipboardToPeer(p, clipDraft) { res ->
                                    if (res.isSuccess) clipDraft = ""
                                }
                            }
                        }
                    ) { Text("Push") }
                }
                Spacer(Modifier.height(14.dp))
            }
        }
    }

    if (showReceiveSheet) {
        ModalBottomSheet(onDismissRequest = { showReceiveSheet = false }, containerColor = Color.White) {
            Column(
                Modifier.padding(18.dp).fillMaxWidth().verticalScroll(rememberScrollState()),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                Text("Receive & Show Pairing QR", fontWeight = FontWeight.Bold, fontSize = 18.sp)
                val uri = remember(qrPayload) { PairingUriCodec.renderUri(qrPayload) }
                val bmp = remember(uri) { QrCodeHelper.renderQrBitmap(uri, 380) }
                Image(bitmap = bmp.asImageBitmap(), contentDescription = "QR Pairing Code", modifier = Modifier.size(190.dp))
                Text(qrPayload.short_code, fontFamily = FontFamily.Monospace, fontWeight = FontWeight.Bold, fontSize = 18.sp)
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    OutlinedButton(onClick = { qrPayload = app.issueQrUri() }) { Text("Refresh Code") }
                    OutlinedButton(onClick = {
                        val shareIntent = Intent(Intent.ACTION_SEND).apply {
                            type = "text/plain"
                            putExtra(Intent.EXTRA_TEXT, uri)
                        }
                        context.startActivity(Intent.createChooser(shareIntent, "Share Anything Pairing Link"))
                    }) { Text("Share URI") }
                }

                pendingOffers.forEach { pending ->
                    Surface(shape = RoundedCornerShape(14.dp), color = LavenderTile, modifier = Modifier.fillMaxWidth()) {
                        Column(Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                            Text("Incoming from ${pending.offer.sender_name} · SAS ${pending.sasCode}", fontWeight = FontWeight.SemiBold)
                            Text("${pending.offer.items.size} item(s) · ${formatBytesSimple(pending.offer.total_bytes)}", fontSize = 12.5.sp)
                            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                OutlinedButton(onClick = { app.decideIncoming(pending.offer.transfer_id, false) }) { Text("Reject") }
                                Button(onClick = {
                                    app.decideIncoming(pending.offer.transfer_id, true)
                                    showReceiveSheet = false
                                    currentTab = AndroidTab.Transfers
                                }) { Text("Accept") }
                            }
                        }
                    }
                }
                Spacer(Modifier.height(14.dp))
            }
        }
    }

    if (firstPendingOffer != null) {
        AlertDialog(
            onDismissRequest = {},
            title = { Text("Incoming Transfer Request") },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text(
                        "${firstPendingOffer.offer.sender_name} wants to send ${firstPendingOffer.offer.items.size} item(s) (${formatBytesSimple(firstPendingOffer.offer.total_bytes)})",
                        fontWeight = FontWeight.SemiBold,
                    )
                    Text(
                        "Verify Code (SAS): ${firstPendingOffer.sasCode}",
                        fontFamily = FontFamily.Monospace,
                        fontSize = 12.sp,
                        color = VioletPrimary,
                    )
                    firstPendingOffer.offer.items.take(4).forEach { item ->
                        Text("• ${item.relative_path} (${formatBytesSimple(item.size_bytes)})", fontSize = 12.sp, color = MutedSlate)
                    }
                    if (firstPendingOffer.offer.items.size > 4) {
                        Text("+ ${firstPendingOffer.offer.items.size - 4} more item(s)", fontSize = 12.sp, color = MutedSlate)
                    }
                }
            },
            dismissButton = {
                OutlinedButton(onClick = { app.decideIncoming(firstPendingOffer.offer.transfer_id, false) }) {
                    Text("Decline")
                }
            },
            confirmButton = {
                Button(onClick = {
                    app.decideIncoming(firstPendingOffer.offer.transfer_id, true)
                    showReceiveSheet = false
                    currentTab = AndroidTab.Transfers
                }) {
                    Text("Accept & Save")
                }
            },
        )
    }

    if (showConnectDialog) {
        AlertDialog(
            onDismissRequest = { showConnectDialog = false },
            title = { Text("Connect to Device") },
            text = {
                Column(
                    modifier = Modifier.verticalScroll(rememberScrollState()),
                    verticalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    if (permStatus.cameraGranted) {
                        CameraXQrScannerView(
                            modifier = Modifier.fillMaxWidth().height(200.dp).clip(RoundedCornerShape(12.dp)),
                            onQrDetected = { decoded ->
                                app.pairWithCodeOrUri(decoded) { res ->
                                    res.onSuccess { p ->
                                        showConnectDialog = false
                                        app.statusMessage.value = "Paired with ${p.display_name}"
                                    }
                                }
                            }
                        )
                    } else {
                        Button(onClick = { permLauncher.launch(PermissionManager.allRuntimePermissions()) }) {
                            Text("Enable Camera to Scan QR")
                        }
                    }
                    OutlinedTextField(
                        value = codeOrUriInput,
                        onValueChange = { codeOrUriInput = it },
                        label = { Text("Paste Short Code (ANY-...) or QR Link") },
                        modifier = Modifier.fillMaxWidth(),
                    )
                    Button(
                        enabled = codeOrUriInput.isNotBlank(),
                        onClick = {
                            app.pairWithCodeOrUri(codeOrUriInput) { res ->
                                res.onSuccess { p ->
                                    codeOrUriInput = ""
                                    showConnectDialog = false
                                    app.statusMessage.value = "Paired with ${p.display_name}"
                                }
                            }
                        },
                        modifier = Modifier.fillMaxWidth(),
                    ) { Text("Connect by Code") }

                    HorizontalDivider()
                    OutlinedTextField(
                        value = manualAddrInput,
                        onValueChange = { manualAddrInput = it },
                        label = { Text("Or Wi-Fi IP Address (e.g. 192.168.1.10)") },
                        modifier = Modifier.fillMaxWidth(),
                    )
                    OutlinedTextField(
                        value = manualNameInput,
                        onValueChange = { manualNameInput = it },
                        label = { Text("Device Name (optional)") },
                        modifier = Modifier.fillMaxWidth(),
                    )
                    Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        listOf(Platform.WINDOWS to "Win", Platform.ANDROID to "Android", Platform.MACOS to "Mac", Platform.LINUX to "Linux").forEach { (plat, lbl) ->
                            FilterChip(
                                selected = manualPlatform == plat,
                                onClick = { manualPlatform = plat },
                                label = { Text(lbl, fontSize = 11.5.sp) },
                            )
                        }
                    }
                    OutlinedButton(
                        enabled = manualAddrInput.isNotBlank(),
                        onClick = {
                            app.addManualPeer(manualAddrInput, manualNameInput, manualPlatform)
                            manualAddrInput = ""
                            manualNameInput = ""
                            showConnectDialog = false
                        },
                        modifier = Modifier.fillMaxWidth(),
                    ) { Text("Add by IP") }
                }
            },
            confirmButton = {
                TextButton(onClick = { showConnectDialog = false }) { Text("Close") }
            }
        )
    }

    if (showAlertsDialog) {
        AlertDialog(
            onDismissRequest = { showAlertsDialog = false },
            title = { Text("Alerts & Activity") },
            text = {
                Column(
                    modifier = Modifier.verticalScroll(rememberScrollState()),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    if (pendingOffers.isNotEmpty()) {
                        Button(onClick = { showAlertsDialog = false; showReceiveSheet = true }) {
                            Text("Review ${pendingOffers.size} Pending Transfer(s)")
                        }
                    }
                    if (alertsList.isEmpty()) {
                        Text("No alerts yet.", color = MutedSlate)
                    } else {
                        alertsList.forEach { msg ->
                            Surface(shape = RoundedCornerShape(10.dp), color = BgAlabaster, modifier = Modifier.fillMaxWidth()) {
                                Text(msg, modifier = Modifier.padding(10.dp), fontSize = 12.5.sp)
                            }
                        }
                    }
                }
            },
            confirmButton = {
                TextButton(onClick = { showAlertsDialog = false }) { Text("Close") }
            }
        )
    }
}

@Composable
private fun NearbyDeviceListRow(peer: DiscoveredPeer, onSendClick: () -> Unit) {
    val icon = when (peer.platform) {
        Platform.ANDROID, Platform.IOS -> Icons.Default.Smartphone
        Platform.WINDOWS, Platform.MACOS, Platform.LINUX -> Icons.Default.Laptop
        else -> Icons.Default.Devices
    }
    Row(
        modifier = Modifier.fillMaxWidth().padding(horizontal = 6.dp, vertical = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.SpaceBetween,
    ) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp), modifier = Modifier.weight(1f)) {
            Box(
                modifier = Modifier
                    .size(38.dp)
                    .clip(RoundedCornerShape(10.dp))
                    .background(LavenderTile),
                contentAlignment = Alignment.Center,
            ) {
                Icon(icon, contentDescription = null, tint = InkDark, modifier = Modifier.size(20.dp))
            }
            Column {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    Text(peer.displayName, fontWeight = FontWeight.SemiBold, fontSize = 14.sp, color = InkDark)
                    if (peer.trusted) {
                        Text("Trusted", fontSize = 10.sp, color = GreenOnline, fontWeight = FontWeight.Bold)
                    }
                }
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(5.dp)) {
                    Box(modifier = Modifier.size(7.dp).clip(CircleShape).background(GreenOnline))
                    Text("${peer.platform.name.lowercase().replaceFirstChar { it.uppercase() }} • Online", fontSize = 12.sp, color = MutedSlate)
                }
            }
        }
        OutlinedButton(
            onClick = onSendClick,
            shape = RoundedCornerShape(10.dp),
            contentPadding = PaddingValues(horizontal = 12.dp, vertical = 6.dp),
        ) {
            Icon(Icons.AutoMirrored.Filled.ArrowForward, contentDescription = null, modifier = Modifier.size(14.dp))
            Spacer(Modifier.width(4.dp))
            Text("Send", fontSize = 12.5.sp, fontWeight = FontWeight.SemiBold)
        }
    }
}
