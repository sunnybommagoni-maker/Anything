package io.anything.share.transport

import io.anything.share.protocol.AnythingWire
import io.anything.share.protocol.RelayEnvelope
import io.anything.share.protocol.SignalingEnvelope
import kotlinx.serialization.encodeToString
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import okio.ByteString
import okio.ByteString.Companion.toByteString
import java.io.IOException
import java.io.InputStream
import java.io.OutputStream
import java.util.concurrent.ArrayBlockingQueue
import java.util.concurrent.CompletableFuture
import java.util.concurrent.TimeUnit

class RelayTunnelConnection(
    private val ws: WebSocket,
    private val rxQueue: ArrayBlockingQueue<ByteArray>,
) {
    @Volatile
    private var closed = false
    private val eofMarker = ByteArray(0)

    internal fun onBinaryFrame(data: ByteArray) {
        if (data.isNotEmpty() && !closed) {
            rxQueue.put(data)
        }
    }

    internal fun onClosedOrError() {
        closed = true
        rxQueue.offer(eofMarker)
    }

    val inputStream: InputStream = object : InputStream() {
        private var current: ByteArray? = null
        private var pos = 0

        override fun read(): Int {
            val single = ByteArray(1)
            val n = read(single, 0, 1)
            return if (n <= 0) -1 else (single[0].toInt() and 0xFF)
        }

        override fun read(b: ByteArray, off: Int, len: Int): Int {
            if (len == 0) return 0
            while (current == null || pos >= current!!.size) {
                val next = rxQueue.take()
                if (next === eofMarker || next.isEmpty()) {
                    rxQueue.offer(eofMarker)
                    return -1
                }
                current = next
                pos = 0
            }
            val avail = current!!.size - pos
            val toCopy = minOf(len, avail)
            System.arraycopy(current!!, pos, b, off, toCopy)
            pos += toCopy
            return toCopy
        }
    }

    val outputStream: OutputStream = object : OutputStream() {
        private var buf = ByteArray(1048576 + 16384)
        private var count = 0

        override fun write(b: Int) {
            if (closed) throw IOException("Relay connection closed")
            if (count >= buf.size) flush()
            buf[count++] = b.toByte()
        }

        override fun write(b: ByteArray, off: Int, len: Int) {
            if (closed) throw IOException("Relay connection closed")
            var offset = off
            var remaining = len
            while (remaining > 0) {
                if (count >= buf.size) flush()
                val space = buf.size - count
                val chunk = minOf(remaining, space)
                System.arraycopy(b, offset, buf, count, chunk)
                count += chunk
                offset += chunk
                remaining -= chunk
            }
        }

        override fun flush() {
            if (closed) throw IOException("Relay connection closed")
            if (count > 0) {
                val frame = buf.copyOf(count).toByteString()
                count = 0
                if (!ws.send(frame)) {
                    throw IOException("Failed to enqueue relay frame")
                }
            }
        }
    }

    fun close() {
        closed = true
        runCatching { ws.close(1000, "done") }
        rxQueue.offer(eofMarker)
    }
}

object AndroidRelayClient {
    private val client = OkHttpClient.Builder()
        .connectTimeout(12, TimeUnit.SECONDS)
        .readTimeout(0, TimeUnit.MILLISECONDS)
        .pingInterval(20, TimeUnit.SECONDS)
        .build()

    fun connectRoom(relayWsUrl: String, roomId: String, role: String, timeoutMs: Long = 15_000): RelayTunnelConnection {
        val readyFuture = CompletableFuture<RelayTunnelConnection>()
        val queue = ArrayBlockingQueue<ByteArray>(256)
        var connRef: RelayTunnelConnection? = null

        val req = Request.Builder().url(relayWsUrl.trim()).build()
        val ws = client.newWebSocket(req, object : WebSocketListener() {
            override fun onOpen(webSocket: WebSocket, response: Response) {
                val conn = RelayTunnelConnection(webSocket, queue)
                connRef = conn
                val regJson = AnythingWire.json.encodeToString<RelayEnvelope>(RelayEnvelope.Register(roomId, role))
                webSocket.send(regJson)
            }

            override fun onMessage(webSocket: WebSocket, text: String) {
                val env = runCatching { AnythingWire.json.decodeFromString<RelayEnvelope>(text) }.getOrNull()
                when (env) {
                    is RelayEnvelope.Ready, is RelayEnvelope.PeerJoined -> {
                        connRef?.let { readyFuture.complete(it) }
                    }
                    is RelayEnvelope.Error -> {
                        readyFuture.completeExceptionally(IOException(env.message))
                        connRef?.onClosedOrError()
                    }
                    else -> {}
                }
            }

            override fun onMessage(webSocket: WebSocket, bytes: ByteString) {
                connRef?.onBinaryFrame(bytes.toByteArray())
            }

            override fun onClosing(webSocket: WebSocket, code: Int, reason: String) {
                connRef?.onClosedOrError()
            }

            override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) {
                if (!readyFuture.isDone) {
                    readyFuture.completeExceptionally(t)
                }
                connRef?.onClosedOrError()
            }
        })

        return try {
            readyFuture.get(timeoutMs, TimeUnit.MILLISECONDS)
        } catch (t: Throwable) {
            runCatching { ws.cancel() }
            throw IOException(t.cause?.message ?: t.message ?: "Relay room failed")
        }
    }
}

object AndroidSignalingClient {
    private val client = OkHttpClient.Builder()
        .connectTimeout(10, TimeUnit.SECONDS)
        .readTimeout(12, TimeUnit.SECONDS)
        .build()

    fun registerCode(signalingUrl: String, code: String, pairingUri: String, ttlSecs: Long = 300): Boolean {
        val done = CompletableFuture<Boolean>()
        val req = Request.Builder().url(signalingUrl.trim()).build()
        val ws = client.newWebSocket(req, object : WebSocketListener() {
            override fun onOpen(webSocket: WebSocket, response: Response) {
                val msg = AnythingWire.json.encodeToString<SignalingEnvelope>(
                    SignalingEnvelope.RegisterCode(code.uppercase(), pairingUri, ttlSecs)
                )
                webSocket.send(msg)
            }

            override fun onMessage(webSocket: WebSocket, text: String) {
                val env = runCatching { AnythingWire.json.decodeFromString<SignalingEnvelope>(text) }.getOrNull()
                when (env) {
                    is SignalingEnvelope.CodeRegistered -> {
                        done.complete(true)
                        webSocket.close(1000, "done")
                    }
                    is SignalingEnvelope.Error -> {
                        done.complete(false)
                        webSocket.close(1000, "err")
                    }
                    else -> {}
                }
            }

            override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) {
                done.complete(false)
            }
        })
        return runCatching { done.get(10, TimeUnit.SECONDS) }.getOrDefault(false).also {
            runCatching { ws.close(1000, "done") }
        }
    }

    fun lookupCode(signalingUrl: String, code: String): String? {
        val result = CompletableFuture<String?>()
        val req = Request.Builder().url(signalingUrl.trim()).build()
        val ws = client.newWebSocket(req, object : WebSocketListener() {
            override fun onOpen(webSocket: WebSocket, response: Response) {
                val msg = AnythingWire.json.encodeToString<SignalingEnvelope>(
                    SignalingEnvelope.LookupCode(code.uppercase())
                )
                webSocket.send(msg)
            }

            override fun onMessage(webSocket: WebSocket, text: String) {
                val env = runCatching { AnythingWire.json.decodeFromString<SignalingEnvelope>(text) }.getOrNull()
                when (env) {
                    is SignalingEnvelope.CodeResolved -> {
                        result.complete(env.pairing_uri)
                        webSocket.close(1000, "done")
                    }
                    is SignalingEnvelope.Error -> {
                        result.completeExceptionally(IOException(env.message))
                        webSocket.close(1000, "err")
                    }
                    else -> {}
                }
            }

            override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) {
                result.completeExceptionally(t)
            }
        })
        return try {
            result.get(10, TimeUnit.SECONDS)
        } finally {
            runCatching { ws.close(1000, "done") }
        }
    }
}
