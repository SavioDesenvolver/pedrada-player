package com.pedrada.player

import android.app.ActivityManager
import android.app.Application
import android.content.ComponentName
import android.content.Context
import android.net.Uri
import android.os.Bundle
import android.util.Log
import android.widget.Toast
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.core.content.ContextCompat
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import androidx.media3.common.MediaItem
import androidx.media3.common.MediaMetadata
import androidx.media3.common.Player
import androidx.media3.session.MediaController
import androidx.media3.session.SessionToken
import com.google.common.util.concurrent.ListenableFuture
import com.pedrada.player.data.AlbumGroup
import com.pedrada.player.data.AlbumArtLoader
import com.pedrada.player.data.MusicRepository
import com.pedrada.player.data.TrackEntity
import com.pedrada.player.playback.PlaybackService
import com.pedrada.player.update.UpdateChecker
import com.pedrada.player.update.UpdateInfo
import com.pedrada.player.update.UpdateNotifier
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import java.io.File

data class PlayerUiState(
    val hasMedia: Boolean = false,
    val isPlaying: Boolean = false,
    val title: String = "",
    val artist: String = "",
    val album: String = "",
    val albumId: Long = -1L,
    val positionMs: Long = 0L,
    val durationMs: Long = 0L,
    val shuffle: Boolean = false,
    val repeatMode: Int = Player.REPEAT_MODE_OFF,
    val currentTrackId: Long? = null,
    val currentTrackUri: Uri? = null,
) {
    val progress: Float
        get() = if (durationMs > 0) {
            (positionMs.toFloat() / durationMs.toFloat()).coerceIn(0f, 1f)
        } else {
            0f
        }
}

class MainViewModel(application: Application) : AndroidViewModel(application) {

    private val repository: MusicRepository =
        (application as PedradaApplication).repository
    private val appContext = application.applicationContext
    private val updateChecker = UpdateChecker(appContext)

    /** Versão instalada, mostrada no diálogo de atualização. */
    val currentVersion: String = runCatching { installedVersion() }.getOrDefault("0")

    val tracks: StateFlow<List<TrackEntity>> = repository.tracks.stateIn(
        viewModelScope,
        SharingStarted.WhileSubscribed(5_000),
        emptyList(),
    )

    val albums: StateFlow<List<AlbumGroup>> = repository.albums.stateIn(
        viewModelScope,
        SharingStarted.WhileSubscribed(5_000),
        emptyList(),
    )

    private val _player = MutableStateFlow(PlayerUiState())
    val player: StateFlow<PlayerUiState> = _player.asStateFlow()

    var search by mutableStateOf("")
        private set

    var selectedAlbum by mutableStateOf<AlbumGroup?>(null)
        private set

    var showFullPlayer by mutableStateOf(false)
        private set

    var permissionGranted by mutableStateOf(false)
        private set

    var hasMusicFolder by mutableStateOf(repository.hasMusicFolder())
        private set

    var refreshing by mutableStateOf(false)
        private set

    var pendingUpdate by mutableStateOf<UpdateInfo?>(null)
        private set

    var updateDownloading by mutableStateOf(false)
        private set

    var updateError by mutableStateOf<String?>(null)
        private set

    /** APK baixado, aguardando a Activity abrir o instalador. */
    private val _installRequest = MutableStateFlow<File?>(null)
    val installRequest: StateFlow<File?> = _installRequest.asStateFlow()

    private var updateChecked = false
    private var updateChecking = false
    private var autoDownloadVersion: String? = null
    private var controllerFuture: ListenableFuture<MediaController>? = null
    private var controller: MediaController? = null
    private var connecting = false
    private var refreshQueued = false
    private var pendingPlayback: Pair<TrackEntity, List<TrackEntity>>? = null

    private val listener = object : Player.Listener {
        override fun onEvents(player: Player, events: Player.Events) {
            sync(player)
        }
    }

    init {
        viewModelScope.launch {
            while (isActive) {
                controller?.let { player ->
                    if (player.mediaItemCount > 0) {
                        runCatching {
                            _player.update {
                                it.copy(
                                    positionMs = player.currentPosition.coerceAtLeast(0L),
                                    durationMs = player.duration.takeIf { value -> value > 0 }
                                        ?: it.durationMs,
                                )
                            }
                        }
                    }
                }
                delay(500)
            }
        }
    }

    /**
     * Conecta ao serviço de mídia apenas quando necessário.
     *
     * A abertura do app não cria mais o player em segundo plano: isso evita
     * travar a primeira tela em aparelhos lentos e deixa a biblioteca abrir
     * na hora. Se já houver uma sessão ativa, a Activity pede a reconexão.
     */
    fun ensureController() {
        connectToService()
    }

    /** `true` quando o serviço de reprodução já está vivo (ex.: tocando em segundo plano). */
    fun isPlaybackServiceRunning(): Boolean {
        val manager = appContext.getSystemService(Context.ACTIVITY_SERVICE) as? ActivityManager
            ?: return false
        @Suppress("DEPRECATION")
        return manager.getRunningServices(Int.MAX_VALUE).any { info ->
            info.service.packageName == appContext.packageName &&
                info.service.className == PlaybackService::class.java.name
        }
    }

    private fun connectToService() {
        if (controller != null || connecting) return
        connecting = true
        val token = SessionToken(
            appContext,
            ComponentName(appContext, PlaybackService::class.java),
        )
        val future = runCatching {
            MediaController.Builder(appContext, token).buildAsync()
        }.getOrNull()
        if (future == null) {
            connecting = false
            return
        }
        controllerFuture = future
        future.addListener(
            {
                connecting = false
                val connected = runCatching { future.get() }.getOrNull() ?: return@addListener
                controller = connected
                connected.addListener(listener)
                runCatching { sync(connected) }
                pendingPlayback?.let { (track, queue) ->
                    pendingPlayback = null
                    playTrack(track, queue)
                }
            },
            ContextCompat.getMainExecutor(appContext),
        )
    }

    private fun sync(player: Player) {
        runCatching {
            val item = player.currentMediaItem
            val metadata = item?.mediaMetadata
            _player.value = PlayerUiState(
                hasMedia = player.mediaItemCount > 0,
                isPlaying = player.isPlaying,
                title = metadata?.title?.toString().orEmpty(),
                artist = metadata?.artist?.toString().orEmpty(),
                album = metadata?.albumTitle?.toString().orEmpty(),
                albumId = metadata?.extras?.getLong(KEY_ALBUM_ID) ?: -1L,
                positionMs = player.currentPosition.coerceAtLeast(0L),
                durationMs = player.duration.takeIf { value -> value > 0 }
                    ?: metadata?.extras?.getLong(KEY_DURATION)
                    ?: 0L,
                shuffle = player.shuffleModeEnabled,
                repeatMode = player.repeatMode,
                currentTrackId = item?.mediaId?.toLongOrNull(),
                currentTrackUri = item?.localConfiguration?.uri,
            )
        }.onFailure { error ->
            Log.w(TAG, "Não foi possível ler o estado do player", error)
        }
    }

    fun setPermission(granted: Boolean) {
        permissionGranted = granted
    }

    /** Define a pasta de músicas escolhida pelo usuário e atualiza a biblioteca. */
    fun setMusicFolder(uri: Uri?) {
        repository.saveFolder(uri)
        hasMusicFolder = uri != null
    }

    fun refreshLibrary(userInitiated: Boolean = false) {
        AlbumArtLoader.clearMissing()
        if (refreshing) {
            // Não perde um pedido feito enquanto a varredura anterior termina
            // (ex.: usuário escolhe a pasta logo depois de abrir o app).
            refreshQueued = refreshQueued || userInitiated
            return
        }
        refreshing = true
        viewModelScope.launch {
            var outcome: Boolean? = null
            try {
                outcome = repository.refresh()
            } catch (error: Exception) {
                // Uma biblioteca grande ou um provedor instável não pode
                // derrubar o app; o cache anterior continua aparecendo.
                Log.w(TAG, "Falha ao atualizar a biblioteca", error)
            } finally {
                refreshing = false
            }
            if (userInitiated && !refreshQueued) showRefreshFeedback(outcome)
            if (refreshQueued) {
                refreshQueued = false
                refreshLibrary(userInitiated)
            }
        }
    }

    /**
     * Explica o resultado da atualização. Sem isso, tocar em "Procurar músicas"
     * quando nada aparece dava a impressão de que o botão não funcionava.
     */
    private suspend fun showRefreshFeedback(outcome: Boolean?) {
        val message = when {
            outcome == null -> "Não foi possível atualizar a biblioteca. Tente novamente."
            !outcome -> "Permita o acesso aos áudios ou escolha uma pasta de músicas."
            else -> {
                val count = runCatching { repository.trackCount() }.getOrDefault(0)
                if (count == 0) {
                    "Nenhuma música encontrada. Toque em \"Escolher pasta\" ou adicione áudios ao aparelho."
                } else {
                    "$count ${if (count == 1) "música encontrada" else "músicas encontradas"}."
                }
            }
        }
        Toast.makeText(appContext, message, Toast.LENGTH_LONG).show()
    }

    /**
     * Consulta a última release do GitHub. Roda em segundo plano e falha em
     * silêncio (sem internet, rate limit etc.), então a abertura nunca trava.
     *
     * @param autoDownloadVersion versão pedida pela notificação ("Atualizar
     * agora"); ao encontrá-la, o download começa sem precisar de outro toque.
     * @param force refaz a consulta mesmo que já tenha sido feita nesta sessão.
     */
    fun checkForUpdates(autoDownloadVersion: String? = null, force: Boolean = false) {
        if (autoDownloadVersion != null) this.autoDownloadVersion = autoDownloadVersion

        val known = pendingUpdate
        if (known != null) {
            val requested = this.autoDownloadVersion
            this.autoDownloadVersion = null
            if (known.version == requested) downloadUpdate()
            return
        }
        if (updateChecking) return
        if (!force && updateChecked && this.autoDownloadVersion == null) return

        updateChecked = true
        updateChecking = true
        viewModelScope.launch {
            try {
                val info = updateChecker.check(currentVersion)
                if (info != null && info.version != updateChecker.skippedVersion) {
                    pendingUpdate = info
                    if (info.version == this@MainViewModel.autoDownloadVersion) {
                        this@MainViewModel.autoDownloadVersion = null
                        downloadUpdate()
                    }
                }
            } finally {
                updateChecking = false
                this@MainViewModel.autoDownloadVersion = null
            }
        }
    }

    /** Baixa o APK da release para o cache e pede a instalação. */
    fun downloadUpdate() {
        val info = pendingUpdate ?: return
        if (updateDownloading) return
        updateDownloading = true
        updateError = null
        UpdateNotifier.cancel(appContext)
        viewModelScope.launch {
            try {
                val apk = updateChecker.download(info)
                pendingUpdate = null
                _installRequest.value = apk
            } catch (error: Exception) {
                Log.w(TAG, "Falha ao baixar a atualização", error)
                updateError =
                    "Não foi possível baixar a atualização. Verifique sua conexão e tente de novo."
            } finally {
                updateDownloading = false
            }
        }
    }

    /** "Lembrar depois": ignora esta versão até sair uma mais nova. */
    fun skipUpdate() {
        pendingUpdate?.let { updateChecker.skipVersion(it.version) }
        pendingUpdate = null
        updateError = null
        UpdateNotifier.cancel(appContext)
    }

    /** Fecha o diálogo sem ignorar a versão (ex.: depois de uma falha). */
    fun dismissUpdate() {
        pendingUpdate = null
        updateError = null
        UpdateNotifier.cancel(appContext)
    }

    fun consumeInstall() {
        _installRequest.value = null
    }

    private fun installedVersion(): String {
        @Suppress("DEPRECATION")
        val info = appContext.packageManager.getPackageInfo(appContext.packageName, 0)
        return info.versionName.orEmpty().ifBlank { "0" }
    }

    fun updateSearch(value: String) {
        search = value
    }

    fun openAlbum(album: AlbumGroup?) {
        selectedAlbum = album
    }

    fun openFullPlayer(open: Boolean) {
        showFullPlayer = open
    }

    fun playTrack(track: TrackEntity, queue: List<TrackEntity>) {
        val player = controller
        if (player == null) {
            pendingPlayback = track to queue
            ensureController()
            return
        }
        val index = queue.indexOfFirst { it.id == track.id }.coerceAtLeast(0)
        player.setMediaItems(queue.map { it.toMediaItem() }, index, 0L)
        player.prepare()
        player.play()
    }

    fun playAlbum(album: AlbumGroup) {
        album.tracks.firstOrNull()?.let { playTrack(it, album.tracks) }
    }

    fun togglePlayPause() {
        val player = controller ?: return
        if (player.isPlaying) {
            player.pause()
        } else {
            if (player.playbackState == Player.STATE_IDLE) {
                player.prepare()
            }
            player.play()
        }
    }

    fun next() {
        controller?.seekToNext()
    }

    fun previous() {
        controller?.seekToPrevious()
    }

    fun seekTo(positionMs: Long) {
        controller?.seekTo(positionMs)
    }

    fun toggleShuffle() {
        val player = controller ?: return
        player.shuffleModeEnabled = !player.shuffleModeEnabled
    }

    fun cycleRepeat() {
        val player = controller ?: return
        player.repeatMode = when (player.repeatMode) {
            Player.REPEAT_MODE_OFF -> Player.REPEAT_MODE_ALL
            Player.REPEAT_MODE_ALL -> Player.REPEAT_MODE_ONE
            else -> Player.REPEAT_MODE_OFF
        }
    }

    fun playNextInLibrary(track: TrackEntity) {
        controller?.let {
            val item = track.toMediaItem()
            it.addMediaItem(item)
            it.seekToNextMediaItem()
            it.prepare()
            it.play()
        }
    }

    override fun onCleared() {
        controller?.removeListener(listener)
        controllerFuture?.let { MediaController.releaseFuture(it) }
        controllerFuture = null
        controller = null
        super.onCleared()
    }

    private fun TrackEntity.toMediaItem(): MediaItem {
        val extras = Bundle().apply {
            putLong(KEY_ALBUM_ID, albumId)
            putLong(KEY_DURATION, durationMs)
        }
        val metadata = MediaMetadata.Builder()
            .setTitle(title)
            .setArtist(artist)
            .setAlbumTitle(album)
            .setArtworkUri(artworkUri)
            .setIsBrowsable(false)
            .setIsPlayable(true)
            .setExtras(extras)
            .build()
        return MediaItem.Builder()
            .setMediaId(id.toString())
            .setUri(contentUri)
            .setMediaMetadata(metadata)
            .build()
    }

    companion object {
        private const val TAG = "PedradaPlayer"
        private const val KEY_ALBUM_ID = "pedrada.album_id"
        private const val KEY_DURATION = "pedrada.duration"
    }
}
