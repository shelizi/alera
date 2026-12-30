package dev.leynier.alera_mobile

import android.content.Context
import android.content.Intent
import android.os.Build
import android.os.Bundle
import android.speech.SpeechRecognizer
import io.flutter.embedding.android.FlutterActivity
import io.flutter.embedding.engine.FlutterEngine
import io.flutter.plugin.common.MethodChannel

class MainActivity : FlutterActivity() {
    private companion object {
        const val SPEECH_CHANNEL = "dev.leynier.alera/speech_capabilities"
        const val DEVICE_INFO_CHANNEL = "dev.leynier.alera/device_info"
        val SCREEN_CHANNELS = listOf(
            SPEECH_CHANNEL,
            DEVICE_INFO_CHANNEL,
            ExternalBrowserLauncher.CHANNEL,
            ClipboardPictures.CHANNEL,
            WorkspaceFileHandoff.CHANNEL,
        )
    }

    private var workspaceFileHandoff: WorkspaceFileHandoff? = null
    private var continued = false

    override fun provideFlutterEngine(context: Context): FlutterEngine? =
        NoticeConnection.engineForScreen(context)?.also { continued = true }

    override fun shouldDestroyEngineWithHost() = !NoticeConnection.outlivesScreen(this)

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        NoticeConnection.screenOpened(continued)
    }

    override fun onDestroy() {
        // Before the engine is asked whether it goes with this screen.
        NoticeConnection.screenClosed()
        super.onDestroy()
    }

    override fun configureFlutterEngine(flutterEngine: FlutterEngine) {
        super.configureFlutterEngine(flutterEngine)
        NoticeConnection.attach(flutterEngine, this)
        MethodChannel(
            flutterEngine.dartExecutor.binaryMessenger,
            SPEECH_CHANNEL,
        ).setMethodCallHandler { call, result ->
            if (call.method != "supportsOnDevice") {
                result.notImplemented()
                return@setMethodCallHandler
            }
            result.success(
                Build.VERSION.SDK_INT >= Build.VERSION_CODES.S &&
                    SpeechRecognizer.isOnDeviceRecognitionAvailable(this),
            )
        }
        MethodChannel(
            flutterEngine.dartExecutor.binaryMessenger,
            DEVICE_INFO_CHANNEL,
        ).setMethodCallHandler { call, result ->
            if (call.method != "getDeviceModel") {
                result.notImplemented()
                return@setMethodCallHandler
            }
            val manufacturer = Build.MANUFACTURER?.trim().orEmpty()
            val model = Build.MODEL?.trim().orEmpty()
            val label = when {
                model.isEmpty() -> manufacturer
                manufacturer.isEmpty() -> model
                model.startsWith(manufacturer, ignoreCase = true) -> model
                else -> "$manufacturer $model"
            }
            result.success(label.ifEmpty { null })
        }
        ExternalBrowserLauncher.register(
            flutterEngine.dartExecutor.binaryMessenger,
            this,
        )
        ClipboardPictures(this).register(flutterEngine.dartExecutor.binaryMessenger)
        workspaceFileHandoff = WorkspaceFileHandoff(this).also {
            it.register(flutterEngine.dartExecutor.binaryMessenger)
        }
    }

    override fun cleanUpFlutterEngine(flutterEngine: FlutterEngine) {
        // The engine may stay, and must not keep this screen with it.
        workspaceFileHandoff = null
        for (channel in SCREEN_CHANNELS) {
            flutterEngine.dartExecutor.binaryMessenger.setMessageHandler(channel, null)
        }
        super.cleanUpFlutterEngine(flutterEngine)
    }

    @Deprecated("Android document picker result")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        super.onActivityResult(requestCode, resultCode, data)
        workspaceFileHandoff?.onActivityResult(requestCode, resultCode, data)
    }
}
