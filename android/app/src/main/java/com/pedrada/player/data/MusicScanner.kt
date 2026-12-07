package com.pedrada.player.data

import android.content.ContentUris
import android.content.Context
import android.os.Build
import android.provider.MediaStore
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/**
 * Lê as faixas de áudio do MediaStore.
 *
 * Usar o índice do sistema evita varrer pastas e faz músicas adicionadas por
 * outros apps aparecerem na próxima atualização da biblioteca.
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
            append(MediaStore.Audio.Media.IS_MUSIC).append(" != 0")
            append(" AND ").append(MediaStore.Audio.Media.DURATION).append(" > 1000")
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
                val idColumn = cursor.getColumnIndexOrThrow(MediaStore.Audio.Media._ID)
                val titleColumn = cursor.getColumnIndexOrThrow(MediaStore.Audio.Media.TITLE)
                val artistColumn = cursor.getColumnIndexOrThrow(MediaStore.Audio.Media.ARTIST)
                val albumColumn = cursor.getColumnIndexOrThrow(MediaStore.Audio.Media.ALBUM)
                val albumIdColumn = cursor.getColumnIndexOrThrow(MediaStore.Audio.Media.ALBUM_ID)
                val genreColumn = cursor.getColumnIndexOrThrow(MediaStore.Audio.Media.GENRE)
                val durationColumn = cursor.getColumnIndexOrThrow(MediaStore.Audio.Media.DURATION)
                val trackColumn = cursor.getColumnIndexOrThrow(MediaStore.Audio.Media.TRACK)
                val yearColumn = cursor.getColumnIndexOrThrow(MediaStore.Audio.Media.YEAR)
                val addedColumn = cursor.getColumnIndexOrThrow(MediaStore.Audio.Media.DATE_ADDED)
                val nameColumn = cursor.getColumnIndexOrThrow(MediaStore.Audio.Media.DISPLAY_NAME)

                while (cursor.moveToNext()) {
                    val id = cursor.getLong(idColumn)
                    val albumId = cursor.getLong(albumIdColumn)
                    val fileName = cursor.getString(nameColumn).orEmpty()
                    tracks += TrackEntity(
                        id = id,
                        uri = ContentUris.withAppendedId(collection, id).toString(),
                        title = cursor.getString(titleColumn)?.takeIf { it.isNotBlank() }
                            ?: fileName.substringBeforeLast('.'),
                        artist = cursor.getString(artistColumn)?.cleanArtist() ?: "Artista desconhecido",
                        album = cursor.getString(albumColumn)?.takeIf { it.isNotBlank() }
                            ?: "Álbum desconhecido",
                        albumId = albumId,
                        genre = cursor.getString(genreColumn).orEmpty(),
                        durationMs = cursor.getLong(durationColumn),
                        // O MediaStore usa "faixa * 1000 + disco".
                        trackNumber = (cursor.getInt(trackColumn) / 1000).coerceAtLeast(0),
                        year = cursor.getInt(yearColumn),
                        dateAdded = cursor.getLong(addedColumn),
                        fileName = fileName,
                    )
                }
            }
        } catch (_: SecurityException) {
            return@withContext null
        }

        tracks
    }

    private fun String.cleanArtist(): String =
        if (this == MediaStore.UNKNOWN_STRING || this.isBlank()) {
            "Artista desconhecido"
        } else {
            this
        }
}
