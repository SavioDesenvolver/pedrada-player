package com.pedrada.player.data

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.media.MediaMetadataRetriever
import android.net.Uri
import android.os.Build
import android.util.Log
import android.util.LruCache
import android.util.Size
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/**
 * Carrega capas de álbum para a interface.
 *
 * O endereço `content://media/external/audio/albumart/...` ainda funciona em
 * vários aparelhos, mas foi restringido em versões recentes do Android — o
 * sistema (notificação, gerenciador de arquivos) consegue ler, o app não.
 * Por isso tentamos, em ordem:
 *
 * 1. a arte embutida no próprio arquivo de áudio;
 * 2. o thumbnail oficial do MediaStore (`loadThumbnail`);
 * 3. a URI antiga de capa do MediaStore.
 *
 * Assim a capa aparece tanto para músicas do MediaStore quanto para pastas
 * escolhidas manualmente (SAF).
 */
object AlbumArtLoader {

    private const val TAG = "PedradaArt"
    private const val CACHE_BYTES = 24 * 1024 * 1024
    private const val THUMB_PX = 512

    private val cache = object : LruCache<String, Bitmap>(CACHE_BYTES) {
        override fun sizeOf(key: String, value: Bitmap): Int = value.byteCount
    }

    /** URIs que já falharam, para não tentar decodificar a cada rolagem. */
    private val missing = object : LruCache<String, Boolean>(512) {}

    suspend fun load(context: Context, artworkUri: Uri?, audioUri: Uri?): Bitmap? =
        withContext(Dispatchers.IO) {
            val key = keyOf(artworkUri, audioUri) ?: return@withContext null
            cache.get(key)?.let { return@withContext it }
            if (missing.get(key) != null) return@withContext null

            val bitmap = fromAudioFile(context, audioUri)
                ?: fromArtworkUri(context, artworkUri)

            if (bitmap != null) {
                cache.put(key, bitmap)
            } else {
                missing.put(key, true)
            }
            bitmap
        }

    /** Descarta as falhas em cache após uma nova varredura/permissão. */
    fun clearMissing() {
        missing.evictAll()
    }

    private fun keyOf(artworkUri: Uri?, audioUri: Uri?): String? = when {
        artworkUri != null -> artworkUri.toString()
        audioUri != null -> audioUri.toString()
        else -> null
    }

    private fun fromArtworkUri(context: Context, uri: Uri?): Bitmap? {
        if (uri == null) return null
        return runCatching {
            context.contentResolver.openInputStream(uri)?.use { stream ->
                BitmapFactory.decodeStream(stream)
            }
        }.onFailure { Log.d(TAG, "Capa do MediaStore indisponível: ${it.message}") }
            .getOrNull()
    }

    private fun fromAudioFile(context: Context, uri: Uri?): Bitmap? {
        if (uri == null) return null
        embeddedPicture(context, uri)?.let { return it }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            return runCatching {
                context.contentResolver.loadThumbnail(uri, Size(THUMB_PX, THUMB_PX), null)
            }.onFailure { Log.d(TAG, "Thumbnail indisponível: ${it.message}") }
                .getOrNull()
        }
        return null
    }

    private fun embeddedPicture(context: Context, uri: Uri): Bitmap? {
        val retriever = MediaMetadataRetriever()
        return try {
            retriever.setDataSource(context, uri)
            val bytes = retriever.embeddedPicture ?: return null
            BitmapFactory.decodeByteArray(bytes, 0, bytes.size)
        } catch (error: Exception) {
            Log.d(TAG, "Sem arte embutida: ${error.message}")
            null
        } finally {
            runCatching { retriever.release() }
        }
    }
}
