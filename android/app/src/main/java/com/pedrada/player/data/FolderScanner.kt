package com.pedrada.player.data

import android.content.Context
import android.media.MediaMetadataRetriever
import android.net.Uri
import android.util.Log
import androidx.documentfile.provider.DocumentFile
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.security.MessageDigest

/**
 * Lê músicas de uma pasta escolhida pelo usuário (Storage Access Framework).
 *
 * O MediaStore não indexa todos os arquivos de áudio — por exemplo, músicas
 * copiadas para pastas próprias ou vindas de outros aplicativos. Com uma pasta
 * autorizada, o app funciona mesmo quando a varredura do sistema vem vazia.
 */
class FolderScanner(private val context: Context) {

    private val prefs = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

    fun savedFolder(): Uri? = prefs.getString(KEY_FOLDER, null)?.let(Uri::parse)

    fun saveFolder(uri: Uri?) {
        prefs.edit().apply {
            if (uri == null) remove(KEY_FOLDER) else putString(KEY_FOLDER, uri.toString())
        }.apply()
    }

    suspend fun scan(): List<TrackEntity> = withContext(Dispatchers.IO) {
        val uri = savedFolder() ?: return@withContext emptyList()
        val root = DocumentFile.fromTreeUri(context, uri)
        if (root == null || !root.canRead()) {
            // A permissão pode ter sido revogada (app desinstalado/limpo).
            saveFolder(null)
            return@withContext emptyList()
        }

        val tracks = ArrayList<TrackEntity>()
        try {
            walk(root, tracks, depth = 0)
        } catch (error: SecurityException) {
            Log.w(TAG, "Sem permissão para a pasta escolhida; limpando seleção", error)
            saveFolder(null)
        } catch (error: Exception) {
            Log.w(TAG, "Falha ao ler a pasta de músicas", error)
        }
        tracks
    }

    private fun walk(directory: DocumentFile, out: MutableList<TrackEntity>, depth: Int) {
        if (depth > MAX_DEPTH || out.size >= MAX_TRACKS) return
        for (child in directory.listFiles()) {
            if (out.size >= MAX_TRACKS) return
            if (child.isDirectory) {
                walk(child, out, depth + 1)
            } else if (isAudio(child)) {
                read(child)?.let { out += it }
            }
        }
    }

    private fun isAudio(file: DocumentFile): Boolean {
        val type = file.type?.lowercase().orEmpty()
        if (type.startsWith("audio/")) return true
        val name = file.name?.lowercase().orEmpty()
        return AUDIO_EXTENSIONS.any { name.endsWith(it) }
    }

    private fun read(file: DocumentFile): TrackEntity? {
        val uri = file.uri
        val fileName = file.name ?: return null
        val retriever = MediaMetadataRetriever()
        return try {
            context.contentResolver.openFileDescriptor(uri, "r")?.use { descriptor ->
                retriever.setDataSource(descriptor.fileDescriptor)
            } ?: return null

            val title = retriever.extractMetadata(MediaMetadataRetriever.METADATA_KEY_TITLE)
                ?.takeIf { it.isNotBlank() }
                ?: fileName.substringBeforeLast('.').ifBlank { "Faixa" }
            val artist = retriever.extractMetadata(MediaMetadataRetriever.METADATA_KEY_ARTIST)
                ?.takeIf { it.isNotBlank() && it != UNKNOWN }
                ?: "Artista desconhecido"
            val album = retriever.extractMetadata(MediaMetadataRetriever.METADATA_KEY_ALBUM)
                ?.takeIf { it.isNotBlank() }
                ?: file.parentFile?.name?.takeIf { it.isNotBlank() }
                ?: "Álbum desconhecido"
            val duration = retriever
                .extractMetadata(MediaMetadataRetriever.METADATA_KEY_DURATION)
                ?.toLongOrNull() ?: 0L
            val trackNumber = retriever
                .extractMetadata(MediaMetadataRetriever.METADATA_KEY_CD_TRACK_NUMBER)
                ?.substringBefore('/')?.trim()?.toIntOrNull() ?: 0
            val year = retriever
                .extractMetadata(MediaMetadataRetriever.METADATA_KEY_YEAR)
                ?.toIntOrNull() ?: 0
            val genre = retriever
                .extractMetadata(MediaMetadataRetriever.METADATA_KEY_GENRE).orEmpty()

            TrackEntity(
                id = folderId(uri.toString()),
                uri = uri.toString(),
                title = title,
                artist = artist,
                album = album,
                albumId = 0L,
                genre = genre,
                durationMs = duration,
                trackNumber = trackNumber.coerceAtLeast(0),
                year = year,
                dateAdded = file.lastModified() / 1000,
                fileName = fileName,
            )
        } catch (error: Exception) {
            Log.w(TAG, "Ignorando áudio ilegível: $fileName", error)
            null
        } finally {
            runCatching { retriever.release() }
        }
    }

    companion object {
        private const val TAG = "PedradaFolder"
        private const val PREFS = "pedrada_player"
        private const val KEY_FOLDER = "music_folder_uri"
        private const val MAX_DEPTH = 12
        private const val MAX_TRACKS = 5000
        private const val UNKNOWN = "<unknown>"

        private val AUDIO_EXTENSIONS = listOf(
            ".mp3", ".m4a", ".m4b", ".aac", ".flac", ".wav", ".ogg", ".opus", ".wma", ".mp4", ".3gp",
        )

        /** Id negativo e estável, para não colidir com os ids do MediaStore. */
        internal fun folderId(value: String): Long {
            val digest = MessageDigest.getInstance("SHA-256").digest(value.toByteArray())
            var hash = 0L
            for (index in 0 until 8) {
                hash = (hash shl 8) or (digest[index].toLong() and 0xff)
            }
            return if (hash == 0L) -1L else -hash
        }
    }
}
