package dev.leynier.alera_mobile

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import android.util.Log

/**
 * Keeps Alera running for the connection to the computers of the user.
 *
 * It is a `connectedDevice` service, because the other types that fit network
 * traffic end after six hours a day.
 */
class NoticeConnectionService : Service() {
    companion object {
        private const val CHANNEL = "alera_connection"
        private const val NOTIFICATION = 7301
        private var current: NoticeConnectionService? = null

        val running get() = current != null

        fun refresh() {
            current?.show()
        }
    }

    private val screen = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            // The lock may come a moment after the screen went dark.
            NoticeConnection.tellLocked(
                intent.action == Intent.ACTION_SCREEN_OFF ||
                    intent.action != Intent.ACTION_USER_PRESENT && NoticeConnection.isLocked(context),
            )
        }
    }

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        // Android ends an app that does not show this in time, whatever follows.
        if (!enterForeground() || !NoticeConnection.isEnabled(this)) {
            stopSelf()
            return START_NOT_STICKY
        }
        if (current == null) {
            current = this
            registerReceiver(
                screen,
                IntentFilter().apply {
                    addAction(Intent.ACTION_SCREEN_OFF)
                    addAction(Intent.ACTION_SCREEN_ON)
                    addAction(Intent.ACTION_USER_PRESENT)
                },
            )
        }
        NoticeConnection.ensureProgram(this)
        NoticeConnection.scheduleLook(this)
        return START_STICKY
    }

    override fun onDestroy() {
        if (current === this) {
            current = null
            unregisterReceiver(screen)
            NoticeConnection.releaseProgram()
        }
        super.onDestroy()
    }

    private fun enterForeground(): Boolean = try {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
            startForeground(
                NOTIFICATION,
                notification(),
                ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE,
            )
        } else {
            startForeground(NOTIFICATION, notification())
        }
        true
    } catch (error: RuntimeException) {
        Log.w("AleraNotices", "the background connection may not run now", error)
        false
    }

    private fun show() {
        manager().notify(NOTIFICATION, notification())
    }

    private fun manager() = getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager

    private fun notification(): Notification {
        val builder = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            manager().createNotificationChannel(
                NotificationChannel(
                    CHANNEL,
                    NoticeConnection.text(this, "channel", "Background connection"),
                    NotificationManager.IMPORTANCE_LOW,
                ).apply { setShowBadge(false) },
            )
            Notification.Builder(this, CHANNEL)
        } else {
            @Suppress("DEPRECATION")
            Notification.Builder(this).setPriority(Notification.PRIORITY_LOW)
        }
        val open = PendingIntent.getActivity(
            this,
            0,
            Intent(this, MainActivity::class.java)
                .setAction(Intent.ACTION_MAIN)
                .addCategory(Intent.CATEGORY_LAUNCHER)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
            PendingIntent.FLAG_IMMUTABLE,
        )
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            builder.setForegroundServiceBehavior(Notification.FOREGROUND_SERVICE_IMMEDIATE)
        }
        return builder
            .setSmallIcon(R.drawable.ic_launcher_monochrome)
            .setContentTitle(NoticeConnection.text(this, "title", "Alera"))
            .setContentText(NoticeConnection.text(this, "text", "Connecting"))
            .setContentIntent(open)
            .setOngoing(true)
            .setShowWhen(false)
            .setCategory(Notification.CATEGORY_SERVICE)
            .build()
    }
}
