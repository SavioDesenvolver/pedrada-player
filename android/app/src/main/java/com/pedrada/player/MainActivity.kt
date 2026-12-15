package com.pedrada.player

import android.Manifest
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.provider.Settings
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.activity.viewModels
import androidx.core.content.ContextCompat
import androidx.core.content.FileProvider
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.lifecycleScope
import androidx.lifecycle.repeatOnLifecycle
import com.pedrada.player.ui.HomeScreen
import com.pedrada.player.ui.theme.PedradaTheme
import com.pedrada.player.update.UpdateNotifier
import kotlinx.coroutines.launch
import java.io.File

class MainActivity : ComponentActivity() {

    private val viewModel: MainViewModel by viewModels()

    /** APK baixado cuja instalação espera a permissão de fontes desconhecidas. */
    private var pendingApk: File? = null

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

        lifecycleScope.launch {
            repeatOnLifecycle(Lifecycle.State.STARTED) {
                viewModel.installRequest.collect { file ->
                    if (file != null) {
                        viewModel.consumeInstall()
                        requestInstall(file)
                    }
                }
            }
        }
        if (savedInstanceState == null) {
            handleUpdateIntent(intent)
        } else {
            viewModel.checkForUpdates()
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        handleUpdateIntent(intent)
    }

    /**
     * A notificação de atualização abre o app com a versão desejada; o toque
     * em "Atualizar agora" já dispara o download.
     */
    private fun handleUpdateIntent(intent: Intent?) {
        val version = intent?.getStringExtra(UpdateNotifier.EXTRA_VERSION)
        val autoDownload =
            intent?.getBooleanExtra(UpdateNotifier.EXTRA_AUTO_DOWNLOAD, false) == true
        viewModel.checkForUpdates(
            autoDownloadVersion = if (autoDownload) version else null,
            force = version != null,
        )
        intent?.removeExtra(UpdateNotifier.EXTRA_AUTO_DOWNLOAD)
        intent?.removeExtra(UpdateNotifier.EXTRA_VERSION)
    }

    override fun onResume() {
        super.onResume()
        // Volta das configurações: instala se o usuário liberou a permissão.
        pendingApk?.let { apk ->
            if (canInstallPackages()) {
                pendingApk = null
                requestInstall(apk)
            }
        }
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
        } else if (!viewModel.hasMusicFolder) {
            // Quem já escolheu uma pasta não precisa ser incomodado de novo.
            requestMediaAccess.launch(mediaPermission)
        }
        // As notificações de atualização valem mesmo para quem usa só a pasta.
        requestNotificationPermission()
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

    /**
     * Abre o instalador do Android para o APK baixado. Em aparelhos que exigem
     * autorização por app, leva às configurações e retoma em [onResume].
     */
    private fun requestInstall(file: File) {
        if (!canInstallPackages()) {
            pendingApk = file
            Toast.makeText(
                this,
                "Permita instalar apps desta fonte para atualizar o Pedrada Player.",
                Toast.LENGTH_LONG,
            ).show()
            val settings = Intent(
                Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES,
                Uri.parse("package:$packageName"),
            )
            runCatching { startActivity(settings) }.onFailure {
                Toast.makeText(
                    this,
                    "Abra as configurações e permita instalar apps desta fonte.",
                    Toast.LENGTH_LONG,
                ).show()
            }
            return
        }

        pendingApk = null
        if (!file.exists()) {
            Toast.makeText(
                this,
                "O arquivo da atualização não está mais disponível. Baixe de novo.",
                Toast.LENGTH_LONG,
            ).show()
            return
        }
        val uri = runCatching {
            FileProvider.getUriForFile(this, "$packageName.fileprovider", file)
        }.getOrNull()
        if (uri == null) {
            Toast.makeText(
                this,
                "Não foi possível abrir o instalador. Baixe o APK pelo GitHub.",
                Toast.LENGTH_LONG,
            ).show()
            return
        }
        val intent = Intent(Intent.ACTION_VIEW).apply {
            setDataAndType(uri, "application/vnd.android.package-archive")
            addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        }
        runCatching { startActivity(intent) }.onFailure {
            Toast.makeText(
                this,
                "Não foi possível abrir o instalador. Baixe o APK pelo GitHub.",
                Toast.LENGTH_LONG,
            ).show()
        }
    }

    private fun canInstallPackages(): Boolean =
        Build.VERSION.SDK_INT < Build.VERSION_CODES.O || packageManager.canRequestPackageInstalls()

    private fun hasMediaPermission(): Boolean =
        ContextCompat.checkSelfPermission(this, mediaPermission) ==
            PackageManager.PERMISSION_GRANTED
}
