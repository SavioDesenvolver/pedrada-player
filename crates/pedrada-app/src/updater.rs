//! Atualização automática a partir das releases do GitHub.
//!
//! O app consulta `releases/latest` do repositório, compara a versão com a
//! compilada e, se houver uma mais nova, baixa o binário da plataforma
//! (Linux ou Windows), confere o SHA-256 publicado junto e troca o executável.
//!
//! No Linux a troca é imediata (renomear o binário em uso é permitido) e o
//! app pode ser reiniciado na versão nova. No Windows o executável fica
//! travado enquanto roda, então a troca é delegada a um script `.cmd` que
//! espera o processo sair, substitui o arquivo e inicia o app de novo.
//!
//! Para testes e para instalações portáteis, o comportamento pode ser
//! ajustado por variáveis de ambiente:
//!
//! - `PEDRADA_UPDATE_API`: URL da API de release (padrão: GitHub).
//! - `PEDRADA_UPDATE_TARGET`: arquivo que será substituído (padrão: o
//!   executável em execução).
//! - `PEDRADA_UPDATE_NO_RESTART`: não reinicia após atualizar.
//! - `PEDRADA_DISABLE_UPDATE_CHECK`: desliga a verificação automática da GUI.

use std::cmp::Ordering;
use std::env;
use std::fmt;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use serde_json::Value;
use sha2::{Digest, Sha256};

const DEFAULT_API: &str =
    "https://api.github.com/repos/SavioDesenvolver/pedrada-player/releases/latest";
const USER_AGENT: &str = "pedrada-player-updater";
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(300);
const CHECK_TIMEOUT: Duration = Duration::from_secs(20);
/// Reconsulta o GitHub de tempos em tempos em sessões longas.
const AUTO_CHECK_INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);
/// Intervalo mínimo entre eventos de progresso enviados à interface.
const PROGRESS_STEP: u64 = 512 * 1024;

/// Sistemas operacionais com binário publicado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Os {
    Linux,
    Windows,
}

/// Arquiteturas com binário publicado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arch {
    X86_64,
    Aarch64,
}

/// Plataforma atual, usada para escolher o arquivo da release.
pub fn current_platform() -> (Os, Arch) {
    let os = if cfg!(windows) {
        Os::Windows
    } else {
        Os::Linux
    };
    let arch = if cfg!(target_arch = "aarch64") {
        Arch::Aarch64
    } else {
        Arch::X86_64
    };
    (os, arch)
}

/// Versão semântica simples (`major.minor.patch`), com `v` opcional.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Version {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
}

impl Version {
    /// Lê `2.1.0`, `v2.1.0` ou `2.1.0-beta.1` (o sufixo é ignorado).
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        let text = text
            .strip_prefix('v')
            .or_else(|| text.strip_prefix('V'))
            .unwrap_or(text);
        let core = text.split(['-', '+']).next()?;
        let mut parts = core.split('.');
        let major = parts.next()?.parse().ok()?;
        let minor = parts.next().unwrap_or("0").parse().ok()?;
        let patch = parts.next().unwrap_or("0").parse().ok()?;
        if parts.next().is_some() {
            return None;
        }
        Some(Self {
            major,
            minor,
            patch,
        })
    }
}

impl fmt::Display for Version {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.major, self.minor, self.patch).cmp(&(other.major, other.minor, other.patch))
    }
}

/// Arquivo publicado em uma release.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asset {
    pub name: String,
    pub url: String,
    pub size: u64,
}

/// Release do GitHub já interpretada.
#[derive(Debug, Clone)]
pub struct Release {
    pub tag: String,
    pub version: Version,
    pub notes: String,
    pub assets: Vec<Asset>,
}

impl Release {
    /// Interpreta o JSON de `releases/latest`.
    pub fn from_json(json: &str) -> Result<Self, UpdateError> {
        let value: Value = serde_json::from_str(json)
            .map_err(|error| UpdateError::Parse(format!("JSON inválido: {error}")))?;

        let tag = value
            .get("tag_name")
            .and_then(Value::as_str)
            .ok_or_else(|| UpdateError::Parse("release sem tag_name".to_string()))?
            .to_string();
        let version = Version::parse(&tag)
            .ok_or_else(|| UpdateError::Parse(format!("tag sem versão reconhecível: {tag}")))?;
        let notes = value
            .get("body")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();

        let assets = value
            .get("assets")
            .and_then(Value::as_array)
            .map(|assets| {
                assets
                    .iter()
                    .filter_map(|asset| {
                        let name = asset.get("name")?.as_str()?.to_string();
                        let url = asset.get("browser_download_url")?.as_str()?.to_string();
                        let size = asset.get("size").and_then(Value::as_u64).unwrap_or(0);
                        Some(Asset { name, url, size })
                    })
                    .collect()
            })
            .unwrap_or_default();

        Ok(Self {
            tag,
            version,
            notes,
            assets,
        })
    }

    /// `true` quando esta release é mais nova que `current`.
    pub fn is_newer_than(&self, current: &str) -> bool {
        Version::parse(current).is_some_and(|current| self.version > current)
    }

    /// Binário adequado à plataforma atual.
    pub fn asset(&self) -> Option<&Asset> {
        let (os, arch) = current_platform();
        select_asset(&self.assets, os, arch)
    }

    /// Arquivo de checksum correspondente a `asset`, quando publicado.
    pub fn checksum_asset(&self, asset: &Asset) -> Option<&Asset> {
        let expected = format!("{}.sha256", asset.name.to_lowercase());
        self.assets
            .iter()
            .find(|candidate| candidate.name.to_lowercase() == expected)
    }
}

/// Escolhe o binário da plataforma entre os arquivos da release.
///
/// Ignora checksums, notas e pacotes compactados (o app não descompacta) e
/// prefere nomes com a arquitetura exata; nomes sem arquitetura valem como
/// genéricos.
pub fn select_asset(assets: &[Asset], os: Os, arch: Arch) -> Option<&Asset> {
    let mut best: Option<(u8, &Asset)> = None;
    for asset in assets {
        let name = asset.name.to_lowercase();
        if is_auxiliary(&name) || is_archive(&name) {
            continue;
        }
        let os_matches = match os {
            Os::Linux => name.contains("linux"),
            Os::Windows => {
                name.contains("windows") || name.contains("win64") || name.ends_with(".exe")
            }
        };
        if !os_matches {
            continue;
        }
        // Um binário de outra arquitetura nunca serve.
        if (name.contains("aarch64") || name.contains("arm64")) && arch != Arch::Aarch64 {
            continue;
        }
        if (name.contains("x86_64") || name.contains("x64") || name.contains("amd64"))
            && arch != Arch::X86_64
        {
            continue;
        }
        let exact = match arch {
            Arch::X86_64 => {
                name.contains("x86_64") || name.contains("x64") || name.contains("amd64")
            }
            Arch::Aarch64 => name.contains("aarch64") || name.contains("arm64"),
        };
        let score = if exact { 0 } else { 1 };
        if best.is_none_or(|(best_score, _)| score < best_score) {
            best = Some((score, asset));
        }
    }
    best.map(|(_, asset)| asset)
}

fn is_auxiliary(name: &str) -> bool {
    const SUFFIXES: [&str; 6] = [".sha256", ".sha256sum", ".sha512", ".txt", ".json", ".sig"];
    SUFFIXES.iter().any(|suffix| name.ends_with(suffix))
}

fn is_archive(name: &str) -> bool {
    const SUFFIXES: [&str; 9] = [
        ".tar.gz", ".tgz", ".tar.xz", ".zip", ".7z", ".deb", ".rpm", ".msi", ".dmg",
    ];
    SUFFIXES.iter().any(|suffix| name.ends_with(suffix))
}

/// Falhas possíveis na verificação ou instalação.
#[derive(Debug)]
pub enum UpdateError {
    Network(String),
    Http(u16),
    Parse(String),
    NoAsset(String),
    Io(String),
    ChecksumMismatch { expected: String, actual: String },
    Install(String),
}

impl fmt::Display for UpdateError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Network(message) => write!(formatter, "falha de rede: {message}"),
            Self::Http(status) => write!(formatter, "o servidor respondeu com HTTP {status}"),
            Self::Parse(message) => write!(formatter, "release inválida: {message}"),
            Self::NoAsset(platform) => {
                write!(formatter, "a release não publica binário para {platform}")
            }
            Self::Io(message) => write!(formatter, "erro de arquivo: {message}"),
            Self::ChecksumMismatch { expected, actual } => write!(
                formatter,
                "checksum não confere (esperado {expected}, baixado {actual})"
            ),
            Self::Install(message) => write!(formatter, "não foi possível instalar: {message}"),
        }
    }
}

impl std::error::Error for UpdateError {}

impl From<std::io::Error> for UpdateError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error.to_string())
    }
}

/// Resultado da troca do executável.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallOutcome {
    /// Binário substituído; reiniciar aplica a versão nova (Linux).
    Replaced,
    /// Script agendado; a troca acontece quando o processo atual sair (Windows).
    Scheduled,
}

fn api_url() -> String {
    env::var("PEDRADA_UPDATE_API")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_API.to_string())
}

fn http_client(timeout: Duration) -> Result<reqwest::blocking::Client, UpdateError> {
    reqwest::blocking::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(timeout)
        .build()
        .map_err(|error| UpdateError::Network(error.to_string()))
}

/// Consulta a release mais recente; `Ok(None)` quando já está atualizado.
pub fn check() -> Result<Option<Release>, UpdateError> {
    let client = http_client(CHECK_TIMEOUT)?;
    let response = client
        .get(api_url())
        .header("Accept", "application/vnd.github+json")
        .send()
        .map_err(|error| UpdateError::Network(error.to_string()))?;

    if response.status() == reqwest::StatusCode::NOT_FOUND {
        // Repositório ainda sem releases publicadas.
        return Ok(None);
    }
    if !response.status().is_success() {
        return Err(UpdateError::Http(response.status().as_u16()));
    }

    let body = response
        .text()
        .map_err(|error| UpdateError::Network(error.to_string()))?;
    let release = Release::from_json(&body)?;
    Ok(release.is_newer_than(crate::APP_VERSION).then_some(release))
}

fn platform_label() -> String {
    let (os, arch) = current_platform();
    let os = match os {
        Os::Linux => "Linux",
        Os::Windows => "Windows",
    };
    let arch = match arch {
        Arch::X86_64 => "x86_64",
        Arch::Aarch64 => "aarch64",
    };
    format!("{os} {arch}")
}

fn target_executable() -> Result<PathBuf, UpdateError> {
    if let Some(path) = env::var_os("PEDRADA_UPDATE_TARGET") {
        return Ok(PathBuf::from(path));
    }
    env::current_exe().map_err(|error| UpdateError::Io(error.to_string()))
}

/// Nome de arquivo seguro para o download.
///
/// O nome vem do JSON da release, portanto não é confiável: remove diretórios,
/// troca caracteres especiais e evita nomes de dispositivo do Windows
/// (`CON`, `NUL`, `COM1`…), que não podem ser criados como arquivo comum.
fn safe_file_name(name: &str) -> String {
    let base = name
        .rsplit(['/', '\\'])
        .next()
        .filter(|name| !name.is_empty())
        .unwrap_or("pedrada-player");

    let mut safe: String = base
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '.' | '-' | '_') {
                character
            } else {
                '_'
            }
        })
        .collect();

    while safe.starts_with('.') {
        safe.remove(0);
    }
    if safe.is_empty() {
        safe = if base.to_ascii_lowercase().ends_with(".exe") {
            "pedrada-player.exe".to_string()
        } else {
            "pedrada-player".to_string()
        };
    }

    let stem = safe
        .split('.')
        .next()
        .unwrap_or_default()
        .to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.as_bytes()[3].is_ascii_digit());
    if reserved {
        safe.insert_str(0, "pedrada-player-");
    }

    // Mantém folga para o caminho temporário e o sufixo `.sha256`.
    if safe.len() > 120 {
        safe.truncate(120);
    }
    safe
}

/// Remove o sufixo que o Linux acrescenta quando o executável foi substituído.
///
/// Depois de um `rename` sobre o binário em uso, `/proc/self/exe` aponta para o
/// inode antigo e `current_exe()` devolve o caminho com `" (deleted)"`. Sem
/// remover esse sufixo, o reinício após a atualização falha.
fn strip_deleted_suffix(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    match text.strip_suffix(" (deleted)") {
        Some(original) => PathBuf::from(original),
        None => path.to_path_buf(),
    }
}

/// Executável que deve ser aberto depois da atualização.
fn executable_for_restart() -> Option<PathBuf> {
    if let Some(path) = env::var_os("PEDRADA_UPDATE_TARGET") {
        let path = strip_deleted_suffix(Path::new(&path));
        if path.is_file() {
            return Some(path);
        }
    }

    let current = env::current_exe().ok()?;
    let current = strip_deleted_suffix(&current);
    current.is_file().then_some(current)
}

/// Limpa restos de atualizações antigas na pasta temporária.
///
/// Só remove entradas com o prefixo do atualizador e com mais de um dia, para
/// nunca apagar um download em andamento.
fn cleanup_stale_update_entries() {
    let Ok(entries) = fs::read_dir(env::temp_dir()) else {
        return;
    };
    let now = SystemTime::now();
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if !name.starts_with("pedrada-player-update-") {
            continue;
        }
        let stale = entry
            .metadata()
            .and_then(|metadata| metadata.modified())
            .ok()
            .and_then(|modified| now.duration_since(modified).ok())
            .is_some_and(|age| age > Duration::from_secs(24 * 60 * 60));
        if !stale {
            continue;
        }
        let path = entry.path();
        if path.is_dir() {
            let _ = fs::remove_dir_all(&path);
        } else {
            let _ = fs::remove_file(&path);
        }
    }
}

/// Baixa o binário para `destination` e devolve o SHA-256 em hexadecimal.
fn download(
    client: &reqwest::blocking::Client,
    asset: &Asset,
    destination: &Path,
    progress: &mut impl FnMut(u64, u64),
) -> Result<String, UpdateError> {
    let mut response = client
        .get(&asset.url)
        .send()
        .map_err(|error| UpdateError::Network(error.to_string()))?;
    if !response.status().is_success() {
        return Err(UpdateError::Http(response.status().as_u16()));
    }

    let total = if asset.size > 0 {
        asset.size
    } else {
        response.content_length().unwrap_or(0)
    };
    progress(0, total);

    let mut file = fs::File::create(destination)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 64 * 1024];
    let mut downloaded = 0u64;
    let mut next_report = PROGRESS_STEP;
    loop {
        let read = response
            .read(&mut buffer)
            .map_err(|error| UpdateError::Network(error.to_string()))?;
        if read == 0 {
            break;
        }
        file.write_all(&buffer[..read])?;
        hasher.update(&buffer[..read]);
        downloaded += read as u64;

        if downloaded >= next_report || (total > 0 && downloaded >= total) {
            progress(downloaded, total);
            next_report = downloaded.saturating_add(PROGRESS_STEP);
        }
    }
    file.flush()?;
    progress(downloaded, total.max(downloaded));

    if asset.size > 0 && downloaded != asset.size {
        return Err(UpdateError::Install(format!(
            "download incompleto: {downloaded} de {} bytes",
            asset.size
        )));
    }
    Ok(format!("{:x}", hasher.finalize()))
}

fn fetch_checksum(
    client: &reqwest::blocking::Client,
    asset: &Asset,
) -> Result<String, UpdateError> {
    let response = client
        .get(&asset.url)
        .send()
        .map_err(|error| UpdateError::Network(error.to_string()))?;
    if !response.status().is_success() {
        return Err(UpdateError::Http(response.status().as_u16()));
    }
    let text = response
        .text()
        .map_err(|error| UpdateError::Network(error.to_string()))?;
    parse_checksum(&text)
        .ok_or_else(|| UpdateError::Parse(format!("checksum inválido em {}", asset.name)))
}

/// Extrai o primeiro hash hexadecimal de 64 dígitos de um arquivo `.sha256`.
pub fn parse_checksum(text: &str) -> Option<String> {
    text.split_whitespace()
        .map(|token| token.trim_start_matches('*'))
        .find(|token| token.len() == 64 && token.chars().all(|c| c.is_ascii_hexdigit()))
        .map(str::to_ascii_lowercase)
}

fn verify_checksum(expected: &str, actual: &str) -> Result<(), UpdateError> {
    if expected.eq_ignore_ascii_case(actual) {
        Ok(())
    } else {
        Err(UpdateError::ChecksumMismatch {
            expected: expected.to_string(),
            actual: actual.to_string(),
        })
    }
}

/// Baixa e instala a release; devolve o que aconteceu com o executável.
pub fn install(release: &Release) -> Result<InstallOutcome, UpdateError> {
    install_with_progress(release, |_, _| {})
}

/// Variante de [`install`] que reporta o progresso do download.
fn install_with_progress(
    release: &Release,
    mut progress: impl FnMut(u64, u64),
) -> Result<InstallOutcome, UpdateError> {
    let asset = release
        .asset()
        .ok_or_else(|| UpdateError::NoAsset(platform_label()))?;
    let target = target_executable()?;
    cleanup_stale_update_entries();

    // `tempfile` cria uma pasta imprevisível e já livre, evitando que outro
    // processo prepare um link simbólico no caminho de download.
    let directory = tempfile::Builder::new()
        .prefix("pedrada-player-update-")
        .tempdir()?;
    let downloaded = directory.path().join(safe_file_name(&asset.name));

    let client = http_client(DOWNLOAD_TIMEOUT)?;
    let actual = download(&client, asset, &downloaded, &mut progress)?;
    if let Some(checksum_asset) = release.checksum_asset(asset) {
        let expected = fetch_checksum(&client, checksum_asset)?;
        verify_checksum(&expected, &actual)?;
    }

    install_file(&downloaded, &target)?;
    #[cfg(windows)]
    {
        // O script assíncrono ainda vai mover o arquivo; a pasta só pode ser
        // apagada pelo próprio script depois da troca.
        let _ = directory.keep();
    }
    Ok(if cfg!(windows) {
        InstallOutcome::Scheduled
    } else {
        InstallOutcome::Replaced
    })
}

#[cfg(unix)]
fn install_file(downloaded: &Path, target: &Path) -> Result<(), UpdateError> {
    use std::os::unix::fs::PermissionsExt;

    fs::set_permissions(downloaded, fs::Permissions::from_mode(0o755))?;
    match fs::rename(downloaded, target) {
        Ok(()) => Ok(()),
        Err(error) if error.raw_os_error() == Some(18) => {
            // EXDEV: pastas em sistemas de arquivos diferentes.
            let temporary = target.with_extension(format!("update-{}", std::process::id()));
            fs::copy(downloaded, &temporary)?;
            fs::set_permissions(&temporary, fs::Permissions::from_mode(0o755))?;
            fs::rename(&temporary, target)?;
            Ok(())
        }
        Err(error) => Err(UpdateError::Install(error.to_string())),
    }
}

#[cfg(windows)]
fn batch_value(path: &Path) -> Result<String, UpdateError> {
    let text = path.to_string_lossy();
    if text.contains(['\r', '\n', '"']) {
        return Err(UpdateError::Install(format!(
            "caminho inválido para o script de atualização: {}",
            path.display()
        )));
    }
    // Em um arquivo .cmd, `%%` produz um `%` literal; sem isso um diretório
    // como `C:\100% pronto` seria interpretado como variável de ambiente.
    Ok(text.replace('%', "%%"))
}

#[cfg(windows)]
fn install_file(downloaded: &Path, target: &Path) -> Result<(), UpdateError> {
    let script = env::temp_dir().join(format!("pedrada-player-update-{}.cmd", std::process::id()));
    let source = batch_value(downloaded)?;
    let target_value = batch_value(target)?;
    let directory = downloaded
        .parent()
        .map(batch_value)
        .transpose()?
        .unwrap_or_default();
    let script_body = format!(
        "@echo off\r\n\
         setlocal\r\n\
         set \"SOURCE={source}\"\r\n\
         set \"TARGET={target}\"\r\n\
         set /a TRIES=0\r\n\
         :wait\r\n\
         tasklist /FI \"PID eq {pid}\" /NH 2>nul | find \"{pid}\" >nul\r\n\
         if errorlevel 1 goto apply\r\n\
         set /a TRIES+=1\r\n\
         if %TRIES% GEQ 120 goto apply\r\n\
         timeout /t 1 /nobreak >nul\r\n\
         goto wait\r\n\
         :apply\r\n\
         move /y \"%SOURCE%\" \"%TARGET%\" >nul\r\n\
         if errorlevel 1 goto failed\r\n\
         start \"\" \"%TARGET%\"\r\n\
         goto cleanup\r\n\
         :failed\r\n\
         rem Sem permissão para trocar: reabre a versão atual.\r\n\
         start \"\" \"%TARGET%\"\r\n\
         :cleanup\r\n\
         rmdir /s /q \"{directory}\" >nul 2>nul\r\n\
         del \"%~f0\"\r\n",
        source = source,
        target = target_value,
        pid = std::process::id(),
        directory = directory,
    );
    fs::write(&script, script_body)?;

    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    Command::new("cmd")
        .arg("/C")
        .arg(&script)
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|error| UpdateError::Install(error.to_string()))?;
    Ok(())
}

/// Reinicia o app na versão recém-instalada (Linux).
///
/// No Windows quem reinicia é o script de troca; a função só encerra o
/// processo atual para liberar o executável. Com `PEDRADA_UPDATE_NO_RESTART`
/// nada acontece, para testes e execuções controladas.
pub fn restart_after(outcome: InstallOutcome) {
    if env::var_os("PEDRADA_UPDATE_NO_RESTART").is_some() {
        return;
    }
    match outcome {
        InstallOutcome::Scheduled => std::process::exit(0),
        InstallOutcome::Replaced => {
            if let Some(executable) = executable_for_restart() {
                let _ = Command::new(executable)
                    .args(env::args_os().skip(1))
                    .spawn();
            }
            std::process::exit(0);
        }
    }
}

/// Evento entregue pela thread de verificação/instalação para a GUI.
#[derive(Debug)]
pub enum UpdateEvent {
    /// Verificação terminou; `Some` quando há versão nova.
    Checked(Result<Option<Release>, UpdateError>),
    /// Download em andamento (bytes baixados, total conhecido ou 0).
    Progress { downloaded: u64, total: u64 },
    /// Instalação terminou.
    Installed {
        version: String,
        outcome: Result<InstallOutcome, UpdateError>,
    },
}

/// Estado do atualizador na interface.
pub struct Updater {
    sender: Sender<UpdateEvent>,
    receiver: Receiver<UpdateEvent>,
    /// Release mais nova encontrada.
    pub release: Option<Release>,
    /// Mensagem para mostrar ao usuário.
    pub message: Option<String>,
    /// `true` enquanto baixa, instala ou verifica em segundo plano.
    pub busy: bool,
    /// `true` quando a última operação falhou.
    pub failed: bool,
    /// Resultado da última instalação bem-sucedida.
    pub outcome: Option<InstallOutcome>,
    /// Progresso do download atual, quando houver.
    pub progress: Option<(u64, u64)>,
    /// Verificação automática habilitada (`PEDRADA_DISABLE_UPDATE_CHECK` ausente).
    auto_check_enabled: bool,
    /// Instante da última verificação automática.
    last_auto_check: Instant,
    /// Próxima verificação deve mostrar falhas (ação manual).
    notify_failure: bool,
}

impl Updater {
    /// Cria o estado e dispara a verificação automática em segundo plano.
    pub fn new() -> Self {
        let (sender, receiver) = mpsc::channel();
        let auto_check = env::var_os("PEDRADA_DISABLE_UPDATE_CHECK").is_none();
        let updater = Self {
            sender: sender.clone(),
            receiver,
            release: None,
            message: auto_check.then(|| "Verificando atualizações…".to_string()),
            busy: auto_check,
            failed: false,
            outcome: None,
            progress: None,
            auto_check_enabled: auto_check,
            last_auto_check: Instant::now(),
            notify_failure: false,
        };

        if auto_check {
            spawn_check(sender);
        }
        updater
    }

    /// `true` quando já passou tempo suficiente desde a última verificação.
    pub fn periodic_due(&self) -> bool {
        self.auto_check_enabled
            && !self.busy
            && self.last_auto_check.elapsed() >= AUTO_CHECK_INTERVAL
    }

    /// Reconsulta em segundo plano, sem incomodar o usuário com falhas.
    pub fn check_periodic(&mut self) {
        if !self.periodic_due() {
            return;
        }
        self.busy = true;
        self.failed = false;
        self.notify_failure = false;
        self.last_auto_check = Instant::now();
        spawn_check(self.sender.clone());
    }

    /// Verificação manual, com mensagem mesmo quando não há atualização.
    pub fn check_now(&mut self) {
        // Evita duas consultas concorrentes: uma automática ao abrir e outra
        // disparada pelo botão antes dela terminar.
        if self.busy {
            return;
        }
        self.busy = true;
        self.failed = false;
        self.message = Some("Verificando atualizações…".to_string());
        self.notify_failure = true;
        self.last_auto_check = Instant::now();
        spawn_check(self.sender.clone());
    }

    /// Dispara o download/instalação da release encontrada.
    pub fn install(&mut self, release: Release) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.failed = false;
        self.outcome = None;
        self.message = Some(format!("Baixando a versão {}…", release.tag));
        self.progress = Some((0, release.asset().map(|asset| asset.size).unwrap_or(0)));
        let sender = self.sender.clone();
        let progress_sender = self.sender.clone();
        let version = release.tag.clone();
        thread::spawn(move || {
            let outcome = install_with_progress(&release, |downloaded, total| {
                let _ = progress_sender.send(UpdateEvent::Progress { downloaded, total });
            });
            let _ = sender.send(UpdateEvent::Installed { version, outcome });
        });
    }

    /// Pega (uma única vez) o resultado de uma instalação concluída.
    pub fn take_outcome(&mut self) -> Option<InstallOutcome> {
        self.outcome.take()
    }

    /// Lê eventos pendentes; `true` quando algo mudou na tela.
    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        while let Ok(event) = self.receiver.try_recv() {
            changed = true;
            match event {
                UpdateEvent::Checked(Ok(Some(release))) => {
                    self.busy = false;
                    self.notify_failure = false;
                    self.progress = None;
                    self.message = Some(format!("Versão {} disponível.", release.tag));
                    self.release = Some(release);
                    self.failed = false;
                }
                UpdateEvent::Checked(Ok(None)) => {
                    self.busy = false;
                    self.progress = None;
                    if self.notify_failure {
                        self.message = Some("Você já está na versão mais recente.".to_string());
                    }
                    self.notify_failure = false;
                    self.failed = false;
                }
                UpdateEvent::Checked(Err(error)) => {
                    self.busy = false;
                    self.progress = None;
                    if self.notify_failure {
                        self.message = Some(error.to_string());
                        self.failed = true;
                    }
                    self.notify_failure = false;
                }
                UpdateEvent::Progress { downloaded, total } => {
                    self.progress = Some((downloaded, total));
                    let percent = downloaded.min(total).saturating_mul(100).checked_div(total);
                    self.message = Some(match percent {
                        Some(percent) => format!("Baixando… {}%", percent.min(100)),
                        None => format!("Baixando… {} KB", downloaded / 1024),
                    });
                }
                UpdateEvent::Installed {
                    version,
                    outcome: Ok(outcome),
                } => {
                    self.busy = false;
                    self.progress = None;
                    self.release = None;
                    self.failed = false;
                    self.notify_failure = false;
                    self.outcome = Some(outcome);
                    self.message = Some(format!("Atualizado para {version}."));
                }
                UpdateEvent::Installed {
                    version,
                    outcome: Err(error),
                } => {
                    self.busy = false;
                    self.progress = None;
                    self.failed = true;
                    self.notify_failure = false;
                    self.message = Some(format!("Falha ao atualizar para {version}: {error}"));
                }
            }
        }
        changed
    }
}

impl Default for Updater {
    fn default() -> Self {
        Self::new()
    }
}

fn spawn_check(sender: Sender<UpdateEvent>) {
    thread::spawn(move || {
        let _ = sender.send(UpdateEvent::Checked(check()));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asset(name: &str) -> Asset {
        Asset {
            name: name.to_string(),
            url: format!("https://example.com/{name}"),
            size: 0,
        }
    }

    #[test]
    fn parses_versions_with_and_without_prefix() {
        assert_eq!(
            Version::parse("2.1.0"),
            Some(Version {
                major: 2,
                minor: 1,
                patch: 0
            })
        );
        assert_eq!(Version::parse("v10.20.30"), Version::parse("10.20.30"));
        assert_eq!(Version::parse("2.1.0-beta.2"), Version::parse("v2.1.0"));
        assert_eq!(Version::parse("abc"), None);
    }

    #[test]
    fn orders_versions_numerically() {
        assert!(Version::parse("2.10.0") > Version::parse("2.9.9"));
        assert!(Version::parse("3.0.0") > Version::parse("2.99.99"));
        assert_eq!(Version::parse("2.1.0"), Version::parse("v2.1.0"));
    }

    #[test]
    fn release_json_is_parsed() {
        let json = r#"{
            "tag_name": "v2.2.0",
            "body": "Correções de áudio",
            "assets": [
                {"name": "pedrada-player-linux-x86_64", "browser_download_url": "https://example.com/linux", "size": 1000},
                {"name": "pedrada-player-linux-x86_64.sha256", "browser_download_url": "https://example.com/linux.sha256", "size": 80}
            ]
        }"#;
        let release = Release::from_json(json).unwrap();
        assert_eq!(release.tag, "v2.2.0");
        assert_eq!(release.version.to_string(), "2.2.0");
        assert_eq!(release.notes, "Correções de áudio");
        assert_eq!(release.assets.len(), 2);
        assert_eq!(release.assets[0].size, 1000);
    }

    #[test]
    fn detects_newer_release_only() {
        let base = r#"{"tag_name": "v2.1.0", "assets": []}"#;
        let release = Release::from_json(base).unwrap();
        assert!(!release.is_newer_than("2.1.0"));
        assert!(!release.is_newer_than("2.2.0"));
        assert!(release.is_newer_than("2.0.9"));

        let newer = Release::from_json(r#"{"tag_name": "2.1.1", "assets": []}"#).unwrap();
        assert!(newer.is_newer_than("2.1.0"));
    }

    #[test]
    fn chooses_linux_binary_ignoring_auxiliary_files() {
        let assets = vec![
            asset("pedrada-player-linux-x86_64.sha256"),
            asset("pedrada-player-linux-x86_64.tar.gz"),
            asset("notas.txt"),
            asset("pedrada-player-linux-aarch64"),
            asset("pedrada-player-linux-x86_64"),
        ];
        let selected = select_asset(&assets, Os::Linux, Arch::X86_64).unwrap();
        assert_eq!(selected.name, "pedrada-player-linux-x86_64");
    }

    #[test]
    fn chooses_windows_binary() {
        let assets = vec![
            asset("pedrada-player-linux-x86_64"),
            asset("pedrada-player-windows-x86_64.exe"),
            asset("pedrada-player-windows-x86_64.exe.sha256"),
        ];
        let selected = select_asset(&assets, Os::Windows, Arch::X86_64).unwrap();
        assert_eq!(selected.name, "pedrada-player-windows-x86_64.exe");
    }

    #[test]
    fn does_not_reuse_other_platform_or_arch() {
        let assets = vec![
            asset("pedrada-player-linux-aarch64"),
            asset("pedrada-player-windows-x86_64.exe"),
        ];
        assert!(select_asset(&assets, Os::Linux, Arch::X86_64).is_none());
        assert!(select_asset(&assets, Os::Linux, Arch::Aarch64).is_some());
    }

    #[test]
    fn links_checksum_asset() {
        let assets = vec![
            asset("pedrada-player-linux-x86_64"),
            asset("pedrada-player-linux-x86_64.sha256"),
        ];
        let release = Release {
            tag: "v2.2.0".to_string(),
            version: Version::parse("2.2.0").unwrap(),
            notes: String::new(),
            assets,
        };
        // Usa o primeiro asset diretamente: `release.asset()` depende da
        // plataforma e este teste precisa rodar igual no Linux e no Windows.
        let binary = &release.assets[0];
        let checksum = release.checksum_asset(binary).unwrap();
        assert_eq!(checksum.name, "pedrada-player-linux-x86_64.sha256");
    }

    #[test]
    fn parses_checksum_files() {
        let digest = "a".repeat(64);
        assert_eq!(
            parse_checksum(&format!("{digest}  pedrada-player")),
            Some(digest.clone())
        );
        assert_eq!(
            parse_checksum(&format!("{} *arquivo", digest.to_uppercase())),
            Some(digest)
        );
        assert_eq!(parse_checksum("curto demais"), None);
    }

    #[test]
    fn checksum_mismatch_is_rejected() {
        let expected = "a".repeat(64);
        let actual = "b".repeat(64);
        assert!(matches!(
            verify_checksum(&expected, &actual),
            Err(UpdateError::ChecksumMismatch { .. })
        ));
        assert!(verify_checksum(&expected, &expected.to_uppercase()).is_ok());
    }

    #[test]
    fn sanitizes_asset_names_before_downloading() {
        assert_eq!(
            safe_file_name("pedrada-player-linux-x86_64"),
            "pedrada-player-linux-x86_64"
        );
        assert_eq!(safe_file_name("../../etc/pedrada player"), "pedrada_player");
        assert_eq!(safe_file_name("..\\..\\Windows\\evil.exe"), "evil.exe");
        assert_eq!(safe_file_name("CON"), "pedrada-player-CON");
        assert_eq!(safe_file_name("com1.exe"), "pedrada-player-com1.exe");
        assert_eq!(safe_file_name("..."), "pedrada-player");
        assert_eq!(safe_file_name("nome?.exe"), "nome_.exe");
    }

    #[test]
    fn strips_the_linux_deleted_suffix_before_restarting() {
        assert_eq!(
            strip_deleted_suffix(Path::new("/opt/pedrada-player (deleted)")),
            PathBuf::from("/opt/pedrada-player")
        );
        assert_eq!(
            strip_deleted_suffix(Path::new("/opt/pedrada-player")),
            PathBuf::from("/opt/pedrada-player")
        );
    }

    fn idle_updater() -> Updater {
        let (sender, receiver) = mpsc::channel();
        Updater {
            sender,
            receiver,
            release: None,
            message: None,
            busy: false,
            failed: false,
            outcome: None,
            progress: None,
            auto_check_enabled: true,
            last_auto_check: Instant::now(),
            notify_failure: false,
        }
    }

    #[test]
    fn progress_events_reach_the_ui() {
        let mut updater = idle_updater();
        updater.busy = true;
        updater
            .sender
            .send(UpdateEvent::Progress {
                downloaded: 512,
                total: 1024,
            })
            .unwrap();

        assert!(updater.poll());
        assert_eq!(updater.progress, Some((512, 1024)));
        assert!(updater.busy);
        assert!(updater.message.as_deref().unwrap().contains("50%"));

        updater
            .sender
            .send(UpdateEvent::Installed {
                version: "v9.9.9".to_string(),
                outcome: Ok(InstallOutcome::Replaced),
            })
            .unwrap();
        assert!(updater.poll());
        assert_eq!(updater.progress, None);
        assert!(!updater.busy);
    }

    #[test]
    fn periodic_check_only_runs_after_the_interval() {
        let mut updater = idle_updater();
        assert!(!updater.periodic_due());

        updater.last_auto_check = Instant::now() - AUTO_CHECK_INTERVAL - Duration::from_secs(1);
        assert!(updater.periodic_due());

        updater.busy = true;
        assert!(
            !updater.periodic_due(),
            "não reconsulta durante outra operação"
        );

        updater.busy = false;
        updater.auto_check_enabled = false;
        assert!(
            !updater.periodic_due(),
            "respeita a variável de desligamento"
        );
    }

    #[cfg(windows)]
    #[test]
    fn escapes_percent_signs_in_batch_paths() {
        assert_eq!(
            batch_value(Path::new(r"C:\100% pronto\app.exe")).unwrap(),
            r"C:\100%% pronto\app.exe"
        );
        assert!(batch_value(Path::new("C:\\linha\nquebrada")).is_err());
    }
}
