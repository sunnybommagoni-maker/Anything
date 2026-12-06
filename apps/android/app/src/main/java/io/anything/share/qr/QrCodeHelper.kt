package io.anything.share.qr

import android.graphics.Bitmap
import android.graphics.Color
import android.view.ViewGroup
import androidx.camera.core.CameraSelector
import androidx.camera.core.ImageAnalysis
import androidx.camera.core.ImageProxy
import androidx.camera.core.Preview
import androidx.camera.lifecycle.ProcessCameraProvider
import androidx.camera.view.PreviewView
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.content.ContextCompat
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.google.zxing.BarcodeFormat
import com.google.zxing.BinaryBitmap
import com.google.zxing.DecodeHintType
import com.google.zxing.MultiFormatReader
import com.google.zxing.PlanarYUVLuminanceSource
import com.google.zxing.common.HybridBinarizer
import com.google.zxing.qrcode.QRCodeWriter
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean

object QrCodeHelper {
    private val decodeHints = mapOf(
        DecodeHintType.TRY_HARDER to true,
        DecodeHintType.POSSIBLE_FORMATS to listOf(BarcodeFormat.QR_CODE),
    )

    fun renderQrBitmap(content: String, sizePx: Int = 512): Bitmap {
        val matrix = QRCodeWriter().encode(content, BarcodeFormat.QR_CODE, sizePx, sizePx)
        val bmp = Bitmap.createBitmap(sizePx, sizePx, Bitmap.Config.ARGB_8888)
        for (x in 0 until sizePx) {
            for (y in 0 until sizePx) {
                bmp.setPixel(x, y, if (matrix[x, y]) Color.BLACK else Color.WHITE)
            }
        }
        return bmp
    }

    fun decodeYuvFrame(yuv: ByteArray, width: Int, height: Int): String? = runCatching {
        val source = PlanarYUVLuminanceSource(yuv, width, height, 0, 0, width, height, false)
        val bitmap = BinaryBitmap(HybridBinarizer(source))
        MultiFormatReader().decode(bitmap, decodeHints).text
    }.getOrNull()

    fun decodeImageProxy(image: ImageProxy): String? {
        val plane = image.planes.firstOrNull() ?: return null
        val w = image.width
        val h = image.height
        val rowStride = plane.rowStride
        val pixelStride = plane.pixelStride
        val buf = plane.buffer
        buf.rewind()

        val packed = ByteArray(w * h)
        if (rowStride == w && pixelStride == 1 && buf.remaining() >= w * h) {
            buf.get(packed, 0, w * h)
        } else {
            val rowBuf = ByteArray(rowStride)
            for (y in 0 until h) {
                val len = minOf(rowStride, buf.remaining())
                if (len <= 0) break
                buf.get(rowBuf, 0, len)
                if (pixelStride == 1) {
                    System.arraycopy(rowBuf, 0, packed, y * w, minOf(w, len))
                } else {
                    for (x in 0 until w) {
                        val idx = x * pixelStride
                        if (idx < len) packed[y * w + x] = rowBuf[idx]
                    }
                }
            }
        }

        // Try native orientation first, then rotated orientation (handles portrait phones reliably).
        decodeYuvFrame(packed, w, h)?.let { return it }
        val rot = ((image.imageInfo.rotationDegrees % 360) + 360) % 360
        if (rot == 90 || rot == 270) {
            val rotated = rotateLuminance(packed, w, h, rot)
            return decodeYuvFrame(rotated, h, w)
        }
        if (rot == 180) {
            val rotated = rotateLuminance(packed, w, h, 180)
            return decodeYuvFrame(rotated, w, h)
        }
        return null
    }

    private fun rotateLuminance(src: ByteArray, w: Int, h: Int, deg: Int): ByteArray {
        val dst = ByteArray(src.size)
        when (deg) {
            90 -> {
                for (y in 0 until h) {
                    for (x in 0 until w) {
                        dst[x * h + (h - 1 - y)] = src[y * w + x]
                    }
                }
            }
            180 -> {
                for (y in 0 until h) {
                    for (x in 0 until w) {
                        dst[(h - 1 - y) * w + (w - 1 - x)] = src[y * w + x]
                    }
                }
            }
            270 -> {
                for (y in 0 until h) {
                    for (x in 0 until w) {
                        dst[(w - 1 - x) * h + y] = src[y * w + x]
                    }
                }
            }
            else -> return src
        }
        return dst
    }
}

@Composable
fun CameraXQrScannerView(
    modifier: Modifier = Modifier,
    onQrDetected: (String) -> Unit,
) {
    val lifecycleOwner = LocalLifecycleOwner.current
    val executor = remember { Executors.newSingleThreadExecutor() }
    val detected = remember { AtomicBoolean(false) }

    DisposableEffect(Unit) {
        onDispose { executor.shutdown() }
    }

    AndroidView(
        modifier = modifier,
        factory = { ctx ->
            val previewView = PreviewView(ctx).apply {
                layoutParams = ViewGroup.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT,
                    ViewGroup.LayoutParams.MATCH_PARENT,
                )
            }
            val future = ProcessCameraProvider.getInstance(ctx)
            future.addListener({
                runCatching {
                    val provider = future.get()
                    val preview = Preview.Builder().build().also {
                        it.surfaceProvider = previewView.surfaceProvider
                    }
                    val analysis = ImageAnalysis.Builder()
                        .setBackpressureStrategy(ImageAnalysis.STRATEGY_KEEP_ONLY_LATEST)
                        .build()
                        .also { imgAnalysis ->
                            imgAnalysis.setAnalyzer(executor) { image ->
                                try {
                                    if (!detected.get()) {
                                        val decoded = QrCodeHelper.decodeImageProxy(image)
                                        if (decoded != null && (decoded.startsWith("anything://pair") || decoded.startsWith("ANY-"))) {
                                            if (detected.compareAndSet(false, true)) {
                                                ContextCompat.getMainExecutor(ctx).execute {
                                                    onQrDetected(decoded)
                                                }
                                            }
                                        }
                                    }
                                } finally {
                                    image.close()
                                }
                            }
                        }
                    provider.unbindAll()
                    provider.bindToLifecycle(
                        lifecycleOwner,
                        CameraSelector.DEFAULT_BACK_CAMERA,
                        preview,
                        analysis,
                    )
                }
            }, ContextCompat.getMainExecutor(ctx))
            previewView
        }
    )
}
