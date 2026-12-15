package com.pedrada.player.update

import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.os.Build
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import com.pedrada.player.MainActivity
import com.pedrada.player.R

/**
 * Notificação de atualização disponível, com as ações "Atualizar agora" e
 * "Mais tarde". A verificação periódica é feita pelo [UpdateWorker].
 */
object UpdateNotifier {

    const val CHANNEL_ID = "pedrada_updates"
    const val NOTIFICATION_ID = 4210
    const val EXTRA_VERSION = "pedrada.update.version"
    const val EXTRA_AUTO_DOWNLOAD = "pedrada.update.auto_download"

    private const val PREFS = "pedrada_player"
    private const val KEY_SNOOZE_VERSION = "update_snoozed_version"
    private const val KEY_SNOOZE_UNTIL = "update_snoozed_until"

    /** "Mais tarde" silencia o aviso por 6 horas; depois volta a lembrar. */
    private const val SNOOZE_MS = 6 * 60 * 60 * 1000L

    fun createChannel(context: Context) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return
        val manager = context.getSystemService(NotificationManager::class.java) ?: return
        if (manager.getNotificationChannel(CHANNEL_ID) != null) return
        val channel = NotificationChannel(
            CHANNEL_ID,
            "Atualizações",
            NotificationManager.IMPORTANCE_DEFAULT,
        ).apply {
            description = "Avisa quando há uma nova versão do Pedrada Player."
        }
        manager.createNotificationChannel(channel)
    }

    fun show(context: Context, version: String) {
        createChannel(context)

        val openApp = PendingIntent.getActivity(
            context,
            version.hashCode(),
            Intent(context, MainActivity::class.java).apply {
                addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP)
                putExtra(EXTRA_VERSION, version)
            },
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val updateNow = PendingIntent.getActivity(
            context,
            version.hashCode() + 1,
            Intent(context, MainActivity::class.java).apply {
                addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP)
                putExtra(EXTRA_VERSION, version)
                putExtra(EXTRA_AUTO_DOWNLOAD, true)
            },
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val later = PendingIntent.getBroadcast(
            context,
            version.hashCode() + 2,
            Intent(context, UpdateActionReceiver::class.java).apply {
                action = UpdateActionReceiver.ACTION_SNOOZE
                putExtra(EXTRA_VERSION, version)
            },
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )

        val notification = NotificationCompat.Builder(context, CHANNEL_ID)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle("Atualização disponível")
            .setContentText("Pedrada Player $version está disponível.")
            .setStyle(
                NotificationCompat.BigTextStyle().bigText(
                    "A versão $version do Pedrada Player está disponível. " +
                        "Atualize agora ou deixe para mais tarde.",
                ),
            )
            .setContentIntent(openApp)
            .setAutoCancel(true)
            .setOnlyAlertOnce(true)
            .setPriority(NotificationCompat.PRIORITY_DEFAULT)
            .addAction(0, "Atualizar agora", updateNow)
            .addAction(0, "Mais tarde", later)
            .build()

        runCatching {
            NotificationManagerCompat.from(context).notify(NOTIFICATION_ID, notification)
        }
    }

    fun cancel(context: Context) {
        runCatching { NotificationManagerCompat.from(context).cancel(NOTIFICATION_ID) }
    }

    fun snooze(context: Context, version: String) {
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit()
            .putString(KEY_SNOOZE_VERSION, version)
            .putLong(KEY_SNOOZE_UNTIL, System.currentTimeMillis() + SNOOZE_MS)
            .apply()
    }

    fun shouldNotify(context: Context, version: String): Boolean {
        val prefs = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        val snoozedVersion = prefs.getString(KEY_SNOOZE_VERSION, null)
        val until = prefs.getLong(KEY_SNOOZE_UNTIL, 0L)
        return snoozedVersion != version || System.currentTimeMillis() >= until
    }
}
