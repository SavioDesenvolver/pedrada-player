package com.pedrada.player.update

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent

/** Trata a ação "Mais tarde" da notificação de atualização. */
class UpdateActionReceiver : BroadcastReceiver() {

    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action != ACTION_SNOOZE) return
        val version = intent.getStringExtra(UpdateNotifier.EXTRA_VERSION).orEmpty()
        if (version.isNotBlank()) UpdateNotifier.snooze(context, version)
        UpdateNotifier.cancel(context)
    }

    companion object {
        const val ACTION_SNOOZE = "com.pedrada.player.SNOOZE_UPDATE"
    }
}
