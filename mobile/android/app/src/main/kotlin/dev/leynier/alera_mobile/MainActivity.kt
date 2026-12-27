package dev.leynier.alera_mobile

import android.content.Intent

import android.os.Build
import android.speech.SpeechRecognizer
import io.flutter.embedding.android.FlutterActivity
import io.flutter.embedding.engine.FlutterEngine
import io.flutter.plugin.common.MethodChannel

class MainActivity : FlutterActivity() {
    private var workspaceFileHandoff: WorkspaceFileHandoff? = null
    private var networkPathMonitor: NetworkPathMonitor? = null

    override fun configureFlutterEngine(flutterEngine: FlutterEngine) {
        super.configureFlutterEngine(flutterEngine)
        networkPathMonitor?.dispose()
        networkPathMonitor = NetworkPathMonitor(this).also {
            it.register(flutterEngine.dartExecutor.binaryMessenger)
        }
        MethodChannel(
            flutterEngine.dartExecutor.binaryMessenger,
            "dev.leynier.alera/speech_capabilities",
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
        networkPathMonitor?.dispose()
        networkPathMonitor = null
        super.cleanUpFlutterEngine(flutterEngine)
    }

    @Deprecated("Android document picker result")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        super.onActivityResult(requestCode, resultCode, data)
        workspaceFileHandoff?.onActivityResult(requestCode, resultCode, data)
    }
}
