package com.pedrada.player.data

import android.net.Uri
import androidx.room.Entity
import androidx.room.PrimaryKey

/**
 * Uma faixa de áudio encontrada no MediaStore.
 *
 * A biblioteca fica no banco local para o app abrir já com os álbuns
 * disponíveis; o MediaStore só é consultado para atualizar o cache.
 */
@Entity(tableName = "tracks")
data class TrackEntity(
    @PrimaryKey val id: Long,
    val uri: String,
    val title: String,
    val artist: String,
    val album: String,
    val albumId: Long,
    val genre: String,
    val durationMs: Long,
    val trackNumber: Int,
    val year: Int,
    val dateAdded: Long,
    val fileName: String,
    /** Momento da última varredura em que a faixa foi vista. */
    val scannedAt: Long = 0L,
) {
    val contentUri: Uri get() = Uri.parse(uri)

    /** Endereço da capa do álbum usado pelo Coil. */
    val artworkUri: Uri? get() = albumArtUri(albumId)
}

fun albumArtUri(albumId: Long): Uri? {
    if (albumId <= 0) return null
    return Uri.parse("content://media/external/audio/albumart/$albumId")
}
