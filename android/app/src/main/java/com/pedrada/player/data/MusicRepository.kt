package com.pedrada.player.data

import android.content.Context
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.map

/** Um álbum montado a partir das faixas guardadas no banco. */
data class AlbumGroup(
    val albumId: Long,
    val name: String,
    val artist: String,
    val cover: android.net.Uri?,
    val tracks: List<TrackEntity>,
) {
    val durationMs: Long get() = tracks.sumOf { it.durationMs }
}

class MusicRepository(
    private val dao: TrackDao,
    private val scanner: MusicScanner,
) {
    val tracks: Flow<List<TrackEntity>> = dao.observeAll()

    val albums: Flow<List<AlbumGroup>> = tracks.map { list -> groupAlbums(list) }

    /**
     * Atualiza o cache local com o MediaStore.
     *
     * Retorna `false` quando não há permissão; nesse caso o cache anterior é
     * mantido, para a biblioteca não sumir.
     */
    suspend fun refresh(): Boolean {
        val scanned = scanner.scan() ?: return false
        if (scanned.isEmpty()) {
            dao.clear()
            return true
        }

        // Marca todas as faixas vistas nesta varredura e remove as que sumiram
        // do aparelho, sem depender do limite de parâmetros do SQLite.
        val stamp = System.currentTimeMillis()
        dao.upsert(scanned.map { it.copy(scannedAt = stamp) })
        dao.deleteNotSeen(stamp)
        return true
    }

    suspend fun trackCount(): Int = dao.count()

    companion object {
        fun groupAlbums(tracks: List<TrackEntity>): List<AlbumGroup> =
            tracks.groupBy { albumKey(it) }
                .map { (_, list) ->
                    val first = list.first()
                    AlbumGroup(
                        albumId = first.albumId,
                        name = first.album,
                        artist = list
                            .map { it.artist }
                            .filter { it.isNotBlank() }
                            .groupingBy { it }
                            .eachCount()
                            .maxByOrNull { it.value }
                            ?.key
                            ?: "Artista desconhecido",
                        cover = first.artworkUri,
                        tracks = list.sortedWith(
                            compareBy({ it.trackNumber.takeIf { number -> number > 0 } ?: Int.MAX_VALUE }, { it.title.lowercase() }),
                        ),
                    )
                }
                .sortedWith(compareBy({ it.name.lowercase() }, { it.artist.lowercase() }))

        private fun albumKey(track: TrackEntity): String =
            if (track.albumId > 0) "id:${track.albumId}" else "name:${track.album}\u0000${track.artist}"
    }
}

/** Cria o repositório único do processo. */
fun buildRepository(context: Context): MusicRepository {
    val database = PedradaDatabase.build(context)
    return MusicRepository(database.trackDao(), MusicScanner(context))
}
