package com.unbagrnd.app

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.Service
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import android.os.PowerManager

class BatchForegroundService : Service() {
  private var wakeLock: PowerManager.WakeLock? = null

  override fun onCreate() {
    super.onCreate()
    val manager = getSystemService(NotificationManager::class.java)
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
      manager.createNotificationChannel(
        NotificationChannel(CHANNEL_ID, "Batch processing", NotificationManager.IMPORTANCE_LOW)
      )
    }
  }

  override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
    if (intent?.action == ACTION_STOP) {
      stopSelf()
      return START_NOT_STICKY
    }
    val notification = buildNotification()
    when {
      Build.VERSION.SDK_INT >= 35 -> startForeground(
        NOTIFICATION_ID, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PROCESSING
      )
      Build.VERSION.SDK_INT >= 34 -> startForeground(
        NOTIFICATION_ID, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE
      )
      else -> startForeground(NOTIFICATION_ID, notification)
    }
    if (wakeLock?.isHeld != true) {
      val power = getSystemService(POWER_SERVICE) as PowerManager
      wakeLock = power.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "unbagrnd:batch").apply {
        setReferenceCounted(false)
        acquire(8L * 60L * 60L * 1000L)
      }
    }
    return START_NOT_STICKY
  }

  private fun buildNotification(): Notification {
    val builder = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
      Notification.Builder(this, CHANNEL_ID)
    } else {
      @Suppress("DEPRECATION")
      Notification.Builder(this)
    }
    return builder
      .setSmallIcon(android.R.drawable.ic_menu_gallery)
      .setContentTitle("unbagrnd is processing images")
      .setContentText("Batch processing is active. Return to the app to stop it.")
      .setOngoing(true)
      .setCategory(Notification.CATEGORY_PROGRESS)
      .build()
  }

  override fun onDestroy() {
    wakeLock?.let { if (it.isHeld) it.release() }
    wakeLock = null
    super.onDestroy()
  }

  override fun onBind(intent: Intent?): IBinder? = null

  companion object {
    const val ACTION_START = "com.unbagrnd.app.BATCH_START"
    const val ACTION_STOP = "com.unbagrnd.app.BATCH_STOP"
    private const val CHANNEL_ID = "batch_processing"
    private const val NOTIFICATION_ID = 4107
  }
}
