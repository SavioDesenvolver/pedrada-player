package com.pedrada.player.update

import android.content.Context
import androidx.work.CoroutineWorker
import androidx.work.WorkerParameters

/**
 * Verifica de hora em hora se há uma nova release e, se houver, publica a
 * notificação com as ações de atualizar ou adiar.
 *
 * Falhas de rede não mudam nada: o trabalho termina com sucesso e tenta de
 * novo no próximo ciclo.
 */
class UpdateWorker(
    context: Context,
    params: WorkerParameters,
) : CoroutineWorker(context, params) {

    override suspend fun doWork(): Result {
        val context = applicationContext
        val current = installedVersion(context) ?: return Result.success()
        val checker = UpdateChecker(context)
        val info = checker.check(current) ?: return Result.success()

        if (info.version == checker.skippedVersion) return Result.success()
        if (!UpdateNotifier.shouldNotify(context, info.version)) return Result.success()

        UpdateNotifier.show(context, info.version)
        return Result.success()
    }

    private fun installedVersion(context: Context): String? {
        @Suppress("DEPRECATION")
        val info = context.packageManager.getPackageInfo(context.packageName, 0)
        return info.versionName?.takeIf { it.isNotBlank() }
    }
}
