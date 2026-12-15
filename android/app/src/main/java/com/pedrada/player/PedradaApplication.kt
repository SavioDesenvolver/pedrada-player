package com.pedrada.player

import android.app.Application
import androidx.work.Constraints
import androidx.work.ExistingPeriodicWorkPolicy
import androidx.work.NetworkType
import androidx.work.PeriodicWorkRequestBuilder
import androidx.work.WorkManager
import com.pedrada.player.data.MusicRepository
import com.pedrada.player.data.buildRepository
import com.pedrada.player.update.UpdateNotifier
import com.pedrada.player.update.UpdateWorker
import java.util.concurrent.TimeUnit

class PedradaApplication : Application() {
    lateinit var repository: MusicRepository
        private set

    override fun onCreate() {
        super.onCreate()
        repository = buildRepository(this)
        UpdateNotifier.createChannel(this)
        scheduleUpdateChecks()
    }

    /**
     * Verificação de atualização a cada hora, mesmo com o app fechado.
     * A notificação só aparece quando há rede e uma versão mais nova.
     */
    private fun scheduleUpdateChecks() {
        val request = PeriodicWorkRequestBuilder<UpdateWorker>(1, TimeUnit.HOURS)
            .setConstraints(
                Constraints.Builder()
                    .setRequiredNetworkType(NetworkType.CONNECTED)
                    .build(),
            )
            .build()
        runCatching {
            WorkManager.getInstance(this).enqueueUniquePeriodicWork(
                UPDATE_WORK_NAME,
                ExistingPeriodicWorkPolicy.KEEP,
                request,
            )
        }
    }

    private companion object {
        const val UPDATE_WORK_NAME = "pedrada-update-check"
    }
}
