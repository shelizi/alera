package dev.leynier.alera_mobile

import android.content.Context
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.os.Build
import android.os.Handler
import android.os.Looper
import io.flutter.plugin.common.BinaryMessenger
import io.flutter.plugin.common.EventChannel

/** Advisory changes to the system default route, never SSIDs or addresses. */
internal class NetworkPathMonitor(context: Context) : EventChannel.StreamHandler {
    private val manager = context.applicationContext
        .getSystemService(Context.CONNECTIVITY_SERVICE) as ConnectivityManager
    private val main = Handler(Looper.getMainLooper())
    private var channel: EventChannel? = null
    private var callback: ConnectivityManager.NetworkCallback? = null
    private var active: Network? = null
    private var transports = 0

    fun register(messenger: BinaryMessenger) {
        dispose()
        channel = EventChannel(messenger, "dev.leynier.alera/network_path").also {
            it.setStreamHandler(this)
        }
    }

    override fun onListen(arguments: Any?, events: EventChannel.EventSink) {
        stop()
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.N) return
        try {
            // Establish the baseline without emitting a false handover when the
            // first Host starts watching the stream.
            active = manager.activeNetwork
            transports = transportMask(active?.let(manager::getNetworkCapabilities))
            val listener = object : ConnectivityManager.NetworkCallback() {
                override fun onAvailable(network: Network) {
                    val owner = this
                    main.post {
                        if (callback !== owner || active == network) return@post
                        active = network
                        transports = 0
                        events.success(true)
                    }
                }

                override fun onCapabilitiesChanged(
                    network: Network,
                    capabilities: NetworkCapabilities,
                ) {
                    val owner = this
                    val next = transportMask(capabilities)
                    main.post {
                        if (callback !== owner || active != network) return@post
                        val previous = transports
                        transports = next
                        // Ignore initial capability discovery and changes to
                        // bandwidth/validation that leave the transport intact.
                        if (previous != 0 && next != 0 && previous != next) {
                            events.success(true)
                        }
                    }
                }

                override fun onLost(network: Network) {
                    val owner = this
                    main.post {
                        // onLost for the old default may follow onAvailable
                        // for its replacement. Never report that as offline.
                        if (callback !== owner || active != network) return@post
                        active = null
                        transports = 0
                        events.success(false)
                    }
                }
            }
            callback = listener
            manager.registerDefaultNetworkCallback(listener)
        } catch (_: RuntimeException) {
            stop()
            events.error("network_monitor_unavailable", "Network monitoring unavailable", null)
            events.endOfStream()
        }
    }

    override fun onCancel(arguments: Any?) = stop()

    fun dispose() {
        stop()
        channel?.setStreamHandler(null)
        channel = null
    }

    private fun stop() {
        val old = callback
        callback = null
        active = null
        transports = 0
        if (old != null) {
            try {
                manager.unregisterNetworkCallback(old)
            } catch (_: IllegalArgumentException) {
                // Registration may have failed before the callback was installed.
            } catch (_: SecurityException) {
                // Monitoring is advisory; heartbeat remains available.
            }
        }
    }

    private fun transportMask(capabilities: NetworkCapabilities?): Int {
        if (capabilities == null) return 0
        val types = intArrayOf(
            NetworkCapabilities.TRANSPORT_WIFI,
            NetworkCapabilities.TRANSPORT_CELLULAR,
            NetworkCapabilities.TRANSPORT_ETHERNET,
            NetworkCapabilities.TRANSPORT_VPN,
            NetworkCapabilities.TRANSPORT_BLUETOOTH,
        )
        var mask = 0
        for ((index, type) in types.withIndex()) {
            if (capabilities.hasTransport(type)) mask = mask or (1 shl index)
        }
        return mask
    }
}
