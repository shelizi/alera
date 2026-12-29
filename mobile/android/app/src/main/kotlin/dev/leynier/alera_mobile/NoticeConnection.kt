package dev.leynier.alera_mobile

import android.annotation.SuppressLint
import android.app.AlarmManager
import android.app.KeyguardManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.PowerManager
import android.os.SystemClock
import android.provider.Settings
import android.util.Log
import androidx.core.content.ContextCompat
import io.flutter.FlutterInjector
import io.flutter.embedding.engine.FlutterEngine
import io.flutter.embedding.engine.dart.DartExecutor
import io.flutter.plugin.common.MethodChannel

/**
 * The part of Alera that stays connected while nobody looks at it.
 *
 * The relay keeps one connection per phone, so the screen and the background
 * share one Dart program. It stays alive when the screen is closed, and the
 * service starts one without a screen after a restart of the phone.
 */
@SuppressLint("StaticFieldLeak") // Holds the engine only, which outlives its screens on purpose.
internal object NoticeConnection {
    private const val CHANNEL = "dev.leynier.alera/notice_connection"
    private const val PREFERENCES = "alera_notice_connection"
    private const val ENABLED = "enabled"
    private const val LOOK_EVERY_MS = 10 * 60 * 1000L
    private const val LONGEST_HOLD_MS = 60 * 1000L
    private const val TAG = "AleraNotices"

    /** The running Dart program, with or without a screen. */
    private var engine: FlutterEngine? = null
    private var channel: MethodChannel? = null
    private var network: NetworkPathMonitor? = null
    private var screens = 0
    private var wakeLock: PowerManager.WakeLock? = null

    /** Whether the running program began without a screen. */
    private var beganHidden = false

    private fun preferences(context: Context) =
        context.applicationContext.getSharedPreferences(PREFERENCES, Context.MODE_PRIVATE)

    fun isEnabled(context: Context) = preferences(context).getBoolean(ENABLED, false)

    /** What the lasting notification says, in the language of the app. */
    fun text(context: Context, key: String, fallback: String): String =
        preferences(context).getString(key, null) ?: fallback

    /** The program a new screen continues, or null when it begins its own. */
    fun engineForScreen(context: Context) = engine.takeIf { isEnabled(context) }

    fun outlivesScreen(context: Context) = isEnabled(context) && NoticeConnectionService.running

    /** Safe to call for each new screen of the same program. */
    fun attach(next: FlutterEngine, context: Context) {
        if (engine === next) return
        val app = context.applicationContext
        engine = next
        beganHidden = false
        network?.dispose()
        val messenger = next.dartExecutor.binaryMessenger
        network = NetworkPathMonitor(app).also { it.register(messenger) }
        channel = MethodChannel(messenger, CHANNEL).also { it.setMethodCallHandler { call, result ->
            when (call.method) {
                "beganHidden" -> result.success(beganHidden && screens <= 0)
                "enable" -> result.success(enable(app))
                "disable" -> {
                    disable(app)
                    result.success(null)
                }
                "describe" -> {
                    val edit = preferences(app).edit()
                    for (key in listOf("channel", "title", "text")) {
                        call.argument<String>(key)?.let { value -> edit.putString(key, value) }
                    }
                    edit.apply()
                    NoticeConnectionService.refresh()
                    result.success(null)
                }
                "isLocked" -> result.success(isLocked(app))
                "isUnrestricted" -> result.success(power(app).isIgnoringBatteryOptimizations(app.packageName))
                "askUnrestricted" -> result.success(askUnrestricted(app))
                "hold" -> {
                    hold(app, (call.argument<Number>("milliseconds") ?: 0).toLong())
                    result.success(null)
                }
                else -> result.notImplemented()
            }
        } }
        next.addEngineLifecycleListener(object : FlutterEngine.EngineLifecycleListener {
            override fun onPreEngineRestart() = Unit

            override fun onEngineWillDestroy() {
                if (engine !== next) return
                network?.dispose()
                network = null
                channel?.setMethodCallHandler(null)
                channel = null
                engine = null
            }
        })
    }

    fun screenOpened(continued: Boolean) {
        screens += 1
        if (continued) channel?.invokeMethod("screenAttached", null)
    }

    fun screenClosed() {
        screens -= 1
    }

    /** Runs the app without a screen. A screen that opens later continues it. */
    fun ensureProgram(context: Context) {
        if (engine != null) return
        val app = context.applicationContext
        val loader = FlutterInjector.instance().flutterLoader()
        loader.startInitialization(app)
        loader.ensureInitializationComplete(app, null)
        val next = FlutterEngine(app)
        attach(next, app)
        beganHidden = true
        // Without a screen nothing else says so, and silence means the foreground.
        next.lifecycleChannel.appIsDetached()
        next.dartExecutor.executeDartEntrypoint(DartExecutor.DartEntrypoint.createDefault())
    }

    /** Ends a program that no screen shows and nobody needs any more. */
    fun releaseProgram() {
        if (screens <= 0) engine?.destroy()
    }

    fun tellLocked(locked: Boolean) {
        channel?.invokeMethod("locked", locked)
    }

    fun look(context: Context) {
        hold(context, 30_000)
        channel?.invokeMethod("look", null)
    }

    private fun enable(context: Context): Boolean {
        preferences(context).edit().putBoolean(ENABLED, true).apply()
        return start(context)
    }

    private fun disable(context: Context) {
        preferences(context).edit().putBoolean(ENABLED, false).apply()
        context.stopService(Intent(context, NoticeConnectionService::class.java))
        alarms(context).cancel(nextLook(context))
    }

    /** False when Android refuses it now. The next look tries it again. */
    fun start(context: Context): Boolean = try {
        ContextCompat.startForegroundService(context, Intent(context, NoticeConnectionService::class.java))
        true
    } catch (error: RuntimeException) {
        Log.w(TAG, "the background connection was not started", error)
        scheduleLook(context)
        false
    }

    /** An alarm wakes the phone also while it dozes, where timers stand still. */
    fun scheduleLook(context: Context) {
        alarms(context).setAndAllowWhileIdle(
            AlarmManager.ELAPSED_REALTIME_WAKEUP,
            SystemClock.elapsedRealtime() + LOOK_EVERY_MS,
            nextLook(context),
        )
    }

    fun isLocked(context: Context): Boolean =
        !power(context).isInteractive ||
            (context.getSystemService(Context.KEYGUARD_SERVICE) as KeyguardManager).isKeyguardLocked

    private fun hold(context: Context, milliseconds: Long) {
        val lock = wakeLock ?: power(context)
            .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "alera:notices")
            .also {
                it.setReferenceCounted(false)
                wakeLock = it
            }
        if (milliseconds <= 0) {
            if (lock.isHeld) lock.release()
        } else {
            lock.acquire(milliseconds.coerceAtMost(LONGEST_HOLD_MS))
        }
    }

    @SuppressLint("BatteryLife") // Keeping the connection is what the user turned on.
    private fun askUnrestricted(context: Context): Boolean {
        val direct = Intent(
            Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS,
            Uri.parse("package:${context.packageName}"),
        )
        for (intent in listOf(direct, Intent(Settings.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS))) {
            try {
                context.startActivity(intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
                return true
            } catch (_: RuntimeException) {
                // Some phones lack one of the two pages.
            }
        }
        return false
    }

    private fun power(context: Context) =
        context.getSystemService(Context.POWER_SERVICE) as PowerManager

    private fun alarms(context: Context) =
        context.getSystemService(Context.ALARM_SERVICE) as AlarmManager

    private fun nextLook(context: Context): PendingIntent = PendingIntent.getBroadcast(
        context,
        0,
        Intent(context, NoticeConnectionReceiver::class.java).setAction(NoticeConnectionReceiver.LOOK),
        PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
    )
}
