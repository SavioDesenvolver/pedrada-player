package com.pedrada.player.data

import android.content.ContentUris
import android.content.Context
import android.database.Cursor
import android.os.Build
import android.provider.MediaStore
import android.util.Log
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/**
 * Lê as faixas de áudio do MediaStore.
 *
 * Usar o índice do sistema evita varrer pastas e faz músicas adicionadas por
 * outros apps aparecerem na próxima atualização da biblioteca.
 *
 * A leitura é defensiva: alguns aparelhos expõem colunas diferentes ou
 * devolvem linhas incompletas. Nesses casos a faixa é ignorada e o cache
 * anterior continua valendo, em vez de derrubar o aplicativo.
 */
class MusicScanner(private val context: Context) {

    /** Retorna `null` quando o app ainda não tem permissão de leitura. */
    suspend fun scan(): List<TrackEntity>? = withContext(Dispatchers.IO) {
        val collection = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            MediaStore.Audio.Media.getContentUri(MediaStore.VOLUME_EXTERNAL)
        } else {
            MediaStore.Audio.Media.EXTERNAL_CONTENT_URI
        }

        val projection = arrayOf(
            MediaStore.Audio.Media._ID,
            MediaStore.Audio.Media.TITLE,
            MediaStore.Audio.Media.ARTIST,
            MediaStore.Audio.Media.ALBUM,
            MediaStore.Audio.Media.ALBUM_ID,
            MediaStore.Audio.Media.GENRE,
            MediaStore.Audio.Media.DURATION,
            MediaStore.Audio.Media.TRACK,
            MediaStore.Audio.Media.YEAR,
            MediaStore.Audio.Media.DATE_ADDED,
            MediaStore.Audio.Media.DISPLAY_NAME,
        )

        val selection = buildString {
            // Não exige IS_MUSIC: aparelhos e apps de origem variam, e muitas
            // músicas reais ficam marcadas como "não música". Também aceita
            // duração desconhecida (0), filtrando só efeitos muito curtos abaixo.
            append(MediaStore.Audio.Media._ID).append(" > 0")
        }

        val tracks = ArrayList<TrackEntity>()
        try {
            context.contentResolver.query(
                collection,
                projection,
                selection,
                null,
                "${MediaStore.Audio.Media.ALBUM} COLLATE NOCASE, " +
                    "${MediaStore.Audio.Media.TRACK}, ${MediaStore.Audio.Media.TITLE} COLLATE NOCASE",
            )?.use { cursor ->
                val idColumn = cursor.getColumnIndex(MediaStore.Audio.Media._ID)
                if (idColumn < 0) return@withContext null

                while (cursor.moveToNext()) {
                    val id = cursor.getLong(idColumn)
                    val durationMs = cursor.longOrZero(MediaStore.Audio.Media.DURATION)
                    // Ignora bipes/efeitos muito curtos, mas mantém duração 0
                    // (arquivo sem metadados) para não esconder músicas.
                    if (durationMs in 1..999) continue
                    val fileName = cursor.stringOrNull(MediaStore.Audio.Media.DISPLAY_NAME).orEmpty()
                    val title = cursor.stringOrNull(MediaStore.Audio.Media.TITLE)
                        ?.takeIf { it.isNotBlank() }
                        ?: fileName.substringBeforeLast('.').ifBlank { "Faixa $id" }
                    val artist = cursor.stringOrNull(MediaStore.Audio.Media.ARTIST)
                        ?.cleanArtist()
                        ?: "Artista desconhecido"
                    val album = cursor.stringOrNull(MediaStore.Audio.Media.ALBUM)
                        ?.takeIf { it.isNotBlank() }
                        ?: "Álbum desconhecido"

                    tracks += TrackEntity(
                        id = id,
                        uri = ContentUris.withAppendedId(collection, id).toString(),
                        title = title,
                        artist = artist,
                        album = album,
                        albumId = cursor.longOrZero(MediaStore.Audio.Media.ALBUM_ID),
                        genre = cursor.stringOrNull(MediaStore.Audio.Media.GENRE).orEmpty(),
                        durationMs = durationMs,
                        // O MediaStore usa "faixa * 1000 + disco".
                        trackNumber = (cursor.intOrZero(MediaStore.Audio.Media.TRACK) / 1000)
                            .coerceAtLeast(0),
                        year = cursor.intOrZero(MediaStore.Audio.Media.YEAR),
                        dateAdded = cursor.longOrZero(MediaStore.Audio.Media.DATE_ADDED),
                        fileName = fileName,
                    )
                }
            }
        } catch (error: SecurityException) {
            return@withContext null
        } catch (error: Exception) {
            // Coluna ausente, linha corrompida ou provedor instável: mantém o
            // cache anterior em vez de encerrar o app.
            Log.w(TAG, "Falha ao ler o MediaStore; mantendo a biblioteca salva", error)
            return@withContext null
        }

        tracks
    }

    private fun Cursor.stringOrNull(column: String): String? {
        val index = getColumnIndex(column)
        return if (index < 0 || isNull(index)) null else getString(index)
    }

    private fun Cursor.longOrZero(column: String): Long {
        val index = getColumnIndex(column)
        return if (index < 0 || isNull(index)) 0L else getLong(index)
    }

    private fun Cursor.intOrZero(column: String): Int {
        val index = getColumnIndex(column)
        return if (index < 0 || isNull(index)) 0 else getInt(index)
    }

    private fun String.cleanArtist(): String =
        if (this == MediaStore.UNKNOWN_STRING || this.isBlank()) {
            "Artista desconhecido"
        } else {
            this
        }

    private companion object {
        const val TAG = "PedradaScanner"
    }
}
