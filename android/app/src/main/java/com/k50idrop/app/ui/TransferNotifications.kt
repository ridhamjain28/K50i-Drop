package com.k50idrop.app.ui

import android.Manifest
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.ContextCompat
import com.k50idrop.app.MainActivity
import com.k50idrop.app.R

object TransferNotifications {

    private const val CHANNEL_ID = "k50i_transfers"
    private const val UPLOAD_NOTIFICATION_ID = 4101
    private const val DOWNLOAD_NOTIFICATION_ID = 4102

    fun ensureChannel(context: Context) {
        val manager = context.getSystemService(Context.NOTIFICATION_SERVICE) as? NotificationManager ?: return
        if (manager.getNotificationChannel(CHANNEL_ID) != null) return

        val channel = NotificationChannel(
            CHANNEL_ID,
            context.getString(R.string.notification_channel_name),
            NotificationManager.IMPORTANCE_LOW,
        ).apply {
            description = context.getString(R.string.notification_channel_description)
            setShowBadge(false)
        }
        manager.createNotificationChannel(channel)
    }

    fun showUploadProgress(
        context: Context,
        title: String,
        subtitle: String,
        percent: Int,
        indeterminate: Boolean,
    ) {
        if (!canPostNotifications(context)) return
        ensureChannel(context)

        val builder = NotificationCompat.Builder(context, CHANNEL_ID)
            .setSmallIcon(android.R.drawable.stat_sys_upload)
            .setContentTitle(title)
            .setContentText(subtitle)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setProgress(100, percent.coerceIn(0, 100), indeterminate)
            .setContentIntent(mainPendingIntent(context))

        notifySafe(context, UPLOAD_NOTIFICATION_ID, builder)
    }

    fun showUploadComplete(context: Context, title: String, subtitle: String) {
        if (!canPostNotifications(context)) return
        ensureChannel(context)

        val builder = NotificationCompat.Builder(context, CHANNEL_ID)
            .setSmallIcon(android.R.drawable.stat_sys_upload_done)
            .setContentTitle(title)
            .setContentText(subtitle)
            .setAutoCancel(true)
            .setProgress(0, 0, false)
            .setContentIntent(mainPendingIntent(context))

        notifySafe(context, UPLOAD_NOTIFICATION_ID, builder)
    }

    fun showDownloadComplete(
        context: Context,
        fileName: String,
        displayPath: String,
        savedUri: Uri?,
        mimeType: String?,
    ) {
        if (!canPostNotifications(context)) return
        ensureChannel(context)

        val contentIntent = if (savedUri != null && savedUri.scheme == "content") {
            val viewIntent = Intent(Intent.ACTION_VIEW).apply {
                setDataAndType(savedUri, mimeType ?: "*/*")
                addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK)
            }
            PendingIntent.getActivity(
                context,
                2,
                viewIntent,
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
            )
        } else {
            mainPendingIntent(context)
        }

        val builder = NotificationCompat.Builder(context, CHANNEL_ID)
            .setSmallIcon(android.R.drawable.stat_sys_download_done)
            .setContentTitle("Saved $fileName")
            .setContentText(displayPath)
            .setAutoCancel(true)
            .setContentIntent(contentIntent)

        notifySafe(context, DOWNLOAD_NOTIFICATION_ID, builder)
    }

    fun showTransferError(context: Context, title: String, error: String) {
        if (!canPostNotifications(context)) return
        ensureChannel(context)

        val builder = NotificationCompat.Builder(context, CHANNEL_ID)
            .setSmallIcon(android.R.drawable.stat_notify_error)
            .setContentTitle(title)
            .setContentText(error)
            .setAutoCancel(true)
            .setProgress(0, 0, false)
            .setContentIntent(mainPendingIntent(context))

        notifySafe(context, UPLOAD_NOTIFICATION_ID, builder)
    }

    fun canPostNotifications(context: Context): Boolean {
        return if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            ContextCompat.checkSelfPermission(
                context,
                Manifest.permission.POST_NOTIFICATIONS,
            ) == PackageManager.PERMISSION_GRANTED
        } else {
            true
        }
    }

    private fun mainPendingIntent(context: Context): PendingIntent {
        val intent = Intent(context, MainActivity::class.java).apply {
            flags = Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP
        }
        return PendingIntent.getActivity(
            context,
            1,
            intent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
    }

    private fun notifySafe(
        context: Context,
        id: Int,
        builder: NotificationCompat.Builder,
    ) {
        try {
            NotificationManagerCompat.from(context).notify(id, builder.build())
        } catch (_: SecurityException) {
            // Permission revoked between check and notify
        }
    }
}
