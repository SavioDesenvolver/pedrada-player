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
    private val folderScanner: FolderScanner,
) {
    val tracks: Flow<List<TrackEntity>> = dao.observeAll()

    val albums: Flow<List<AlbumGroup>> = tracks.map { list -> groupAlbums(list) }

    /**
     * Atualiza o cache local com o MediaStore e com a pasta escolhida.
     *
     * Retorna `false` quando não há permissão e nenhuma pasta foi autorizada;
     * nesse caso o cache anterior é mantido, para a biblioteca não sumir.
     */
    suspend fun refresh(): Boolean {
        val media = scanner.scan() // null quando falta permissão de áudio
        val folder = folderScanner.scan()
        if (media == null && folder.isEmpty()) return false

        val scanned = dedupe(media.orEmpty() + folder)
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

    /** Guarda (ou limpa) a pasta de músicas autorizada pelo usuário. */
    fun saveFolder(uri: android.net.Uri?) = folderScanner.saveFolder(uri)

    fun hasMusicFolder(): Boolean = folderScanner.savedFolder() != null

    suspend fun trackCount(): Int = dao.count()

    companion object {
        /**
         * Remove duplicatas quando o mesmo arquivo aparece no MediaStore e na
         * pasta escolhida. O MediaStore vem primeiro, então fica com a capa.
         */
        private fun dedupe(list: List<TrackEntity>): List<TrackEntity> {
            val seen = HashSet<String>()
            val result = ArrayList<TrackEntity>(list.size)
            for (track in list) {
                if (track.fileName.isBlank()) {
                    result += track
                    continue
                }
                val key = track.fileName.lowercase() + "|" + (track.durationMs / 1000)
                if (seen.add(key)) result += track
            }
            return result
        }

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
    return MusicRepository(
        dao = database.trackDao(),
        scanner = MusicScanner(context),
        folderScanner = FolderScanner(context),
    )
}
