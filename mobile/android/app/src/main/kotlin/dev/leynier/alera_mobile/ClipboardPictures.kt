package dev.leynier.alera_mobile

import android.app.Activity
import android.content.ClipboardManager
import android.content.ContentResolver
import android.content.Context
import android.net.Uri
import io.flutter.plugin.common.BinaryMessenger
import io.flutter.plugin.common.MethodChannel
import java.io.File
import java.io.InputStream
import java.io.OutputStream
import java.util.concurrent.TimeUnit

/**
 * A picture on the clipboard. Only "read" touches the content, because Android
 * tells the user about every app that does.
 */
internal class ClipboardPictures(private val activity: Activity) {
    companion object {
        const val CHANNEL = "dev.leynier.alera/clipboard_picture"
        private const val PICTURE = "image/*"
        private const val DEFAULT_MAX_BYTES = 10 * 1024 * 1024
    }

    private class TooLarge : Exception()

    private val clipboard: ClipboardManager?
        get() = activity.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager

    fun register(messenger: BinaryMessenger) {
        MethodChannel(messenger, CHANNEL).setMethodCallHandler { call, result ->
            when (call.method) {
                "has" -> result.success(
                    clipboard?.primaryClipDescription?.hasMimeType(PICTURE) == true,
                )
                "read" -> read(call.argument<Int>("maxBytes") ?: DEFAULT_MAX_BYTES, result)
                else -> result.notImplemented()
            }
        }
    }

    private fun read(maxBytes: Int, result: MethodChannel.Result) {
        val picture = try {
            picture()
        } catch (_: Exception) {
            null
        }
        if (picture == null) {
            result.error("unavailable", "The clipboard holds no picture.", null)
            return
        }
        val (uri, mimeType) = picture
        Thread({
            val answer = try {
                Result.success(copy(uri, maxBytes))
            } catch (error: Exception) {
                Result.failure(error)
            }
            activity.runOnUiThread {
                answer.fold(
                    { file -> result.success(mapOf("path" to file.path, "mimeType" to mimeType)) },
                    { error ->
                        if (error is TooLarge) {
                            result.error("too_large", "The picture is too large.", null)
                        } else {
                            result.error("unreadable", "The picture could not be read.", null)
                        }
                    },
                )
            }
        }, "alera-clipboard-picture").start()
    }

    /** Only content URIs, since another app could name a private file of this one. */
    private fun picture(): Pair<Uri, String>? {
        val clip = clipboard?.primaryClip ?: return null
        for (index in 0 until clip.itemCount) {
            val uri = clip.getItemAt(index).uri ?: continue
            if (uri.scheme != ContentResolver.SCHEME_CONTENT) continue
            val mimeType = activity.contentResolver.getType(uri)
                ?: clip.description.filterMimeTypes(PICTURE)?.firstOrNull()
                ?: continue
            if (mimeType.startsWith("image/")) return uri to mimeType
        }
        return null
    }

    private fun copy(uri: Uri, maxBytes: Int): File {
        val directory = File(activity.cacheDir, "alera-pasted-pictures")
        directory.mkdirs()
        // The app removes each one after reading it, unless it was ended before.
        val old = System.currentTimeMillis() - TimeUnit.HOURS.toMillis(1)
        directory.listFiles()?.filter { it.lastModified() < old }?.forEach { it.delete() }
        val file = File.createTempFile("picture-", null, directory)
        try {
            val input = activity.contentResolver.openInputStream(uri)
                ?: throw IllegalStateException("No content")
            input.use { source -> file.outputStream().use { copy(source, it, maxBytes) } }
            return file
        } catch (error: Exception) {
            file.delete()
            throw error
        }
    }

    private fun copy(source: InputStream, target: OutputStream, maxBytes: Int) {
        val buffer = ByteArray(64 * 1024)
        var total = 0L
        while (true) {
            val count = source.read(buffer)
            if (count < 0) return
            total += count
            if (total > maxBytes) throw TooLarge()
            target.write(buffer, 0, count)
        }
    }
}
