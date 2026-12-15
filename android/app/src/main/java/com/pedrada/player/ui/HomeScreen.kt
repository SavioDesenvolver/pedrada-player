package com.pedrada.player.ui

import android.graphics.Bitmap
import android.net.Uri
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.ArrowBack
import androidx.compose.material.icons.rounded.Album
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.FolderOpen
import androidx.compose.material.icons.rounded.KeyboardArrowDown
import androidx.compose.material.icons.rounded.LibraryMusic
import androidx.compose.material.icons.rounded.MusicNote
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material.icons.rounded.Repeat
import androidx.compose.material.icons.rounded.RepeatOne
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material.icons.rounded.Shuffle
import androidx.compose.material.icons.rounded.SkipNext
import androidx.compose.material.icons.rounded.SkipPrevious
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledIconButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TextField
import androidx.compose.material3.TextFieldDefaults
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.media3.common.Player
import com.pedrada.player.MainViewModel
import com.pedrada.player.PlayerUiState
import com.pedrada.player.R
import com.pedrada.player.data.AlbumArtLoader
import com.pedrada.player.data.AlbumGroup
import com.pedrada.player.data.TrackEntity
import com.pedrada.player.data.albumArtUri
import com.pedrada.player.ui.theme.PedradaColors
import java.text.Normalizer

@Composable
fun HomeScreen(
    viewModel: MainViewModel,
    onRequestPermission: () -> Unit,
    onPickFolder: () -> Unit,
) {
    val tracks by viewModel.tracks.collectAsStateWithLifecycle()
    val albums by viewModel.albums.collectAsStateWithLifecycle()
    val player by viewModel.player.collectAsStateWithLifecycle()
    val selectedAlbum = viewModel.selectedAlbum
    val showFullPlayer = viewModel.showFullPlayer

    BackHandler(enabled = selectedAlbum != null && !showFullPlayer) {
        viewModel.openAlbum(null)
    }

    Scaffold(
        containerColor = PedradaColors.Background,
        bottomBar = {
            if (player.hasMedia) {
                MiniPlayer(
                    player = player,
                    onOpen = { viewModel.openFullPlayer(true) },
                    onToggle = viewModel::togglePlayPause,
                    onNext = viewModel::next,
                )
            }
        },
    ) { padding ->
        if (selectedAlbum != null) {
            AlbumDetailScreen(
                album = selectedAlbum,
                player = player,
                modifier = Modifier.padding(padding),
                onBack = { viewModel.openAlbum(null) },
                onPlayAlbum = { viewModel.playAlbum(selectedAlbum) },
                onPlayTrack = { track ->
                    viewModel.playTrack(track, selectedAlbum.tracks)
                },
            )
        } else {
            LibraryScreen(
                tracks = tracks,
                albums = albums,
                player = player,
                search = viewModel.search,
                permissionGranted = viewModel.permissionGranted,
                hasMusicFolder = viewModel.hasMusicFolder,
                refreshing = viewModel.refreshing,
                modifier = Modifier.padding(padding),
                onSearchChange = viewModel::updateSearch,
                onRefresh = { viewModel.refreshLibrary(userInitiated = true) },
                onRequestPermission = onRequestPermission,
                onPickFolder = onPickFolder,
                onPlayTrack = { track, queue -> viewModel.playTrack(track, queue) },
                onOpenAlbum = { album -> viewModel.openAlbum(album) },
            )
        }
    }

    if (showFullPlayer && player.hasMedia) {
        FullPlayerSheet(
            player = player,
            onDismiss = { viewModel.openFullPlayer(false) },
            onToggle = viewModel::togglePlayPause,
            onNext = viewModel::next,
            onPrevious = viewModel::previous,
            onSeek = viewModel::seekTo,
            onShuffle = viewModel::toggleShuffle,
            onRepeat = viewModel::cycleRepeat,
        )
    }

    val pendingUpdate = viewModel.pendingUpdate
    if (pendingUpdate != null) {
        UpdateDialog(
            version = pendingUpdate.version,
            currentVersion = viewModel.currentVersion,
            downloading = viewModel.updateDownloading,
            error = viewModel.updateError,
            onUpdate = viewModel::downloadUpdate,
            onLater = viewModel::skipUpdate,
            onDismiss = viewModel::dismissUpdate,
        )
    }
}

/**
 * Diálogo mostrado ao abrir o app quando o GitHub tem uma versão mais nova.
 * "Lembrar depois" guarda a versão ignorada; se o download falhar, o usuário
 * pode tentar de novo sem que a versão fique marcada como ignorada.
 */
@Composable
private fun UpdateDialog(
    version: String,
    currentVersion: String,
    downloading: Boolean,
    error: String?,
    onUpdate: () -> Unit,
    onLater: () -> Unit,
    onDismiss: () -> Unit,
) {
    AlertDialog(
        onDismissRequest = {
            if (!downloading) {
                if (error == null) onLater() else onDismiss()
            }
        },
        containerColor = PedradaColors.Panel,
        titleContentColor = PedradaColors.Text,
        textContentColor = PedradaColors.Muted,
        title = {
            Text(
                text = if (error == null) "Atualização disponível" else "Não foi possível atualizar",
                fontWeight = FontWeight.SemiBold,
            )
        },
        text = {
            Column {
                Text(
                    text = when {
                        downloading -> "Baixando a versão $version…"
                        error != null -> error
                        else -> "A versão $version do Pedrada Player está disponível. " +
                            "Você está na $currentVersion."
                    },
                    fontSize = 14.sp,
                )
                if (downloading) {
                    Spacer(Modifier.height(16.dp))
                    LinearProgressIndicator(
                        modifier = Modifier.fillMaxWidth(),
                        color = PedradaColors.Accent,
                        trackColor = PedradaColors.Background,
                    )
                }
            }
        },
        confirmButton = {
            if (!downloading) {
                TextButton(onClick = onUpdate) {
                    Text(
                        text = if (error == null) "Atualizar" else "Tentar de novo",
                        color = PedradaColors.Accent,
                        fontWeight = FontWeight.SemiBold,
                    )
                }
            }
        },
        dismissButton = {
            if (!downloading) {
                TextButton(onClick = if (error == null) onLater else onDismiss) {
                    Text(
                        text = if (error == null) "Lembrar depois" else "Fechar",
                        color = PedradaColors.Muted,
                    )
                }
            }
        },
    )
}

// ---------------------------------------------------------------------------
// Biblioteca
// ---------------------------------------------------------------------------

@Composable
private fun LibraryScreen(
    tracks: List<TrackEntity>,
    albums: List<AlbumGroup>,
    player: PlayerUiState,
    search: String,
    permissionGranted: Boolean,
    hasMusicFolder: Boolean,
    refreshing: Boolean,
    modifier: Modifier = Modifier,
    onSearchChange: (String) -> Unit,
    onRefresh: () -> Unit,
    onRequestPermission: () -> Unit,
    onPickFolder: () -> Unit,
    onPlayTrack: (TrackEntity, List<TrackEntity>) -> Unit,
    onOpenAlbum: (AlbumGroup) -> Unit,
) {
    var tab by rememberSaveable { mutableStateOf(0) }
    val visibleTracks = remember(tracks, search) { filterTracks(tracks, search) }
    val visibleAlbums = remember(albums, search) { filterAlbums(albums, search) }

    Column(modifier.fillMaxSize()) {
        Header(
            trackCount = tracks.size,
            albumCount = albums.size,
            refreshing = refreshing,
            onRefresh = onRefresh,
            onPickFolder = onPickFolder,
        )
        SearchField(value = search, onValueChange = onSearchChange)
        SegmentedTabs(selected = tab, onSelect = { tab = it })
        Spacer(Modifier.height(4.dp))

        when {
            !permissionGranted && !hasMusicFolder -> EmptyState(
                icon = Icons.Rounded.LibraryMusic,
                title = "Acesso à biblioteca",
                message = "O Pedrada Player precisa ler os áudios do aparelho para montar seus álbuns. Você também pode escolher a pasta onde estão suas músicas.",
                actionLabel = "Permitir acesso",
                onAction = onRequestPermission,
            )

            tracks.isEmpty() && refreshing -> Box(
                Modifier.fillMaxSize(),
                contentAlignment = Alignment.Center,
            ) {
                CircularProgressIndicator(color = PedradaColors.Accent)
            }

            tracks.isEmpty() -> EmptyState(
                icon = Icons.Rounded.FolderOpen,
                title = "Nenhuma música encontrada",
                message = "Adicione áudios ao aparelho ou escolha a pasta onde estão suas músicas. A pasta escolhida fica salva para as próximas vezes.",
                actionLabel = "Escolher pasta de músicas",
                onAction = onPickFolder,
            )

            tab == 0 && visibleTracks.isEmpty() -> EmptyState(
                icon = Icons.Rounded.Search,
                title = "Nada encontrado",
                message = "Nenhuma música combina com \"$search\".",
                actionLabel = null,
                onAction = {},
            )

            tab == 1 && visibleAlbums.isEmpty() -> EmptyState(
                icon = Icons.Rounded.Album,
                title = "Nada encontrado",
                message = "Nenhum álbum combina com \"$search\".",
                actionLabel = null,
                onAction = {},
            )

            tab == 0 -> TrackList(
                tracks = visibleTracks,
                player = player,
                onClick = { track -> onPlayTrack(track, visibleTracks) },
            )

            else -> AlbumGrid(
                albums = visibleAlbums,
                onOpenAlbum = onOpenAlbum,
            )
        }
    }
}

@Composable
private fun Header(
    trackCount: Int,
    albumCount: Int,
    refreshing: Boolean,
    onRefresh: () -> Unit,
    onPickFolder: () -> Unit,
) {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .padding(start = 20.dp, end = 12.dp, top = 14.dp, bottom = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(
            modifier = Modifier
                .size(40.dp)
                .clip(RoundedCornerShape(10.dp)),
            contentAlignment = Alignment.Center,
        ) {
            Image(
                painter = painterResource(id = R.drawable.logo),
                contentDescription = "Pedrada Player",
                modifier = Modifier.fillMaxSize(),
                contentScale = ContentScale.Crop,
            )
        }
        Spacer(Modifier.width(12.dp))
        Column(Modifier.weight(1f)) {
            Text(
                text = "Pedrada Player",
                color = PedradaColors.Text,
                fontSize = 21.sp,
                fontWeight = FontWeight.Bold,
            )
            Text(
                text = "$trackCount músicas · $albumCount álbuns",
                color = PedradaColors.Muted,
                fontSize = 12.sp,
            )
        }
        IconButton(onClick = onPickFolder) {
            Icon(
                imageVector = Icons.Rounded.FolderOpen,
                contentDescription = "Escolher pasta de músicas",
                tint = PedradaColors.Muted,
            )
        }
        IconButton(onClick = onRefresh, enabled = !refreshing) {
            if (refreshing) {
                CircularProgressIndicator(
                    modifier = Modifier.size(18.dp),
                    strokeWidth = 2.dp,
                    color = PedradaColors.Accent,
                )
            } else {
                Icon(
                    imageVector = Icons.Rounded.Refresh,
                    contentDescription = "Atualizar biblioteca",
                    tint = PedradaColors.Muted,
                )
            }
        }
    }
}

@Composable
private fun SearchField(value: String, onValueChange: (String) -> Unit) {
    TextField(
        value = value,
        onValueChange = onValueChange,
        modifier = Modifier
            .fillMaxWidth()
            .padding(horizontal = 20.dp, vertical = 10.dp),
        placeholder = {
            Text("Buscar música, artista ou álbum", fontSize = 14.sp)
        },
        leadingIcon = {
            Icon(
                imageVector = Icons.Rounded.Search,
                contentDescription = null,
                tint = PedradaColors.Muted,
                modifier = Modifier.size(20.dp),
            )
        },
        trailingIcon = {
            if (value.isNotEmpty()) {
                IconButton(onClick = { onValueChange("") }) {
                    Icon(
                        imageVector = Icons.Rounded.Close,
                        contentDescription = "Limpar busca",
                        tint = PedradaColors.Muted,
                        modifier = Modifier.size(18.dp),
                    )
                }
            }
        },
        singleLine = true,
        shape = RoundedCornerShape(14.dp),
        textStyle = MaterialTheme.typography.bodyMedium.copy(fontSize = 14.sp),
        colors = TextFieldDefaults.colors(
            focusedContainerColor = PedradaColors.Panel,
            unfocusedContainerColor = PedradaColors.Panel,
            focusedIndicatorColor = Color.Transparent,
            unfocusedIndicatorColor = Color.Transparent,
            cursorColor = PedradaColors.Accent,
            focusedTextColor = PedradaColors.Text,
            unfocusedTextColor = PedradaColors.Text,
            focusedPlaceholderColor = PedradaColors.Muted,
            unfocusedPlaceholderColor = PedradaColors.Muted,
        ),
    )
}

@Composable
private fun SegmentedTabs(selected: Int, onSelect: (Int) -> Unit) {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .padding(horizontal = 20.dp, vertical = 4.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        TabPill(
            label = "Músicas",
            selected = selected == 0,
            modifier = Modifier.weight(1f),
            onClick = { onSelect(0) },
        )
        TabPill(
            label = "Álbuns",
            selected = selected == 1,
            modifier = Modifier.weight(1f),
            onClick = { onSelect(1) },
        )
    }
}

@Composable
private fun TabPill(
    label: String,
    selected: Boolean,
    modifier: Modifier = Modifier,
    onClick: () -> Unit,
) {
    Box(
        modifier = modifier
            .clip(RoundedCornerShape(12.dp))
            .background(
                if (selected) {
                    PedradaColors.Accent.copy(alpha = 0.16f)
                } else {
                    PedradaColors.Panel
                },
            )
            .then(
                if (selected) {
                    Modifier.border(
                        width = 1.dp,
                        color = PedradaColors.Accent.copy(alpha = 0.55f),
                        shape = RoundedCornerShape(12.dp),
                    )
                } else {
                    Modifier
                },
            )
            .clickable(onClick = onClick)
            .padding(vertical = 10.dp),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            text = label,
            color = if (selected) PedradaColors.Accent else PedradaColors.Muted,
            fontSize = 14.sp,
            fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Medium,
        )
    }
}

@Composable
private fun TrackList(
    tracks: List<TrackEntity>,
    player: PlayerUiState,
    onClick: (TrackEntity) -> Unit,
) {
    LazyColumn(
        modifier = Modifier.fillMaxSize(),
        contentPadding = PaddingValues(start = 12.dp, end = 12.dp, top = 8.dp, bottom = 24.dp),
        verticalArrangement = Arrangement.spacedBy(2.dp),
    ) {
        itemsIndexed(tracks, key = { _, track -> track.id }) { index, track ->
            val isCurrent = player.currentTrackId == track.id
            TrackRow(
                track = track,
                number = index + 1,
                isCurrent = isCurrent,
                isPlaying = isCurrent && player.isPlaying,
                onClick = { onClick(track) },
            )
        }
    }
}

@Composable
private fun TrackRow(
    track: TrackEntity,
    number: Int,
    isCurrent: Boolean,
    isPlaying: Boolean,
    onClick: () -> Unit,
) {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(12.dp))
            .background(if (isCurrent) PedradaColors.RowActive else Color.Transparent)
            .clickable(onClick = onClick)
            .padding(horizontal = 8.dp, vertical = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(modifier = Modifier.width(26.dp), contentAlignment = Alignment.Center) {
            if (isCurrent) {
                Icon(
                    imageVector = if (isPlaying) Icons.Rounded.PlayArrow else Icons.Rounded.Pause,
                    contentDescription = null,
                    tint = PedradaColors.Accent,
                    modifier = Modifier.size(16.dp),
                )
            } else {
                Text(
                    text = number.toString(),
                    color = PedradaColors.Muted,
                    fontSize = 12.sp,
                )
            }
        }
        AlbumArt(
            uri = track.artworkUri,
            modifier = Modifier.size(46.dp),
            corner = 8.dp,
            iconSize = 18.dp,
            audioUri = track.contentUri,
        )
        Spacer(Modifier.width(12.dp))
        Column(Modifier.weight(1f)) {
            Text(
                text = track.title,
                color = if (isCurrent) PedradaColors.Accent else PedradaColors.Text,
                fontSize = 14.sp,
                fontWeight = if (isCurrent) FontWeight.SemiBold else FontWeight.Medium,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Text(
                text = track.artist,
                color = PedradaColors.Muted,
                fontSize = 12.sp,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        Spacer(Modifier.width(8.dp))
        Text(
            text = formatDuration(track.durationMs),
            color = PedradaColors.Muted,
            fontSize = 12.sp,
        )
    }
}

@Composable
private fun AlbumGrid(
    albums: List<AlbumGroup>,
    onOpenAlbum: (AlbumGroup) -> Unit,
) {
    LazyVerticalGrid(
        columns = GridCells.Fixed(2),
        modifier = Modifier.fillMaxSize(),
        contentPadding = PaddingValues(start = 16.dp, end = 16.dp, top = 8.dp, bottom = 24.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        items(albums, key = { album -> "${album.albumId}-${album.name}-${album.artist}" }) { album ->
            AlbumCard(album = album, onClick = { onOpenAlbum(album) })
        }
    }
}

@Composable
private fun AlbumCard(album: AlbumGroup, onClick: () -> Unit) {
    Column(
        modifier = Modifier
            .clip(RoundedCornerShape(14.dp))
            .clickable(onClick = onClick)
            .padding(4.dp),
    ) {
        AlbumArt(
            uri = album.cover,
            modifier = Modifier
                .fillMaxWidth()
                .aspectRatio(1f),
            corner = 12.dp,
            iconSize = 38.dp,
            audioUri = album.tracks.firstOrNull()?.contentUri,
        )
        Spacer(Modifier.height(8.dp))
        Text(
            text = album.name,
            color = PedradaColors.Text,
            fontSize = 14.sp,
            fontWeight = FontWeight.SemiBold,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
        Text(
            text = album.artist,
            color = PedradaColors.Muted,
            fontSize = 12.sp,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
        Text(
            text = "${album.tracks.size} faixas",
            color = PedradaColors.Muted.copy(alpha = 0.7f),
            fontSize = 11.sp,
        )
    }
}

@Composable
private fun EmptyState(
    icon: ImageVector,
    title: String,
    message: String,
    actionLabel: String?,
    onAction: () -> Unit,
) {
    Column(
        modifier = Modifier
            .fillMaxSize()
            .padding(32.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.Center,
    ) {
        Box(
            modifier = Modifier
                .size(76.dp)
                .clip(CircleShape)
                .background(PedradaColors.Panel),
            contentAlignment = Alignment.Center,
        ) {
            Icon(
                imageVector = icon,
                contentDescription = null,
                tint = PedradaColors.Muted,
                modifier = Modifier.size(34.dp),
            )
        }
        Spacer(Modifier.height(18.dp))
        Text(
            text = title,
            color = PedradaColors.Text,
            fontSize = 18.sp,
            fontWeight = FontWeight.SemiBold,
            textAlign = TextAlign.Center,
        )
        Spacer(Modifier.height(8.dp))
        Text(
            text = message,
            color = PedradaColors.Muted,
            fontSize = 13.sp,
            textAlign = TextAlign.Center,
            lineHeight = 19.sp,
        )
        if (actionLabel != null) {
            Spacer(Modifier.height(20.dp))
            Button(
                onClick = onAction,
                colors = ButtonDefaults.buttonColors(
                    containerColor = PedradaColors.Accent,
                    contentColor = PedradaColors.OnAccent,
                ),
            ) {
                Text(actionLabel, fontWeight = FontWeight.SemiBold)
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Álbum
// ---------------------------------------------------------------------------

@Composable
private fun AlbumDetailScreen(
    album: AlbumGroup,
    player: PlayerUiState,
    modifier: Modifier = Modifier,
    onBack: () -> Unit,
    onPlayAlbum: () -> Unit,
    onPlayTrack: (TrackEntity) -> Unit,
) {
    Column(modifier.fillMaxSize()) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(start = 8.dp, end = 20.dp, top = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            IconButton(onClick = onBack) {
                Icon(
                    imageVector = Icons.AutoMirrored.Rounded.ArrowBack,
                    contentDescription = "Voltar",
                    tint = PedradaColors.Text,
                )
            }
            Text(
                text = "Álbum",
                color = PedradaColors.Muted,
                fontSize = 13.sp,
                fontWeight = FontWeight.Medium,
            )
        }

        LazyColumn(
            modifier = Modifier.fillMaxSize(),
            contentPadding = PaddingValues(start = 12.dp, end = 12.dp, bottom = 28.dp),
            verticalArrangement = Arrangement.spacedBy(2.dp),
        ) {
            item {
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(horizontal = 8.dp, vertical = 10.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    AlbumArt(
                        uri = album.cover,
                        modifier = Modifier.size(124.dp),
                        corner = 16.dp,
                        iconSize = 40.dp,
                        audioUri = album.tracks.firstOrNull()?.contentUri,
                    )
                    Spacer(Modifier.width(16.dp))
                    Column(Modifier.weight(1f)) {
                        Text(
                            text = album.name,
                            color = PedradaColors.Text,
                            fontSize = 20.sp,
                            fontWeight = FontWeight.Bold,
                            maxLines = 3,
                            overflow = TextOverflow.Ellipsis,
                        )
                        Spacer(Modifier.height(4.dp))
                        Text(
                            text = album.artist,
                            color = PedradaColors.Muted,
                            fontSize = 14.sp,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                        Spacer(Modifier.height(2.dp))
                        Text(
                            text = "${album.tracks.size} faixas · ${formatDuration(album.durationMs)}",
                            color = PedradaColors.Muted.copy(alpha = 0.8f),
                            fontSize = 12.sp,
                        )
                        Spacer(Modifier.height(12.dp))
                        Button(
                            onClick = onPlayAlbum,
                            colors = ButtonDefaults.buttonColors(
                                containerColor = PedradaColors.Accent,
                                contentColor = PedradaColors.OnAccent,
                            ),
                            contentPadding = PaddingValues(horizontal = 16.dp, vertical = 8.dp),
                        ) {
                            Icon(
                                imageVector = Icons.Rounded.PlayArrow,
                                contentDescription = null,
                                modifier = Modifier.size(18.dp),
                            )
                            Spacer(Modifier.width(6.dp))
                            Text("Tocar", fontWeight = FontWeight.SemiBold, fontSize = 13.sp)
                        }
                    }
                }
                Spacer(Modifier.height(8.dp))
            }

            itemsIndexed(album.tracks, key = { _, track -> track.id }) { index, track ->
                val isCurrent = player.currentTrackId == track.id
                TrackRow(
                    track = track,
                    number = track.trackNumber.takeIf { it > 0 } ?: (index + 1),
                    isCurrent = isCurrent,
                    isPlaying = isCurrent && player.isPlaying,
                    onClick = { onPlayTrack(track) },
                )
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Player
// ---------------------------------------------------------------------------

@Composable
private fun MiniPlayer(
    player: PlayerUiState,
    onOpen: () -> Unit,
    onToggle: () -> Unit,
    onNext: () -> Unit,
) {
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .navigationBarsPadding()
            .padding(horizontal = 12.dp, vertical = 8.dp),
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .clip(RoundedCornerShape(16.dp))
                .background(PedradaColors.Panel)
                .clickable(onClick = onOpen)
                .padding(horizontal = 10.dp, vertical = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            AlbumArt(
                uri = albumArtUri(player.albumId),
                audioUri = player.currentTrackUri,
                modifier = Modifier.size(48.dp),
                corner = 10.dp,
                iconSize = 18.dp,
            )
            Spacer(Modifier.width(12.dp))
            Column(Modifier.weight(1f)) {
                Text(
                    text = player.title,
                    color = PedradaColors.Text,
                    fontSize = 14.sp,
                    fontWeight = FontWeight.SemiBold,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Text(
                    text = player.artist,
                    color = PedradaColors.Muted,
                    fontSize = 12.sp,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            IconButton(onClick = onToggle) {
                Icon(
                    imageVector = if (player.isPlaying) Icons.Rounded.Pause else Icons.Rounded.PlayArrow,
                    contentDescription = if (player.isPlaying) "Pausar" else "Tocar",
                    tint = PedradaColors.Accent,
                    modifier = Modifier.size(30.dp),
                )
            }
            IconButton(onClick = onNext) {
                Icon(
                    imageVector = Icons.Rounded.SkipNext,
                    contentDescription = "Próxima",
                    tint = PedradaColors.Text,
                    modifier = Modifier.size(26.dp),
                )
            }
        }
        Spacer(Modifier.height(6.dp))
        LinearProgressIndicator(
            progress = { player.progress },
            modifier = Modifier
                .fillMaxWidth()
                .height(2.dp)
                .clip(RoundedCornerShape(1.dp))
                .padding(horizontal = 8.dp),
            color = PedradaColors.Accent,
            trackColor = PedradaColors.Track,
        )
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun FullPlayerSheet(
    player: PlayerUiState,
    onDismiss: () -> Unit,
    onToggle: () -> Unit,
    onNext: () -> Unit,
    onPrevious: () -> Unit,
    onSeek: (Long) -> Unit,
    onShuffle: () -> Unit,
    onRepeat: () -> Unit,
) {
    val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    var dragging by remember { mutableStateOf(false) }
    var dragValue by remember { mutableFloatStateOf(0f) }

    val duration = player.durationMs.coerceAtLeast(0L)
    val sliderValue = if (dragging) {
        dragValue
    } else if (duration > 0) {
        (player.positionMs.toFloat() / duration.toFloat()).coerceIn(0f, 1f)
    } else {
        0f
    }
    val shownPosition = if (dragging) {
        (dragValue * duration).toLong()
    } else {
        player.positionMs
    }

    ModalBottomSheet(
        onDismissRequest = onDismiss,
        sheetState = sheetState,
        containerColor = PedradaColors.Panel,
        dragHandle = null,
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 24.dp)
                .navigationBarsPadding(),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                IconButton(onClick = onDismiss) {
                    Icon(
                        imageVector = Icons.Rounded.KeyboardArrowDown,
                        contentDescription = "Fechar",
                        tint = PedradaColors.Muted,
                    )
                }
                Text(
                    text = "Tocando agora",
                    color = PedradaColors.Muted,
                    fontSize = 13.sp,
                    fontWeight = FontWeight.Medium,
                    textAlign = TextAlign.Center,
                    modifier = Modifier.weight(1f),
                )
                Spacer(Modifier.size(48.dp))
            }

            Spacer(Modifier.height(8.dp))
            AlbumArt(
                uri = albumArtUri(player.albumId),
                audioUri = player.currentTrackUri,
                modifier = Modifier
                    .fillMaxWidth()
                    .aspectRatio(1f),
                corner = 20.dp,
                iconSize = 64.dp,
            )

            Spacer(Modifier.height(22.dp))
            Text(
                text = player.title,
                color = PedradaColors.Text,
                fontSize = 22.sp,
                fontWeight = FontWeight.Bold,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
                textAlign = TextAlign.Center,
                modifier = Modifier.fillMaxWidth(),
            )
            Spacer(Modifier.height(4.dp))
            Text(
                text = player.artist,
                color = PedradaColors.Muted,
                fontSize = 14.sp,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            if (player.album.isNotBlank() && player.album != player.title) {
                Text(
                    text = player.album,
                    color = PedradaColors.Muted.copy(alpha = 0.7f),
                    fontSize = 12.sp,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }

            Spacer(Modifier.height(18.dp))
            Slider(
                value = sliderValue,
                onValueChange = {
                    dragging = true
                    dragValue = it
                },
                onValueChangeFinished = {
                    if (duration > 0) {
                        onSeek((dragValue * duration).toLong())
                    }
                    dragging = false
                },
                colors = SliderDefaults.colors(
                    thumbColor = PedradaColors.Accent,
                    activeTrackColor = PedradaColors.Accent,
                    inactiveTrackColor = PedradaColors.Track,
                ),
            )
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                Text(
                    text = formatDuration(shownPosition),
                    color = PedradaColors.Muted,
                    fontSize = 12.sp,
                )
                Text(
                    text = formatDuration(duration),
                    color = PedradaColors.Muted,
                    fontSize = 12.sp,
                )
            }

            Spacer(Modifier.height(10.dp))
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceEvenly,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                IconButton(onClick = onShuffle) {
                    Icon(
                        imageVector = Icons.Rounded.Shuffle,
                        contentDescription = "Aleatório",
                        tint = if (player.shuffle) PedradaColors.Accent else PedradaColors.Muted,
                        modifier = Modifier.size(24.dp),
                    )
                }
                IconButton(onClick = onPrevious) {
                    Icon(
                        imageVector = Icons.Rounded.SkipPrevious,
                        contentDescription = "Anterior",
                        tint = PedradaColors.Text,
                        modifier = Modifier.size(38.dp),
                    )
                }
                FilledIconButton(
                    onClick = onToggle,
                    modifier = Modifier.size(68.dp),
                    colors = IconButtonDefaults.filledIconButtonColors(
                        containerColor = PedradaColors.Accent,
                        contentColor = PedradaColors.OnAccent,
                    ),
                ) {
                    Icon(
                        imageVector = if (player.isPlaying) Icons.Rounded.Pause else Icons.Rounded.PlayArrow,
                        contentDescription = if (player.isPlaying) "Pausar" else "Tocar",
                        modifier = Modifier.size(36.dp),
                    )
                }
                IconButton(onClick = onNext) {
                    Icon(
                        imageVector = Icons.Rounded.SkipNext,
                        contentDescription = "Próxima",
                        tint = PedradaColors.Text,
                        modifier = Modifier.size(38.dp),
                    )
                }
                IconButton(onClick = onRepeat) {
                    Icon(
                        imageVector = when (player.repeatMode) {
                            Player.REPEAT_MODE_ONE -> Icons.Rounded.RepeatOne
                            else -> Icons.Rounded.Repeat
                        },
                        contentDescription = "Repetir",
                        tint = if (player.repeatMode == Player.REPEAT_MODE_OFF) {
                            PedradaColors.Muted
                        } else {
                            PedradaColors.Accent
                        },
                        modifier = Modifier.size(24.dp),
                    )
                }
            }
            Spacer(Modifier.height(28.dp))
        }
    }
}

// ---------------------------------------------------------------------------
// Capas e utilidades
// ---------------------------------------------------------------------------

@Composable
fun AlbumArt(
    uri: Uri?,
    modifier: Modifier = Modifier,
    corner: Dp = 12.dp,
    iconSize: Dp = 24.dp,
    audioUri: Uri? = null,
) {
    val context = LocalContext.current
    val bitmap by produceState<Bitmap?>(null, uri, audioUri) {
        value = AlbumArtLoader.load(context, uri, audioUri)
    }
    Box(
        modifier = modifier
            .clip(RoundedCornerShape(corner))
            .background(PedradaColors.Hover),
        contentAlignment = Alignment.Center,
    ) {
        val image = bitmap
        if (image != null) {
            Image(
                bitmap = image.asImageBitmap(),
                contentDescription = null,
                contentScale = ContentScale.Crop,
                modifier = Modifier.fillMaxSize(),
            )
        } else {
            CoverPlaceholder(iconSize)
        }
    }
}

@Composable
private fun CoverPlaceholder(iconSize: Dp) {
    Icon(
        imageVector = Icons.Rounded.MusicNote,
        contentDescription = null,
        tint = PedradaColors.Muted.copy(alpha = 0.55f),
        modifier = Modifier.size(iconSize),
    )
}

private fun filterTracks(tracks: List<TrackEntity>, query: String): List<TrackEntity> {
    val needle = normalize(query)
    if (needle.isEmpty()) return tracks
    return tracks.filter { track ->
        normalize("${track.title} ${track.artist} ${track.album}").contains(needle)
    }
}

private fun filterAlbums(albums: List<AlbumGroup>, query: String): List<AlbumGroup> {
    val needle = normalize(query)
    if (needle.isEmpty()) return albums
    return albums.filter { album ->
        normalize("${album.name} ${album.artist}").contains(needle) ||
            album.tracks.any { track -> normalize(track.title).contains(needle) }
    }
}

private fun normalize(value: String): String =
    Normalizer.normalize(value.trim(), Normalizer.Form.NFD)
        .replace(Regex("\\p{Mn}+"), "")
        .lowercase()

fun formatDuration(milliseconds: Long): String {
    val totalSeconds = (milliseconds / 1000).coerceAtLeast(0L)
    val hours = totalSeconds / 3600
    val minutes = (totalSeconds % 3600) / 60
    val seconds = totalSeconds % 60
    return if (hours > 0) {
        "%d:%02d:%02d".format(hours, minutes, seconds)
    } else {
        "%d:%02d".format(minutes, seconds)
    }
}
