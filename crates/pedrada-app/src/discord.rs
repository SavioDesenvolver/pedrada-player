//! Discord Rich Presence e capas públicas.
//!
//! O player Python usa `pypresence` e envia a capa para o Litterbox, porque o
//! Discord só baixa imagens por URL pública. Aqui o protocolo IPC do Discord é
//! falado diretamente (mesmo socket e mesmos pacotes do `pypresence`), sem
//! adicionar uma dependência de RPC. O envio da capa usa `reqwest` em uma
//! thread separada, igual ao `CoverUploader` do Python.

use std::collections::{HashMap, HashSet};
use std::env;
use std::fs;
use std::io;
#[cfg(unix)]
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};

use pedrada_core::Track;

const CLIENT_ID: &str = "1539644081871917169";
const UPLOAD_URL: &str = "https://litterbox.catbox.moe/resources/internals/api.php";
const OP_HANDSHAKE: u32 = 0;
const OP_FRAME: u32 = 1;
/// O Litterbox apaga o arquivo em 72 h; renova um pouco antes para o Discord
/// nunca receber uma URL já expirada.
const COVER_URL_TTL: Duration = Duration::from_secs(71 * 60 * 60);
/// Capas locais são reaproveitadas entre execuções; limpa só o que ficou muito
/// tempo parado para não crescer sem limite.
const COVER_FILE_MAX_AGE: Duration = Duration::from_secs(30 * 24 * 60 * 60);

fn activity_name() -> String {
    env::var("PEDRADA_DISCORD_ACTIVITY_NAME")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| "Música".to_string())
}

/// URL pública própria para as capas, sem barra no final.
pub fn public_cover_base() -> Option<String> {
    env::var("PEDRADA_COVER_BASE_URL")
        .ok()
        .map(|value| value.trim().trim_end_matches('/').to_string())
        .filter(|value| !value.is_empty())
}

/// Pasta de capas exportadas: `~/.cache/pedrada-player/discord-covers`.
pub fn cover_cache_dir() -> PathBuf {
    if let Some(value) = env::var_os("PEDRADA_COVER_CACHE_DIR") {
        return PathBuf::from(value);
    }

    let base = if cfg!(windows) {
        env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."))
    } else {
        env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".cache")))
            .unwrap_or_else(|| PathBuf::from("."))
    };

    base.join("pedrada-player").join("discord-covers")
}

/// Nome de cache da capa: os 24 primeiros caracteres do SHA-256 do caminho
/// absoluto, exatamente como o player Python.
pub fn cover_name(path: &Path) -> String {
    let resolved = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let digest = Sha256::digest(resolved.to_string_lossy().as_bytes());
    let hex = format!("{digest:x}");
    format!("{}.jpg", &hex[..24])
}

/// Exporta a capa da faixa como JPEG leve (até 512×512) e devolve o nome do
/// arquivo no cache. Retorna `None` quando a faixa não tem capa.
pub fn export_cover(track: &Track) -> Option<String> {
    let cover = track.cover.as_ref()?;
    let name = cover_name(&track.path);
    let directory = cover_cache_dir();
    let target = directory.join(&name);
    if target.is_file() {
        return Some(name);
    }

    fs::create_dir_all(&directory).ok()?;
    let image = image::load_from_memory(&cover.data).ok()?;
    let image = image.thumbnail(512, 512);
    let temporary = target.with_extension("tmp");
    let mut file = fs::File::create(&temporary).ok()?;
    let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut file, 90);
    encoder.encode_image(&image).ok()?;
    drop(file);
    fs::rename(&temporary, &target).ok()?;
    Some(name)
}

/// Dados de uma atividade "Ouvindo" do Discord.
#[derive(Debug, Clone, Default)]
pub struct Activity {
    pub details: String,
    pub state: String,
    pub started: Option<i64>,
    pub ends: Option<i64>,
    pub large_image: Option<String>,
    pub large_text: String,
    pub button_label: Option<String>,
    pub button_url: Option<String>,
}

impl Activity {
    fn to_json(&self) -> Value {
        let mut activity = Map::new();
        activity.insert("type".into(), json!(2));
        activity.insert("name".into(), json!(activity_name()));
        activity.insert("details".into(), json!(self.details));
        activity.insert("state".into(), json!(self.state));
        activity.insert("status_display_type".into(), json!(2));
        activity.insert("instance".into(), json!(false));

        if self.started.is_some() || self.ends.is_some() {
            let mut timestamps = Map::new();
            if let Some(start) = self.started {
                timestamps.insert("start".into(), json!(start));
            }
            if let Some(end) = self.ends {
                timestamps.insert("end".into(), json!(end));
            }
            activity.insert("timestamps".into(), Value::Object(timestamps));
        }

        let mut assets = Map::new();
        if let Some(image) = &self.large_image {
            assets.insert("large_image".into(), json!(image));
        }
        if !self.large_text.is_empty() {
            assets.insert("large_text".into(), json!(self.large_text));
        }
        if !assets.is_empty() {
            activity.insert("assets".into(), Value::Object(assets));
        }

        if let (Some(label), Some(url)) = (&self.button_label, &self.button_url) {
            activity.insert("buttons".into(), json!([{ "label": label, "url": url }]));
        }

        Value::Object(activity)
    }
}

/// Estado exibido no cabeçalho da janela.
#[derive(Debug, Clone)]
pub struct RpcStatus {
    pub connected: bool,
    pub message: String,
}

impl Default for RpcStatus {
    fn default() -> Self {
        Self {
            connected: false,
            message: "Conectando RPC".to_string(),
        }
    }
}

/// Cliente de RPC com uma thread própria. Atualiza a atividade somente quando
/// `set_activity` é chamado, como o player Python.
pub struct DiscordRpc {
    activity: Sender<Option<Activity>>,
    status: Arc<Mutex<RpcStatus>>,
    stop: Arc<AtomicBool>,
}

impl DiscordRpc {
    pub fn new() -> Self {
        let (activity_tx, activity_rx) = mpsc::channel();
        let status = Arc::new(Mutex::new(RpcStatus::default()));
        let stop = Arc::new(AtomicBool::new(false));

        let worker_status = Arc::clone(&status);
        let worker_stop = Arc::clone(&stop);
        thread::Builder::new()
            .name("discord-rpc".to_string())
            .spawn(move || worker(activity_rx, worker_status, worker_stop))
            .ok();

        Self {
            activity: activity_tx,
            status,
            stop,
        }
    }

    pub fn set_activity(&self, activity: Option<Activity>) {
        let _ = self.activity.send(activity);
    }

    pub fn status(&self) -> RpcStatus {
        self.status
            .lock()
            .map(|status| status.clone())
            .unwrap_or_default()
    }
}

impl Drop for DiscordRpc {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn set_status(status: &Mutex<RpcStatus>, connected: bool, message: &str) {
    if let Ok(mut status) = status.lock() {
        status.connected = connected;
        status.message = message.to_string();
    }
}

fn worker(
    activity_rx: Receiver<Option<Activity>>,
    status: Arc<Mutex<RpcStatus>>,
    stop: Arc<AtomicBool>,
) {
    let mut retry = Duration::from_secs(2);
    let mut connection: Option<Connection> = None;
    let mut activity: Option<Activity> = None;

    while !stop.load(Ordering::Relaxed) {
        if connection.is_none() {
            match Connection::connect(CLIENT_ID) {
                Some(connected) => {
                    connection = Some(connected);
                    set_status(&status, true, "Discord conectado");
                    retry = Duration::from_secs(2);
                }
                None => {
                    set_status(&status, false, "Abra o Discord");
                    match activity_rx.recv_timeout(retry) {
                        Ok(next) => activity = next,
                        Err(RecvTimeoutError::Timeout) => {}
                        Err(RecvTimeoutError::Disconnected) => break,
                    }
                    retry = (retry * 2).min(Duration::from_secs(30));
                    continue;
                }
            }
        }

        // Aproveita qualquer atualização pendente antes de enviar.
        while let Ok(next) = activity_rx.try_recv() {
            activity = next;
        }

        let connected = connection.as_mut().expect("conexão recém-criada");
        if connected.set_activity(activity.as_ref()).is_err() {
            connection = None;
            set_status(&status, false, "RPC reconectando");
            continue;
        }

        match activity_rx.recv_timeout(Duration::from_secs(15)) {
            Ok(next) => activity = next,
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
}

fn nonce() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(1);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!(
        "{:x}{:x}{:x}",
        nanos,
        process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    )
}

#[cfg(unix)]
struct Connection {
    stream: std::os::unix::net::UnixStream,
}

#[cfg(unix)]
impl Connection {
    fn connect(client_id: &str) -> Option<Self> {
        use std::os::unix::net::UnixStream;

        let mut stream = None;
        'search: for directory in ipc_dirs() {
            for prefix in ["", "snap.discord"] {
                for index in 0..10 {
                    let candidate = directory.join(prefix).join(format!("discord-ipc-{index}"));
                    if let Ok(candidate) = UnixStream::connect(candidate) {
                        stream = Some(candidate);
                        break 'search;
                    }
                }
            }
        }

        let mut stream = stream?;
        let handshake = json!({ "v": 1, "client_id": client_id }).to_string();
        write_frame(&mut stream, OP_HANDSHAKE, &handshake).ok()?;
        stream.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
        let mut header = [0u8; 8];
        stream.read_exact(&mut header).ok()?;
        let length = u32::from_le_bytes(header[4..8].try_into().ok()?) as usize;
        let mut body = vec![0u8; length];
        stream.read_exact(&mut body).ok()?;
        stream.set_read_timeout(None).ok()?;

        Some(Self { stream })
    }

    fn set_activity(&mut self, activity: Option<&Activity>) -> io::Result<()> {
        let mut args = Map::new();
        args.insert("pid".into(), json!(process::id()));
        if let Some(activity) = activity {
            args.insert("activity".into(), activity.to_json());
        }
        let payload = json!({
            "cmd": "SET_ACTIVITY",
            "args": Value::Object(args),
            "nonce": nonce(),
        })
        .to_string();
        write_frame(&mut self.stream, OP_FRAME, &payload)
    }
}

#[cfg(unix)]
fn write_frame(stream: &mut impl Write, opcode: u32, payload: &str) -> io::Result<()> {
    let bytes = payload.as_bytes();
    let mut header = [0u8; 8];
    header[0..4].copy_from_slice(&opcode.to_le_bytes());
    header[4..8].copy_from_slice(&(bytes.len() as u32).to_le_bytes());
    stream.write_all(&header)?;
    stream.write_all(bytes)?;
    stream.flush()
}

#[cfg(unix)]
fn ipc_dirs() -> Vec<PathBuf> {
    let mut directories = Vec::new();
    for variable in ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"] {
        if let Some(value) = env::var_os(variable) {
            let path = PathBuf::from(value);
            if path.is_dir() && !directories.contains(&path) {
                directories.push(path);
            }
        }
    }
    let fallback = PathBuf::from("/tmp");
    if fallback.is_dir() && !directories.contains(&fallback) {
        directories.push(fallback);
    }
    directories
}

#[cfg(windows)]
struct Connection {
    handle: windows_sys::Win32::Foundation::HANDLE,
}

#[cfg(windows)]
impl Connection {
    fn connect(client_id: &str) -> Option<Self> {
        use windows_sys::Win32::Foundation::{
            GENERIC_READ, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE,
        };
        use windows_sys::Win32::Storage::FileSystem::{
            CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
        };

        let mut handle: HANDLE = INVALID_HANDLE_VALUE;
        for index in 0..10 {
            let path = format!("\\\\.\\pipe\\discord-ipc-{index}");
            let wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
            let candidate = unsafe {
                CreateFileW(
                    wide.as_ptr(),
                    GENERIC_READ | GENERIC_WRITE,
                    FILE_SHARE_READ | FILE_SHARE_WRITE,
                    std::ptr::null(),
                    OPEN_EXISTING,
                    FILE_ATTRIBUTE_NORMAL,
                    std::ptr::null_mut(),
                )
            };
            if candidate != INVALID_HANDLE_VALUE {
                handle = candidate;
                break;
            }
        }
        if handle == INVALID_HANDLE_VALUE {
            return None;
        }

        let mut connection = Self { handle };
        let handshake = json!({ "v": 1, "client_id": client_id }).to_string();
        connection.write_frame(OP_HANDSHAKE, &handshake).ok()?;
        // Resposta READY do Discord; o conteúdo não é necessário.
        connection.read_frame().ok()?;
        Some(connection)
    }

    fn set_activity(&mut self, activity: Option<&Activity>) -> io::Result<()> {
        let mut args = Map::new();
        args.insert("pid".into(), json!(process::id()));
        if let Some(activity) = activity {
            args.insert("activity".into(), activity.to_json());
        }
        let payload = json!({
            "cmd": "SET_ACTIVITY",
            "args": Value::Object(args),
            "nonce": nonce(),
        })
        .to_string();
        self.write_frame(OP_FRAME, &payload)
    }

    fn write_frame(&mut self, opcode: u32, payload: &str) -> io::Result<()> {
        let mut header = [0u8; 8];
        header[0..4].copy_from_slice(&opcode.to_le_bytes());
        header[4..8].copy_from_slice(&(payload.len() as u32).to_le_bytes());
        self.write_all(&header)?;
        self.write_all(payload.as_bytes())
    }

    fn write_all(&mut self, mut data: &[u8]) -> io::Result<()> {
        use windows_sys::Win32::Storage::FileSystem::WriteFile;

        while !data.is_empty() {
            let mut written = 0u32;
            let ok = unsafe {
                WriteFile(
                    self.handle,
                    data.as_ptr(),
                    data.len() as u32,
                    &mut written,
                    std::ptr::null_mut(),
                )
            };
            if ok == 0 || written == 0 {
                return Err(io::Error::last_os_error());
            }
            data = &data[written as usize..];
        }
        Ok(())
    }

    fn read_frame(&mut self) -> io::Result<(u32, String)> {
        let mut header = [0u8; 8];
        self.read_exact(&mut header)?;
        let opcode = u32::from_le_bytes(header[0..4].try_into().expect("cabeçalho de 4 bytes"));
        let length = u32::from_le_bytes(header[4..8].try_into().expect("tamanho de 4 bytes"));
        let mut body = vec![0u8; length as usize];
        self.read_exact(&mut body)?;
        Ok((opcode, String::from_utf8_lossy(&body).into_owned()))
    }

    fn read_exact(&mut self, mut data: &mut [u8]) -> io::Result<()> {
        use windows_sys::Win32::Storage::FileSystem::ReadFile;
        use windows_sys::Win32::System::Pipes::PeekNamedPipe;

        // Pipe nomeado do Windows não tem timeout nativo; espera os dados
        // chegarem com sondagens curtas para o handshake nunca travar a
        // thread do Discord indefinidamente.
        let deadline = Instant::now() + Duration::from_secs(5);
        while !data.is_empty() {
            let mut available = 0u32;
            let ok = unsafe {
                PeekNamedPipe(
                    self.handle,
                    std::ptr::null_mut(),
                    0,
                    std::ptr::null_mut(),
                    &mut available,
                    std::ptr::null_mut(),
                )
            };
            if ok == 0 {
                return Err(io::Error::last_os_error());
            }
            if available == 0 {
                if Instant::now() >= deadline {
                    return Err(io::Error::new(
                        io::ErrorKind::TimedOut,
                        "o Discord não respondeu ao handshake",
                    ));
                }
                thread::sleep(Duration::from_millis(20));
                continue;
            }

            let to_read = (data.len() as u32).min(available);
            let mut read = 0u32;
            let ok = unsafe {
                ReadFile(
                    self.handle,
                    data.as_mut_ptr(),
                    to_read,
                    &mut read,
                    std::ptr::null_mut(),
                )
            };
            if ok == 0 || read == 0 {
                return Err(io::Error::last_os_error());
            }
            data = &mut data[read as usize..];
        }
        Ok(())
    }
}

#[cfg(windows)]
impl Drop for Connection {
    fn drop(&mut self) {
        unsafe {
            windows_sys::Win32::Foundation::CloseHandle(self.handle);
        }
    }
}

/// URL pública já enviada e o instante do envio (para respeitar o TTL).
#[derive(Debug, Clone)]
struct CachedCover {
    url: String,
    uploaded: Instant,
}

/// Envia capas para o Litterbox em segundo plano e guarda as URLs em memória,
/// como o `CoverUploader` do Python.
pub struct CoverUploader {
    cache: Arc<Mutex<HashMap<String, CachedCover>>>,
    pending: Arc<Mutex<HashSet<String>>>,
    ready: Sender<String>,
}

impl CoverUploader {
    pub fn new() -> (Self, Receiver<String>) {
        // A limpeza varre a pasta de capas; roda fora da thread da interface.
        thread::Builder::new()
            .name("cover-cache-cleanup".to_string())
            .spawn(|| cleanup_cover_cache(COVER_FILE_MAX_AGE))
            .ok();

        let (ready, receiver) = mpsc::channel();
        (
            Self {
                cache: Arc::new(Mutex::new(HashMap::new())),
                pending: Arc::new(Mutex::new(HashSet::new())),
                ready,
            },
            receiver,
        )
    }

    pub fn get(&self, name: &str) -> Option<String> {
        let Ok(mut cache) = self.cache.lock() else {
            return None;
        };
        match cache.get(name) {
            Some(entry) if entry.uploaded.elapsed() < COVER_URL_TTL => Some(entry.url.clone()),
            Some(_) => {
                // URL expirada: descarta para que um novo envio seja agendado.
                cache.remove(name);
                None
            }
            None => None,
        }
    }

    /// Agenda o envio; chamadas repetidas para a mesma capa são ignoradas.
    pub fn request(&self, name: &str) {
        {
            let Ok(mut pending) = self.pending.lock() else {
                return;
            };
            if self.get(name).is_some() || !pending.insert(name.to_string()) {
                return;
            }
        }

        let cache = Arc::clone(&self.cache);
        let pending = Arc::clone(&self.pending);
        let ready = self.ready.clone();
        let name = name.to_string();
        thread::Builder::new()
            .name("cover-upload".to_string())
            .spawn(move || {
                let url = upload(&name);
                if let Ok(mut pending) = pending.lock() {
                    pending.remove(&name);
                }
                if let Some(url) = url {
                    if let Ok(mut cache) = cache.lock() {
                        cache.insert(
                            name.clone(),
                            CachedCover {
                                url,
                                uploaded: Instant::now(),
                            },
                        );
                    }
                    let _ = ready.send(name);
                }
            })
            .ok();
    }
}

/// Remove capas exportadas que não são usadas há `max_age`.
fn cleanup_cover_cache(max_age: Duration) {
    cleanup_cover_cache_in(&cover_cache_dir(), max_age);
}

fn cleanup_cover_cache_in(directory: &Path, max_age: Duration) {
    let Ok(entries) = fs::read_dir(directory) else {
        return;
    };
    let now = SystemTime::now();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|extension| extension.to_str()) != Some("jpg") {
            continue;
        }
        let stale = entry
            .metadata()
            .and_then(|metadata| metadata.modified())
            .ok()
            .and_then(|modified| now.duration_since(modified).ok())
            .is_some_and(|age| age > max_age);
        if stale {
            let _ = fs::remove_file(path);
        }
    }
}

fn upload(name: &str) -> Option<String> {
    let bytes = fs::read(cover_cache_dir().join(name)).ok()?;
    let part = reqwest::blocking::multipart::Part::bytes(bytes)
        .file_name(name.to_string())
        .mime_str("image/jpeg")
        .ok()?;
    let form = reqwest::blocking::multipart::Form::new()
        .text("reqtype", "fileupload")
        .text("time", "72h")
        .part("fileToUpload", part);

    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(20))
        .build()
        .ok()?;
    let response = client.post(UPLOAD_URL).multipart(form).send().ok()?;
    let ok = response.status().is_success();
    let text = response.text().ok()?.trim().to_string();
    if ok && text.starts_with("https://") {
        Some(text)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pedrada_core::Cover;

    #[test]
    fn cover_name_is_stable_and_matches_python_shape() {
        let path = Path::new("/musicas/faixa.mp3");
        let name = cover_name(path);
        assert_eq!(name.len(), 24 + 4);
        assert!(name.ends_with(".jpg"));
        assert_eq!(name, cover_name(path));
    }

    #[test]
    fn activity_omits_empty_fields() {
        let json = Activity {
            details: "Preta".into(),
            state: "Hungria".into(),
            large_text: "Preta — Hungria".into(),
            ..Activity::default()
        }
        .to_json();

        assert_eq!(json["type"], 2);
        assert_eq!(json["name"], "Música");
        assert_eq!(json["details"], "Preta");
        assert_eq!(json["state"], "Hungria");
        assert!(json.get("timestamps").is_none());
        assert_eq!(json["assets"]["large_text"], "Preta — Hungria");
        assert!(json.get("buttons").is_none());
    }

    #[test]
    fn activity_serializes_timestamps_and_button() {
        let json = Activity {
            details: "Preta".into(),
            state: "Hungria".into(),
            started: Some(100),
            ends: Some(300),
            large_image: Some("https://exemplo/capa.jpg".into()),
            large_text: "Preta — Hungria".into(),
            button_label: Some("Abrir música".into()),
            button_url: Some("https://exemplo/musica".into()),
        }
        .to_json();

        assert_eq!(json["timestamps"]["start"], 100);
        assert_eq!(json["timestamps"]["end"], 300);
        assert_eq!(json["assets"]["large_image"], "https://exemplo/capa.jpg");
        assert_eq!(json["buttons"][0]["label"], "Abrir música");
        assert_eq!(json["buttons"][0]["url"], "https://exemplo/musica");
    }

    #[test]
    fn exports_cover_as_small_jpeg() {
        let root = tempfile::TempDir::new().unwrap();
        env::set_var("PEDRADA_COVER_CACHE_DIR", root.path());

        let mut png = Vec::new();
        image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
            640,
            640,
            image::Rgba([29, 185, 84, 255]),
        ))
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();

        let track = Track {
            path: PathBuf::from("/musicas/faixa.mp3"),
            number: Some(1),
            title: "Faixa".into(),
            artist: "Artista".into(),
            album: String::new(),
            genre: String::new(),
            duration: 10.0,
            cover: Some(Cover {
                data: png,
                mime: "image/png".into(),
            }),
            source_url: None,
        };

        let name = export_cover(&track).expect("capa exportada");
        let target = root.path().join(&name);
        let data = fs::read(&target).unwrap();
        assert!(data.starts_with(&[0xFF, 0xD8, 0xFF]), "JPEG gerado");
        let image = image::load_from_memory(&data).unwrap();
        assert!(image.width() <= 512 && image.height() <= 512);

        // A segunda chamada reaproveita o arquivo existente.
        assert_eq!(export_cover(&track).as_deref(), Some(name.as_str()));
    }

    #[test]
    fn expired_cover_urls_are_discarded() {
        let (uploader, _ready) = CoverUploader::new();
        {
            let mut cache = uploader.cache.lock().unwrap();
            cache.insert(
                "velha.jpg".to_string(),
                CachedCover {
                    url: "https://exemplo/velha.jpg".to_string(),
                    uploaded: Instant::now() - COVER_URL_TTL - Duration::from_secs(1),
                },
            );
            cache.insert(
                "nova.jpg".to_string(),
                CachedCover {
                    url: "https://exemplo/nova.jpg".to_string(),
                    uploaded: Instant::now(),
                },
            );
        }

        assert_eq!(uploader.get("velha.jpg"), None);
        assert!(!uploader.cache.lock().unwrap().contains_key("velha.jpg"));
        assert_eq!(
            uploader.get("nova.jpg").as_deref(),
            Some("https://exemplo/nova.jpg")
        );
    }

    #[test]
    fn cleanup_removes_only_old_jpegs() {
        let root = tempfile::TempDir::new().unwrap();
        let old = root.path().join("antiga.jpg");
        let fresh = root.path().join("nova.jpg");
        let other = root.path().join("nota.txt");
        fs::write(&old, b"jpeg").unwrap();
        fs::write(&fresh, b"jpeg").unwrap();
        fs::write(&other, b"texto").unwrap();

        let ancient = SystemTime::now() - Duration::from_secs(40 * 24 * 60 * 60);
        fs::File::options()
            .write(true)
            .open(&old)
            .unwrap()
            .set_modified(ancient)
            .unwrap();

        cleanup_cover_cache_in(root.path(), COVER_FILE_MAX_AGE);

        assert!(!old.exists(), "capa antiga deve ser removida");
        assert!(fresh.exists(), "capa recente deve permanecer");
        assert!(other.exists(), "arquivos que não são capas não são tocados");
    }

    #[cfg(unix)]
    #[test]
    fn speaks_the_discord_ipc_protocol() {
        use std::os::unix::net::UnixListener;

        let root = tempfile::TempDir::new().unwrap();
        env::set_var("XDG_RUNTIME_DIR", root.path());
        let listener = UnixListener::bind(root.path().join("discord-ipc-0")).unwrap();

        let rpc = DiscordRpc::new();
        rpc.set_activity(Some(Activity {
            details: "Preta".into(),
            state: "Hungria • Atmosfera".into(),
            started: Some(100),
            ends: Some(300),
            large_text: "Preta — Hungria".into(),
            ..Activity::default()
        }));

        let (mut socket, _) = listener.accept().unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();

        let (opcode, handshake) = read_frame(&mut socket);
        assert_eq!(opcode, OP_HANDSHAKE);
        let handshake: Value = serde_json::from_str(&handshake).unwrap();
        assert_eq!(handshake["v"], 1);
        assert_eq!(handshake["client_id"], CLIENT_ID);

        // Resposta de READY que o cliente do Discord envia após o handshake.
        write_frame(
            &mut socket,
            OP_FRAME,
            r#"{"cmd":"DISPATCH","evt":"READY","data":{}}"#,
        )
        .unwrap();

        let (opcode, payload) = read_frame(&mut socket);
        assert_eq!(opcode, OP_FRAME);
        let payload: Value = serde_json::from_str(&payload).unwrap();
        assert_eq!(payload["cmd"], "SET_ACTIVITY");
        assert_eq!(payload["args"]["activity"]["details"], "Preta");
        assert_eq!(payload["args"]["activity"]["state"], "Hungria • Atmosfera");
        assert_eq!(payload["args"]["activity"]["timestamps"]["start"], 100);

        drop(rpc);
    }

    #[cfg(unix)]
    fn read_frame(socket: &mut impl Read) -> (u32, String) {
        let mut header = [0u8; 8];
        socket.read_exact(&mut header).unwrap();
        let opcode = u32::from_le_bytes(header[0..4].try_into().unwrap());
        let length = u32::from_le_bytes(header[4..8].try_into().unwrap()) as usize;
        let mut body = vec![0u8; length];
        socket.read_exact(&mut body).unwrap();
        (opcode, String::from_utf8(body).unwrap())
    }
}
