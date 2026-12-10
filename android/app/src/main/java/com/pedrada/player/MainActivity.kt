package com.pedrada.player

import android.Manifest
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.activity.viewModels
import androidx.core.content.ContextCompat
import com.pedrada.player.ui.HomeScreen
import com.pedrada.player.ui.theme.PedradaTheme

class MainActivity : ComponentActivity() {

    private val viewModel: MainViewModel by viewModels()

    private val mediaPermission: String =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            Manifest.permission.READ_MEDIA_AUDIO
        } else {
            Manifest.permission.READ_EXTERNAL_STORAGE
        }

    private val requestMediaAccess =
        registerForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
            viewModel.setPermission(granted)
            if (granted) viewModel.refreshLibrary()
            requestNotificationPermission()
        }

    private val requestNotifications =
        registerForActivityResult(ActivityResultContracts.RequestPermission()) { /* opcional */ }

    private val pickMusicFolder =
        registerForActivityResult(ActivityResultContracts.OpenDocumentTree()) { uri ->
            if (uri == null) return@registerForActivityResult
            runCatching {
                contentResolver.takePersistableUriPermission(
                    uri,
                    Intent.FLAG_GRANT_READ_URI_PERMISSION,
                )
            }
            viewModel.setMusicFolder(uri)
            viewModel.refreshLibrary(userInitiated = true)
        }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        setContent {
            PedradaTheme {
                HomeScreen(
                    viewModel = viewModel,
                    onRequestPermission = { requestMediaAccess.launch(mediaPermission) },
                    onPickFolder = { pickMusicFolder.launch(null) },
                )
            }
        }
        ensurePermissions()
    }

    override fun onResume() {
        super.onResume()
        if (hasMediaPermission()) {
            viewModel.setPermission(true)
            viewModel.refreshLibrary()
        } else if (viewModel.hasMusicFolder) {
            viewModel.refreshLibrary()
        }
    }

    override fun onStart() {
        super.onStart()
        // Reconecta apenas se já existe uma sessão tocando em segundo plano;
        // abrir o app nunca inicia o serviço de mídia.
        if (viewModel.isPlaybackServiceRunning()) {
            viewModel.ensureController()
        }
    }

    private fun ensurePermissions() {
        if (hasMediaPermission()) {
            viewModel.setPermission(true)
            viewModel.refreshLibrary()
            requestNotificationPermission()
        } else if (!viewModel.hasMusicFolder) {
            // Quem já escolheu uma pasta não precisa ser incomodado de novo.
            requestMediaAccess.launch(mediaPermission)
        }
    }

    private fun requestNotificationPermission() {
        if (
            Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
            ContextCompat.checkSelfPermission(this, Manifest.permission.POST_NOTIFICATIONS) !=
            PackageManager.PERMISSION_GRANTED
        ) {
            requestNotifications.launch(Manifest.permission.POST_NOTIFICATIONS)
        }
    }

    private fun hasMediaPermission(): Boolean =
        ContextCompat.checkSelfPermission(this, mediaPermission) ==
            PackageManager.PERMISSION_GRANTED
}
