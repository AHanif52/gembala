package dev.gembala.mobile

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.Service
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder

// TECH 79.8: holds this process while the app is in the background, so the connections that wait for notices (kept
// on the Rust side, `notify.rs`) stay up. It does nothing else. Started and stopped from there.
class KeepAlive : Service() {
  override fun onBind(intent: Intent?): IBinder? = null

  override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
    val nm = getSystemService(NotificationManager::class.java)
    // the lowest importance: no sound, folded away; this one only says the link is held
    nm.createNotificationChannel(NotificationChannel("sambungan", "Gembala", NotificationManager.IMPORTANCE_MIN))
    val n = Notification.Builder(this, "sambungan")
      .setSmallIcon(applicationInfo.icon)
      .setContentTitle(intent?.getStringExtra("title") ?: "Gembala")
      .setOngoing(true)
      .build()
    if (Build.VERSION.SDK_INT >= 34) startForeground(2, n, ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE) else startForeground(2, n)
    // not restarted by the system alone: without the app's own code loaded there is nothing to hold
    return START_NOT_STICKY
  }
}
