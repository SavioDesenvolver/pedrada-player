package com.pedrada.player.update

import android.content.Context
import android.util.Log
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONObject
import java.io.File
import java.io.FileOutputStream
import java.io.IOException
import java.net.HttpURLConnection
import java.net.URL

/** Dados de uma versão mais nova publicada no GitHub. */
data class UpdateInfo(
    val version: String,
    val apkUrl: String,
    val releaseUrl: String,
    val sizeBytes: Long,
)

/**
 * Consulta as releases do GitHub para saber se há uma versão nova do APK.
 *
 * A verificação acontece em segundo plano e falha em silêncio quando não há
 * internet: abrir o app nunca deve ficar preso esperando a rede.
 */
class UpdateChecker(private val context: Context) {

    private val prefs = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

    /** Versão que o usuário pediu para não ser lembrada de novo. */
    val skippedVersion: String? get() = prefs.getString(KEY_SKIPPED, null)

    fun skipVersion(version: String) {
        prefs.edit().putString(KEY_SKIPPED, version).apply()
    }

    suspend fun check(currentVersion: String): UpdateInfo? = withContext(Dispatchers.IO) {
        val connection = (URL(LATEST_URL).openConnection() as HttpURLConnection).apply {
            connectTimeout = 8_000
            readTimeout = 8_000
            instanceFollowRedirects = true
            setRequestProperty("Accept", "application/vnd.github+json")
            setRequestProperty("User-Agent", USER_AGENT)
        }
        try {
            if (connection.responseCode != HttpURLConnection.HTTP_OK) {
                return@withContext null
            }
            val body = connection.inputStream.bufferedReader().use { it.readText() }
            val json = JSONObject(body)
            val version = json.optString("tag_name").trim()
                .removePrefix("v")
                .removePrefix("V")
                .trim()
            if (version.isBlank() || !isNewer(version, currentVersion)) {
                Log.d(TAG, "Sem atualização: instalada $currentVersion, release ${version.ifBlank { "?" }}")
                return@withContext null
            }

            val assets = json.optJSONArray("assets") ?: return@withContext null
            var apkUrl: String? = null
            var size = 0L
            for (index in 0 until assets.length()) {
                val asset = assets.optJSONObject(index) ?: continue
                if (asset.optString("name") == APK_ASSET_NAME) {
                    apkUrl = asset.optString("browser_download_url")
                        .takeIf { it.isNotBlank() }
                    size = asset.optLong("size")
                    break
                }
            }
            val downloadUrl = apkUrl ?: return@withContext null
            UpdateInfo(
                version = version,
                apkUrl = downloadUrl,
                releaseUrl = json.optString("html_url"),
                sizeBytes = size,
            )
        } catch (error: Exception) {
            Log.d(TAG, "Verificação de atualização indisponível: ${error.message}")
            null
        } finally {
            connection.disconnect()
        }
    }

    /** Baixa o APK para o cache interno e devolve o arquivo pronto para instalar. */
    suspend fun download(info: UpdateInfo): File = withContext(Dispatchers.IO) {
        val directory = File(context.cacheDir, "updates").apply { mkdirs() }
        val target = File(directory, "pedrada-player-${info.version}.apk")
        if (target.exists()) target.delete()
        // Remove APKs de versões anteriores para o cache não crescer sem limite.
        directory.listFiles()?.forEach { old -> if (old != target) old.delete() }

        val connection = (URL(info.apkUrl).openConnection() as HttpURLConnection).apply {
            connectTimeout = 15_000
            readTimeout = 60_000
            instanceFollowRedirects = true
            setRequestProperty("Accept", "application/octet-stream")
            setRequestProperty("User-Agent", USER_AGENT)
        }
        try {
            val code = connection.responseCode
            if (code !in 200..299) throw IOException("Falha no download (HTTP $code)")
            connection.inputStream.use { input ->
                FileOutputStream(target).use { output -> input.copyTo(output) }
            }
        } catch (error: Exception) {
            target.delete()
            throw error
        } finally {
            connection.disconnect()
        }

        if (target.length() <= 0L) {
            target.delete()
            throw IOException("O APK baixado está vazio")
        }
        // Um APK é um ZIP: começa com "PK". Evita abrir um arquivo de erro.
        val header = ByteArray(2)
        target.inputStream().use { it.read(header) }
        if (header[0] != 'P'.code.toByte() || header[1] != 'K'.code.toByte()) {
            target.delete()
            throw IOException("O arquivo baixado não é um APK válido")
        }
        target
    }

    private fun isNewer(latest: String, current: String): Boolean {
        val a = numbers(latest)
        val b = numbers(current)
        val size = maxOf(a.size, b.size)
        for (index in 0 until size) {
            val left = a.getOrElse(index) { 0 }
            val right = b.getOrElse(index) { 0 }
            if (left != right) return left > right
        }
        return false
    }

    private fun numbers(version: String): List<Int> =
        version.split('.', '-', '+', '_').mapNotNull { part ->
            part.takeWhile(Char::isDigit).toIntOrNull()
        }

    private companion object {
        const val TAG = "PedradaUpdate"
        const val PREFS = "pedrada_player"
        const val KEY_SKIPPED = "skipped_update_version"
        const val APK_ASSET_NAME = "pedrada-player-android.apk"
        const val USER_AGENT = "PedradaPlayer-Android"
        const val LATEST_URL =
            "https://api.github.com/repos/SavioDesenvolver/pedrada-player/releases/latest"
    }
}
