package io.anything.share.transfer

import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.Service
import android.content.ContentResolver
import android.content.ContentValues
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.os.IBinder
import android.provider.MediaStore
import android.provider.OpenableColumns
import androidx.core.content.ContextCompat
import androidx.core.app.NotificationCompat
import androidx.documentfile.provider.DocumentFile
import io.anything.share.protocol.AnythingWire
import io.anything.share.protocol.ChunkFrame
import io.anything.share.protocol.ConflictPolicy
import io.anything.share.protocol.ControlMessage
import io.anything.share.protocol.PathSafety
import io.anything.share.protocol.ResumeItemState
import io.anything.share.protocol.TransferItemMeta
import io.anything.share.protocol.WirePacket
import io.anything.share.security.EncryptedSession
import io.anything.share.security.SecurityCrypto
import kotlinx.serialization.Serializable
import kotlinx.serialization.encodeToString
import org.bouncycastle.crypto.digests.Blake3Digest
import java.io.BufferedInputStream
import java.io.File
import java.io.RandomAccessFile
import java.nio.ByteBuffer
import java.util.Base64
import java.util.UUID
import java.util.concurrent.atomic.AtomicBoolean

class VerifiedChunkBitset(val chunkCount: Long, initialBytes: ByteArray? = null) {
    val bytes: ByteArray = initialBytes?.copyOf(((chunkCount + 7) / 8).toInt())
        ?: ByteArray(((chunkCount + 7) / 8).toInt())

    fun markVerified(index: Long) {
        if (index < 0 || index >= chunkCount) return
        val byteIdx = (index / 8).toInt()
        val bitIdx = (index % 8).toInt()
        bytes[byteIdx] = (bytes[byteIdx].toInt() or (1 shl bitIdx)).toByte()
    }

    fun isVerified(index: Long): Boolean {
        if (index < 0 || index >= chunkCount) return false
        val byteIdx = (index / 8).toInt()
        val bitIdx = (index % 8).toInt()
        return (bytes[byteIdx].toInt() and (1 shl bitIdx)) != 0
    }

    fun isComplete(): Boolean {
        for (i in 0 until chunkCount) {
            if (!isVerified(i)) return false
        }
        return true
    }

    fun verifiedBytes(totalSize: Long, chunkSize: Int): Long {
        var sum = 0L
        val cs = chunkSize.toLong()
        for (i in 0 until chunkCount) {
            if (isVerified(i)) {
                val start = i * cs
                val end = minOf(start + cs, totalSize)
                sum += (end - start).coerceAtLeast(0L)
            }
        }
        return sum
    }

    fun toBase64(): String = Base64.getEncoder().encodeToString(bytes)

    companion object {
        fun fromBase64(chunkCount: Long, b64: String): VerifiedChunkBitset {
            val raw = if (b64.isEmpty()) ByteArray(0) else Base64.getDecoder().decode(b64)
            return VerifiedChunkBitset(chunkCount, raw)
        }
    }
}

@Serializable
data class TransferCheckpoint(
    val transfer_id: String,
    val item_index: Int,
    val relative_path: String,
    val part_file_path: String,
    val final_dest_path: String,
    val size_bytes: Long,
    val chunk_size: Int,
    val chunk_count: Long,
    val expected_blake3_hex: String,
    val bitset_b64: String,
)

class AndroidRecoveryStore(private val stagingDir: File) {
    init {
        stagingDir.mkdirs()
    }

    fun partFile(transferId: String, itemIndex: Int): File =
        File(stagingDir, "$transferId.$itemIndex.anything.part")

    private fun ckptFile(transferId: String, itemIndex: Int): File =
        File(stagingDir, "$transferId.$itemIndex.ckpt.json")

    fun loadMatching(
        transferId: String,
        itemIndex: Int,
        expectedBlake3: String,
        sizeBytes: Long,
        chunkSize: Int,
    ): TransferCheckpoint? {
        val f = ckptFile(transferId, itemIndex)
        if (!f.exists()) return null
        val ckpt = runCatching {
            AnythingWire.json.decodeFromString<TransferCheckpoint>(f.readText())
        }.getOrNull() ?: return null
        return if (ckpt.expected_blake3_hex == expectedBlake3 &&
            ckpt.size_bytes == sizeBytes &&
            ckpt.chunk_size == chunkSize &&
            File(ckpt.part_file_path).exists()
        ) ckpt else null
    }

    fun save(ckpt: TransferCheckpoint) {
        val target = ckptFile(ckpt.transfer_id, ckpt.item_index)
        val tmp = File(stagingDir, "${target.name}.tmp")
        tmp.writeText(AnythingWire.json.encodeToString(ckpt))
        tmp.renameTo(target)
    }

    fun remove(transferId: String, itemIndex: Int) {
        ckptFile(transferId, itemIndex).delete()
    }
}

data class TransferProgressUpdate(
    val transferId: String,
    val fileName: String,
    val bytesTransferred: Long,
    val totalBytes: Long,
    val speedBps: Double,
    val resumedBytes: Long,
)

object SafTransferAdapter {
    fun inspectUris(
        context: Context,
        uris: List<Uri>,
        chunkSize: Int = AnythingWire.DEFAULT_CHUNK_SIZE,
    ): List<Pair<Uri, TransferItemMeta>> {
        val out = mutableListOf<Pair<Uri, TransferItemMeta>>()
        for (uri in uris) {
            inspectUriInto(context, uri, chunkSize, out)
        }
        return out
    }

    fun inspectUri(context: Context, uri: Uri, chunkSize: Int = AnythingWire.DEFAULT_CHUNK_SIZE): List<Pair<Uri, TransferItemMeta>> {
        val out = mutableListOf<Pair<Uri, TransferItemMeta>>()
        inspectUriInto(context, uri, chunkSize, out)
        return out
    }

    private fun inspectUriInto(
        context: Context,
        uri: Uri,
        chunkSize: Int,
        out: MutableList<Pair<Uri, TransferItemMeta>>,
    ) {
        val cr = context.contentResolver
        val doc = DocumentFile.fromTreeUri(context, uri)
        if (doc != null && doc.isDirectory) {
            walkDocumentTree(cr, doc, doc.name ?: "SharedFolder", out, chunkSize)
            return
        }
        val name = queryDisplayName(cr, uri)
        val clean = PathSafety.sanitizeRelativePath(name)
        val (size, blake3) = computeStreamSizeAndBlake3(cr, uri)
        val effectiveChunk = if (chunkSize == AnythingWire.DEFAULT_CHUNK_SIZE) {
            if (size >= 4L * 1024L * 1024L) 1024 * 1024 else 256 * 1024
        } else chunkSize
        val chunks = if (size == 0L) 0L else (size + effectiveChunk - 1) / effectiveChunk
        out.add(
            uri to TransferItemMeta(
                item_index = out.size,
                relative_path = clean,
                size_bytes = size,
                chunk_size = effectiveChunk,
                chunk_count = chunks,
                blake3_hex = blake3,
                mime_type = cr.getType(uri) ?: "application/octet-stream",
                modified_unix_ms = System.currentTimeMillis(),
            )
        )
    }

    private fun walkDocumentTree(
        cr: ContentResolver,
        dir: DocumentFile,
        prefix: String,
        out: MutableList<Pair<Uri, TransferItemMeta>>,
        chunkSize: Int,
    ) {
        for (child in dir.listFiles()) {
            val childName = child.name ?: continue
            val rel = "$prefix/$childName"
            if (child.isDirectory) {
                walkDocumentTree(cr, child, rel, out, chunkSize)
            } else if (child.isFile) {
                val clean = PathSafety.sanitizeRelativePath(rel)
                val (size, blake3) = computeStreamSizeAndBlake3(cr, child.uri)
                val effectiveChunk = if (chunkSize == AnythingWire.DEFAULT_CHUNK_SIZE) {
                    if (size >= 4L * 1024L * 1024L) 1024 * 1024 else 256 * 1024
                } else chunkSize
                val chunks = if (size == 0L) 0L else (size + effectiveChunk - 1) / effectiveChunk
                out.add(
                    child.uri to TransferItemMeta(
                        item_index = out.size,
                        relative_path = clean,
                        size_bytes = size,
                        chunk_size = effectiveChunk,
                        chunk_count = chunks,
                        blake3_hex = blake3,
                        mime_type = child.type ?: "application/octet-stream",
                        modified_unix_ms = child.lastModified(),
                    )
                )
            }
        }
    }

    private fun queryDisplayName(cr: ContentResolver, uri: Uri): String {
        cr.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { c ->
            if (c.moveToFirst()) {
                val idx = c.getColumnIndex(OpenableColumns.DISPLAY_NAME)
                if (idx >= 0) return c.getString(idx)
            }
        }
        return uri.lastPathSegment?.substringAfterLast('/') ?: "shared_file.bin"
    }

    private fun computeStreamSizeAndBlake3(cr: ContentResolver, uri: Uri): Pair<Long, String> {
        val digest = Blake3Digest(256)
        val buf = ByteArray(1024 * 1024)
        var total = 0L
        cr.openInputStream(uri)?.let { raw ->
            BufferedInputStream(raw, 1024 * 1024).use { inp ->
                while (true) {
                    val n = inp.read(buf)
                    if (n <= 0) break
                    digest.update(buf, 0, n)
                    total += n
                }
            }
        } ?: error("Cannot open URI $uri")
        val out = ByteArray(32)
        digest.doFinal(out, 0)
        return total to SecurityCrypto.toHex(out)
    }
}

object AndroidTransferEngine {
    fun uuidToBytes(uuidStr: String): ByteArray {
        val u = UUID.fromString(uuidStr)
        return ByteBuffer.allocate(16).putLong(u.mostSignificantBits).putLong(u.leastSignificantBits).array()
    }

    fun sendStreamingOffer(
        context: Context,
        session: EncryptedSession,
        transferId: String,
        senderDeviceId: String,
        senderName: String,
        items: List<Pair<Uri, TransferItemMeta>>,
        pausedOrCanceled: AtomicBoolean,
        onProgress: (TransferProgressUpdate) -> Unit,
    ) {
        require(items.isNotEmpty()) { "No files selected" }
        val metas = items.map { it.second }
        val totalBytes = metas.sumOf { it.size_bytes }
        session.sendControl(
            ControlMessage.TransferOffer(
                transfer_id = transferId,
                sender_device_id = senderDeviceId,
                sender_name = senderName,
                items = metas,
                total_bytes = totalBytes,
                requires_acceptance = true,
                conflict_policy = ConflictPolicy.RENAME,
            )
        )

        val accept = run {
            while (true) {
                when (val pkt = session.recvPacket()) {
                    is WirePacket.Control -> when (val msg = pkt.message) {
                        is ControlMessage.TransferAccept -> if (msg.transfer_id == transferId) return@run msg
                        is ControlMessage.TransferReject -> throw IllegalStateException("Rejected: ${msg.reason}")
                        is ControlMessage.TransferCancel -> throw IllegalStateException("Canceled: ${msg.reason}")
                        else -> {}
                    }
                    else -> {}
                }
            }
            @Suppress("UNREACHABLE_CODE")
            error("unreachable")
        }

        val resumeMap = accept.resume_items.associateBy { it.item_index }
        var sentBytes = items.sumOf { (_, m) -> resumeMap[m.item_index]?.verified_bytes ?: 0L }
        val resumedBytes = sentBytes
        val tidBytes = uuidToBytes(transferId)
        val startedNs = System.nanoTime()
        var lastTickNs = startedNs

        for ((uri, meta) in items) {
            val resume = resumeMap[meta.item_index]
            val bitset = if (resume != null) {
                VerifiedChunkBitset.fromBase64(meta.chunk_count, resume.verified_chunks_bitset_b64)
            } else {
                VerifiedChunkBitset(meta.chunk_count)
            }
            if (!bitset.isComplete() && meta.chunk_count > 0) {
                val cr = context.contentResolver
                val chunkBuf = ByteArray(meta.chunk_size)
                cr.openInputStream(uri)?.let { rawInp ->
                    BufferedInputStream(rawInp, minOf(1024 * 1024, meta.chunk_size)).use { inp ->
                        for (idx in 0 until meta.chunk_count) {
                            if (pausedOrCanceled.get()) {
                                session.sendControl(ControlMessage.TransferPause(transferId))
                                throw IllegalStateException("Paused or canceled by user")
                            }
                            val offset = idx * meta.chunk_size.toLong()
                            val expectedLen = minOf(meta.chunk_size.toLong(), meta.size_bytes - offset).toInt()
                            var readTotal = 0
                            while (readTotal < expectedLen) {
                                val r = inp.read(chunkBuf, readTotal, expectedLen - readTotal)
                                if (r <= 0) error("Unexpected EOF while streaming ${meta.relative_path}")
                                readTotal += r
                            }
                            if (bitset.isVerified(idx)) continue
                            val chunkBytes = if (readTotal == chunkBuf.size) chunkBuf else chunkBuf.copyOf(readTotal)
                            val hash = SecurityCrypto.blake3(chunkBytes)
                            session.sendChunk(ChunkFrame(tidBytes, meta.item_index, idx, hash, chunkBytes))
                            sentBytes += expectedLen
                            val nowNs = System.nanoTime()
                            if ((nowNs - lastTickNs) >= 120_000_000L || sentBytes >= totalBytes) {
                                lastTickNs = nowNs
                                val elapsedSec = ((nowNs - startedNs) / 1e9).coerceAtLeast(0.01)
                                onProgress(
                                    TransferProgressUpdate(
                                        transferId = transferId,
                                        fileName = meta.relative_path,
                                        bytesTransferred = sentBytes,
                                        totalBytes = totalBytes,
                                        speedBps = (sentBytes - resumedBytes) / elapsedSec,
                                        resumedBytes = resumedBytes,
                                    )
                                )
                            }
                        }
                    }
                } ?: error("Cannot open URI for streaming: ${meta.relative_path}")
            }
            session.sendControl(ControlMessage.ItemComplete(transferId, meta.item_index, meta.blake3_hex))
        }

        session.sendControl(ControlMessage.TransferComplete(transferId))
        while (true) {
            when (val pkt = session.recvPacket()) {
                is WirePacket.Control -> when (val msg = pkt.message) {
                    is ControlMessage.TransferComplete -> if (msg.transfer_id == transferId) break
                    is ControlMessage.ErrorNotice -> throw IllegalStateException(msg.message)
                    is ControlMessage.TransferCancel -> throw IllegalStateException("Canceled: ${msg.reason}")
                    is ControlMessage.ChunkAck -> if (!msg.verified) throw IllegalStateException("Chunk verification rejected by peer")
                    else -> {}
                }
                else -> {}
            }
        }
    }

    fun sendStreamingFile(
        session: EncryptedSession,
        transferId: String,
        senderDeviceId: String,
        senderName: String,
        item: TransferItemMeta,
        file: File,
        pausedOrCanceled: AtomicBoolean,
        onProgress: (TransferProgressUpdate) -> Unit,
    ) {
        session.sendControl(
            ControlMessage.TransferOffer(
                transfer_id = transferId,
                sender_device_id = senderDeviceId,
                sender_name = senderName,
                items = listOf(item),
                total_bytes = item.size_bytes,
                requires_acceptance = true,
                conflict_policy = ConflictPolicy.RENAME,
            )
        )

        val accept = when (val pkt = session.recvPacket()) {
            is WirePacket.Control -> when (val msg = pkt.message) {
                is ControlMessage.TransferAccept -> msg
                is ControlMessage.TransferReject -> throw IllegalStateException("Rejected: ${msg.reason}")
                else -> throw IllegalStateException("Unexpected control packet $msg")
            }
            else -> throw IllegalStateException("Expected TransferAccept")
        }

        val resume = accept.resume_items.firstOrNull { it.item_index == item.item_index }
        val bitset = if (resume != null) {
            VerifiedChunkBitset.fromBase64(item.chunk_count, resume.verified_chunks_bitset_b64)
        } else {
            VerifiedChunkBitset(item.chunk_count)
        }
        val resumedBytes = resume?.verified_bytes ?: 0L
        var sentBytes = resumedBytes
        val tidBytes = uuidToBytes(transferId)
        val buf = ByteArray(item.chunk_size)
        val startedNs = System.nanoTime()

        RandomAccessFile(file, "r").use { raf ->
            for (idx in 0 until item.chunk_count) {
                if (pausedOrCanceled.get()) {
                    session.sendControl(ControlMessage.TransferPause(transferId))
                    return
                }
                if (bitset.isVerified(idx)) continue
                val offset = idx * item.chunk_size.toLong()
                val expectedLen = minOf(item.chunk_size.toLong(), item.size_bytes - offset).toInt()
                raf.seek(offset)
                raf.readFully(buf, 0, expectedLen)
                val chunkBytes = buf.copyOf(expectedLen)
                val hash = SecurityCrypto.blake3(chunkBytes)
                session.sendChunk(ChunkFrame(tidBytes, item.item_index, idx, hash, chunkBytes))
                sentBytes += expectedLen
                val elapsedSec = ((System.nanoTime() - startedNs) / 1e9).coerceAtLeast(0.01)
                onProgress(
                    TransferProgressUpdate(
                        transferId = transferId,
                        fileName = item.relative_path,
                        bytesTransferred = sentBytes,
                        totalBytes = item.size_bytes,
                        speedBps = (sentBytes - resumedBytes) / elapsedSec,
                        resumedBytes = resumedBytes,
                    )
                )
            }
        }

        session.sendControl(ControlMessage.ItemComplete(transferId, item.item_index, item.blake3_hex))
        session.sendControl(ControlMessage.TransferComplete(transferId))
    }

    fun receiveStreamingTransfer(
        session: EncryptedSession,
        destinationRoot: File,
        recoveryStore: AndroidRecoveryStore,
        approveOffer: (ControlMessage.TransferOffer) -> Boolean,
        onProgress: (TransferProgressUpdate) -> Unit,
    ): List<File> {
        val offer = when (val pkt = session.recvPacket()) {
            is WirePacket.Control -> pkt.message as? ControlMessage.TransferOffer
                ?: error("Expected TransferOffer")
            else -> error("Expected Control TransferOffer")
        }
        return receiveTransferWithOffer(
            context = null,
            session = session,
            offer = offer,
            destinationRoot = destinationRoot,
            recoveryStore = recoveryStore,
            approveOffer = approveOffer,
            onProgress = onProgress,
        ).map { File(it) }
    }

    fun receiveTransferWithOffer(
        context: Context?,
        session: EncryptedSession,
        offer: ControlMessage.TransferOffer,
        destinationRoot: File,
        recoveryStore: AndroidRecoveryStore,
        approveOffer: (ControlMessage.TransferOffer) -> Boolean,
        onProgress: (TransferProgressUpdate) -> Unit,
    ): List<String> {

        for (item in offer.items) {
            PathSafety.sanitizeRelativePath(item.relative_path)
        }

        if (!approveOffer(offer)) {
            session.sendControl(ControlMessage.TransferReject(offer.transfer_id, "Rejected by user"))
            throw IllegalStateException("Transfer rejected by user")
        }

        destinationRoot.mkdirs()
        val canonRoot = destinationRoot.canonicalFile
        val partMap = mutableMapOf<Int, Pair<TransferItemMeta, TransferCheckpoint>>()
        val resumeStates = mutableListOf<ResumeItemState>()
        var resumedTotal = 0L

        for (item in offer.items) {
            val cleanRel = PathSafety.sanitizeRelativePath(item.relative_path)
            val destFile = File(canonRoot, cleanRel).canonicalFile
            require(destFile.path.startsWith(canonRoot.path)) { "Path escaped destination root" }

            val existing = recoveryStore.loadMatching(
                offer.transfer_id, item.item_index, item.blake3_hex, item.size_bytes, item.chunk_size
            )
            val ckpt = existing ?: TransferCheckpoint(
                transfer_id = offer.transfer_id,
                item_index = item.item_index,
                relative_path = cleanRel,
                part_file_path = recoveryStore.partFile(offer.transfer_id, item.item_index).absolutePath,
                final_dest_path = destFile.absolutePath,
                size_bytes = item.size_bytes,
                chunk_size = item.chunk_size,
                chunk_count = item.chunk_count,
                expected_blake3_hex = item.blake3_hex,
                bitset_b64 = VerifiedChunkBitset(item.chunk_count).toBase64(),
            ).also { recoveryStore.save(it) }

            val bs = VerifiedChunkBitset.fromBase64(item.chunk_count, ckpt.bitset_b64)
            val vBytes = bs.verifiedBytes(item.size_bytes, item.chunk_size)
            resumedTotal += vBytes
            resumeStates.add(ResumeItemState(item.item_index, bs.toBase64(), vBytes, bs.isComplete()))
            partMap[item.item_index] = item to ckpt
        }

        session.sendControl(ControlMessage.TransferAccept(offer.transfer_id, resumeStates))

        var rxTotal = resumedTotal
        val startedNs = System.nanoTime()
        val savedLocations = mutableListOf<String>()
        var lastTickNs = startedNs
        val bitsetMap = mutableMapOf<Int, VerifiedChunkBitset>()
        val openFiles = mutableMapOf<Int, RandomAccessFile>()
        val chunksSinceSave = mutableMapOf<Int, Int>()

        for ((idx, pair) in partMap) {
            val (meta, ckpt) = pair
            bitsetMap[idx] = VerifiedChunkBitset.fromBase64(meta.chunk_count, ckpt.bitset_b64)
            if (meta.size_bytes > 0L) {
                val partFile = File(ckpt.part_file_path)
                val raf = RandomAccessFile(partFile, "rw")
                raf.setLength(meta.size_bytes)
                openFiles[idx] = raf
            }
            chunksSinceSave[idx] = 0
        }

        try {
            while (true) {
                when (val pkt = session.recvPacket()) {
                    is WirePacket.Chunk -> {
                        val c = pkt.frame
                        val (meta, ckpt) = partMap[c.itemIndex] ?: error("Unknown item ${c.itemIndex}")
                        val actualHash = SecurityCrypto.blake3(c.data)
                        require(actualHash.contentEquals(c.blake3Hash)) { "Chunk BLAKE3 mismatch" }
                        val raf = openFiles[c.itemIndex]
                        if (raf != null) {
                            raf.seek(c.chunkIndex * meta.chunk_size.toLong())
                            raf.write(c.data)
                        }
                        val bs = bitsetMap.getValue(c.itemIndex)
                        if (!bs.isVerified(c.chunkIndex)) {
                            bs.markVerified(c.chunkIndex)
                            rxTotal += c.data.size
                        }
                        val nChunks = chunksSinceSave.getOrDefault(c.itemIndex, 0) + 1
                        if (nChunks >= 16 || bs.isComplete()) {
                            val updated = ckpt.copy(bitset_b64 = bs.toBase64())
                            partMap[c.itemIndex] = meta to updated
                            recoveryStore.save(updated)
                            chunksSinceSave[c.itemIndex] = 0
                        } else {
                            chunksSinceSave[c.itemIndex] = nChunks
                        }
                        val nowNs = System.nanoTime()
                        if ((nowNs - lastTickNs) >= 120_000_000L || rxTotal >= offer.total_bytes) {
                            lastTickNs = nowNs
                            val elapsed = ((nowNs - startedNs) / 1e9).coerceAtLeast(0.01)
                            onProgress(
                                TransferProgressUpdate(
                                    transferId = offer.transfer_id,
                                    fileName = meta.relative_path,
                                    bytesTransferred = rxTotal,
                                    totalBytes = offer.total_bytes,
                                    speedBps = (rxTotal - resumedTotal) / elapsed,
                                    resumedBytes = resumedTotal,
                                )
                            )
                        }
                    }
                    is WirePacket.Control -> when (val msg = pkt.message) {
                        is ControlMessage.ItemComplete -> {
                            val (meta, ckpt) = partMap[msg.item_index] ?: continue
                            val bs = bitsetMap.getValue(msg.item_index)
                            require(bs.isComplete()) { "Incomplete chunks for ${meta.relative_path}" }
                            openFiles.remove(msg.item_index)?.let { raf ->
                                runCatching { raf.close() }
                            }
                            val partFile = File(ckpt.part_file_path)
                            if (!partFile.exists() && meta.size_bytes == 0L) {
                                partFile.createNewFile()
                            }
                            val verifiedHash = hashFileBlake3(partFile)
                            if (verifiedHash != meta.blake3_hex || verifiedHash != msg.file_blake3_hex) {
                                session.sendControl(ControlMessage.ErrorNotice("integrity", "Whole-file BLAKE3 mismatch for ${meta.relative_path}"))
                                error("Whole-file BLAKE3 verification failed")
                            }
                            val savedLocation = persistVerifiedFile(context, partFile, ckpt.final_dest_path, meta.relative_path, meta.mime_type)
                            recoveryStore.remove(offer.transfer_id, msg.item_index)
                            savedLocations.add(savedLocation)
                        }
                        is ControlMessage.TransferComplete -> {
                            session.sendControl(ControlMessage.TransferComplete(offer.transfer_id))
                            break
                        }
                        is ControlMessage.TransferPause -> {
                            for ((idx, pair) in partMap) {
                                val bs = bitsetMap[idx] ?: continue
                                recoveryStore.save(pair.second.copy(bitset_b64 = bs.toBase64()))
                            }
                            throw IllegalStateException("Paused by peer")
                        }
                        is ControlMessage.TransferCancel -> throw IllegalStateException("Canceled: ${msg.reason}")
                        else -> {}
                    }
                }
            }
        } finally {
            openFiles.values.forEach { raf -> runCatching { raf.close() } }
        }
        return savedLocations
    }

    private fun persistVerifiedFile(
        context: Context?,
        partFile: File,
        fallbackFinalPath: String,
        relativePath: String,
        mimeType: String,
    ): String {
        if (context != null && Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            val cr = context.contentResolver
            val cleanRel = PathSafety.sanitizeRelativePath(relativePath)
            val parentRel = cleanRel.substringBeforeLast('/', "")
            val fileName = cleanRel.substringAfterLast('/')
            val relFolder = if (parentRel.isEmpty()) {
                "${Environment.DIRECTORY_DOWNLOADS}/Anything"
            } else {
                "${Environment.DIRECTORY_DOWNLOADS}/Anything/$parentRel"
            }
            val values = ContentValues().apply {
                put(MediaStore.Downloads.DISPLAY_NAME, fileName)
                put(MediaStore.Downloads.MIME_TYPE, mimeType.ifBlank { "application/octet-stream" })
                put(MediaStore.Downloads.RELATIVE_PATH, relFolder)
                put(MediaStore.Downloads.IS_PENDING, 1)
            }
            val inserted = cr.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, values)
            if (inserted != null) {
                try {
                    cr.openOutputStream(inserted)?.use { out ->
                        partFile.inputStream().use { inp -> inp.copyTo(out, 256 * 1024) }
                    } ?: error("MediaStore stream open failed")
                    val ready = ContentValues().apply { put(MediaStore.Downloads.IS_PENDING, 0) }
                    cr.update(inserted, ready, null, null)
                    partFile.delete()
                    return "$relFolder/$fileName"
                } catch (e: Throwable) {
                    runCatching { cr.delete(inserted, null, null) }
                    throw e
                }
            }
        }
        val finalFile = File(fallbackFinalPath)
        finalFile.parentFile?.mkdirs()
        if (!partFile.renameTo(finalFile)) {
            partFile.copyTo(finalFile, overwrite = true)
            partFile.delete()
        }
        return finalFile.absolutePath
    }

    private fun hashFileBlake3(file: File): String {
        val digest = Blake3Digest(256)
        val buf = ByteArray(1024 * 1024)
        BufferedInputStream(file.inputStream(), 1024 * 1024).use { inp ->
            while (true) {
                val n = inp.read(buf)
                if (n <= 0) break
                digest.update(buf, 0, n)
            }
        }
        val out = ByteArray(32)
        digest.doFinal(out, 0)
        return SecurityCrypto.toHex(out)
    }
}

class TransferForegroundService : Service() {
    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val title = intent?.getStringExtra(EXTRA_TITLE) ?: "Anything Transfer Active"
        val body = intent?.getStringExtra(EXTRA_BODY) ?: "Transferring files over encrypted local link..."
        val progress = intent?.getIntExtra(EXTRA_PROGRESS, -1) ?: -1

        ensureChannel()
        val builder = NotificationCompat.Builder(this, CHANNEL_ID)
            .setContentTitle(title)
            .setContentText(body)
            .setSmallIcon(android.R.drawable.stat_sys_upload)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
        if (progress in 0..100) {
            builder.setProgress(100, progress, false)
        }

        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            startForeground(NOTIFICATION_ID, builder.build(), ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC)
        } else {
            startForeground(NOTIFICATION_ID, builder.build())
        }
        return START_NOT_STICKY
    }

    private fun ensureChannel() {
        val nm = getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
        if (nm.getNotificationChannel(CHANNEL_ID) == null) {
            nm.createNotificationChannel(
                NotificationChannel(CHANNEL_ID, "Anything Transfers", NotificationManager.IMPORTANCE_LOW)
            )
        }
    }

    companion object {
        const val CHANNEL_ID = "anything_transfer_channel"
        const val NOTIFICATION_ID = 48720
        const val EXTRA_TITLE = "title"
        const val EXTRA_BODY = "body"
        const val EXTRA_PROGRESS = "progress"

        fun start(context: Context, title: String, body: String, progress: Int = -1) {
            runCatching {
                val intent = Intent(context, TransferForegroundService::class.java).apply {
                    putExtra(EXTRA_TITLE, title)
                    putExtra(EXTRA_BODY, body)
                    putExtra(EXTRA_PROGRESS, progress)
                }
                ContextCompat.startForegroundService(context, intent)
            }
        }

        fun stop(context: Context) {
            runCatching {
                context.stopService(Intent(context, TransferForegroundService::class.java))
            }
        }
    }
}
