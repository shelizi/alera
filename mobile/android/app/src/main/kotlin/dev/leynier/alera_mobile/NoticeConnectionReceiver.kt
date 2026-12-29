package dev.leynier.alera_mobile

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent

/** Begins again after a restart or an update, and looks at the connection. */
class NoticeConnectionReceiver : BroadcastReceiver() {
    companion object {
        const val LOOK = "dev.leynier.alera.LOOK_AT_NOTICES"
    }

    override fun onReceive(context: Context, intent: Intent) {
        if (!NoticeConnection.isEnabled(context)) return
        when (intent.action) {
            Intent.ACTION_BOOT_COMPLETED, Intent.ACTION_MY_PACKAGE_REPLACED ->
                NoticeConnection.start(context)
            LOOK -> if (NoticeConnectionService.running) {
                NoticeConnection.look(context)
                NoticeConnection.scheduleLook(context)
            } else {
                NoticeConnection.start(context)
            }
        }
    }
}
