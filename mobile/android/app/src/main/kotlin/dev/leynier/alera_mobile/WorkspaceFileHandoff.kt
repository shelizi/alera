package dev.leynier.alera_mobile

import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.ClipData
import android.content.Intent
import androidx.core.content.FileProvider
import io.flutter.plugin.common.BinaryMessenger
import io.flutter.plugin.common.MethodChannel
import java.io.File

class WorkspaceExportFileProvider : FileProvider()

/**
 * Only complete files in Alera's dedicated private export cache are eligible.
 * Saving uses the system Storage Access Framework, without broad storage
 * permission. External viewers receive a temporary read-only content URI.
 */
internal class WorkspaceFileHandoff(private val activity: Activity) {
    companion object {
        const val CHANNEL = "dev.leynier.alera/workspace_file_handoff"
        private const val SAVE_REQUEST = 0x3A71
        private const val MAX_BYTES = 256L * 1024L * 1024L
        private val MIME = Regex("[a-z0-9][a-z0-9!#$&^_.+-]{0,62}/[a-z0-9][a-z0-9!#$&^_.+-]{0,126}")
    }

    private data class PendingSave(val file: File, val size: Long, val result: MethodChannel.Result)
    private var pendingSave: PendingSave? = null

    private fun scopedFile(rawPath: String?): File? {
        if (rawPath.isNullOrBlank()) return null
        val root = File(activity.cacheDir, "alera-workspace-exports").canonicalFile
        val file = File(rawPath).canonicalFile
        val directory = file.parentFile ?: return null
        return file.takeIf {
            directory.parentFile == root &&
                directory.name.startsWith("export-") &&
                !file.name.startsWith(".alera-mobile-") &&
                file.isFile && file.length() in 0..MAX_BYTES
        }
    }

    fun register(messenger: BinaryMessenger) {
        MethodChannel(messenger, CHANNEL).setMethodCallHandler { call, result ->
            if (call.method !in listOf("save", "open")) {
                result.notImplemented()
                return@setMethodCallHandler
            }
            if (pendingSave != null) {
                result.error("busy", "A document picker is already active.", null)
                return@setMethodCallHandler
            }
            val file = try {
                scopedFile(call.argument<String>("path"))
            } catch (_: Exception) {
                null
            }
            val mime = call.argument<String>("mime")
            if (file == null || mime == null || !MIME.matches(mime)) {
                result.error("invalid_export", "A complete private export is required.", null)
                return@setMethodCallHandler
            }
            try {
                if (call.method == "save") {
                    val request = Intent(Intent.ACTION_CREATE_DOCUMENT).apply {
                        addCategory(Intent.CATEGORY_OPENABLE)
                        type = mime
                        putExtra(Intent.EXTRA_TITLE, file.name)
                    }
                    pendingSave = PendingSave(file, file.length(), result)
                    @Suppress("DEPRECATION")
                    activity.startActivityForResult(request, SAVE_REQUEST)
                } else {
                    val uri = FileProvider.getUriForFile(
                        activity, activity.packageName + ".workspace_exports", file,
                    )
                    val view = Intent(Intent.ACTION_VIEW).apply {
                        setDataAndType(uri, mime)
                        clipData = ClipData.newRawUri(file.name, uri)
                        addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                    }
                    activity.startActivity(Intent.createChooser(view, "Open with"))
                    result.success("presented")
                }
            } catch (_: ActivityNotFoundException) {
                pendingSave = null
                result.success("unavailable")
            } catch (_: Exception) {
                pendingSave = null
                result.error("handoff_failed", "Could not open the system file action.", null)
            }
        }
    }

    fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        if (requestCode != SAVE_REQUEST) return
        val pending = pendingSave ?: return
        val uri = data?.data
        if (resultCode != Activity.RESULT_OK || uri == null) {
            pendingSave = null
            pending.result.success("cancelled")
            return
        }
        // The destination is chosen by the user. Copy the already complete
        // source in bounded chunks off the UI thread, not through MethodChannel.
        Thread({
            val saved = try {
                if (pending.file.length() != pending.size) {
                    false
                } else {
                    val output = activity.contentResolver.openOutputStream(uri, "w")
                    if (output == null) {
                        false
                    } else {
                        output.use { destination ->
                            pending.file.inputStream().use { source ->
                                source.copyTo(destination, 64 * 1024) == pending.size
                            }
                        }
                    }
                }
            } catch (_: Exception) {
                false
            }
            activity.runOnUiThread {
                pendingSave = null
                if (saved) {
                    pending.result.success("saved")
                } else {
                    // An arbitrary provider can fail after creating/writing the
                    // chosen destination. Do not delete a user-owned document.
                    pending.result.error(
                        "save_incomplete",
                        "Save failed. The selected destination may contain a partial file.",
                        null,
                    )
                }
            }
        }, "alera-export-save").start()
    }
}
