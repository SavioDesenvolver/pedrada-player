#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""Player local com Discord Rich Presence e troca de faixa sem polling lento.

Dependências:
    pip install customtkinter pygame pillow mutagen pypresence requests

A capa da música é exportada em JPEG e enviada em segundo plano para um host
público temporário (Litterbox, 72h), porque o Discord só consegue baixar
imagens por URL pública. Se preferir usar seu próprio host, defina
PEDRADA_COVER_BASE_URL com uma URL HTTPS que sirva a pasta de capas
(~/.cache/pedrada-player/discord-covers).

Estatísticas de audição:
    O tempo ouvido, as músicas/artistas mais tocados e os horários de uso são
    salvos em um banco SQLite local (por padrão em
    ~/.local/share/pedrada-player/stats.db). Use o botão "Status" na interface
    ou o modo de terminal:
        python3 play.py --status
        python3 play.py --status --days 30
        python3 play.py --status --json
"""

from __future__ import annotations

import argparse
import base64
import colorsys
import hashlib
import json
import os
import queue
import random
import re
import sqlite3
import sys
import threading
import time
import tkinter as tk
import unicodedata
import urllib.parse
import uuid
from dataclasses import dataclass
from datetime import datetime, timedelta
from io import BytesIO
from pathlib import Path
from typing import Any

# Evita o banner do pygame no stdout, que quebraria a saída de --status --json.
os.environ.setdefault("PYGAME_HIDE_SUPPORT_PROMPT", "1")

import customtkinter as ctk
import pygame
import requests
from PIL import Image, ImageDraw

try:
    from mutagen import File as MutagenFile
    from mutagen.flac import Picture as FlacPicture
    from mutagen.id3 import APIC
except ImportError:  # O player continua funcionando; apenas perde os metadados.
    MutagenFile = None
    FlacPicture = None
    APIC = None

try:
    from pypresence import Presence
except ImportError:
    Presence = None


# ID do aplicativo criado em https://discord.com/developers/applications
DISCORD_CLIENT_ID = "1539644081871917169"

# O Discord sempre exige um nome para a Activity. Troque por outro texto se
# quiser, mas não use "Spotify": este é um player local, não o Spotify.
DISCORD_ACTIVITY_NAME = os.getenv("PEDRADA_DISCORD_ACTIVITY_NAME", "Música")

# Opcional: URL pública própria. Exemplo: https://musica.exemplo.com/capas
# Sem ela, as capas são enviadas automaticamente para o Litterbox (72h).
PUBLIC_COVER_BASE_URL = os.getenv("PEDRADA_COVER_BASE_URL", "").rstrip("/")
COVER_CACHE_DIR = Path.home() / ".cache" / "pedrada-player" / "discord-covers"

# Banco de estatísticas. Fica fora da pasta das músicas para não sujar a
# biblioteca; pode ser sobrescrito com PEDRADA_STATS_DB.
if os.name == "nt":
    _default_data_dir = Path(os.getenv("LOCALAPPDATA", Path.home())) / "pedrada-player"
else:
    _default_data_dir = Path(
        os.getenv("XDG_DATA_HOME", Path.home() / ".local" / "share")
    ) / "pedrada-player"
STATS_DB = Path(os.getenv("PEDRADA_STATS_DB", _default_data_dir / "stats.db"))

APP_VERSION = "2.0.1"
FONT = "Segoe UI"
MUSIC_END_EVENT = pygame.USEREVENT + 17
AUDIO_EXTENSIONS = {".mp3", ".m4a", ".wav", ".ogg", ".flac", ".opus"}

# Paletas de interface. As chaves minúsculas são aplicadas nos globais abaixo
# por apply_theme(), então todo o resto do arquivo continua usando os mesmos
# nomes de cor de antes.
THEMES: dict[str, dict[str, str]] = {
    "Pedra": {
        "bg": "#0e1116", "panel": "#161a21", "hover": "#20262f",
        "accent": "#1db954", "accent_dark": "#17a347",
        "text": "#e8eaed", "muted": "#8a919c",
        "track": "#2a313b", "scroll": "#2a313b", "scroll_hover": "#3a424e",
        "row_active": "#1d2a22", "on_accent": "#06130a", "dot_off": "#6b7280",
    },
    "Meia-noite": {
        "bg": "#0b1020", "panel": "#141b2e", "hover": "#1e2942",
        "accent": "#4f8cff", "accent_dark": "#3a6fd8",
        "text": "#e6ecff", "muted": "#8b97b8",
        "track": "#253252", "scroll": "#253252", "scroll_hover": "#33446b",
        "row_active": "#17294a", "on_accent": "#07101f", "dot_off": "#64748b",
    },
    "Neon": {
        "bg": "#120a1f", "panel": "#1c1030", "hover": "#2a1846",
        "accent": "#b45cff", "accent_dark": "#9340e0",
        "text": "#f2e9ff", "muted": "#a08cb8",
        "track": "#33204f", "scroll": "#33204f", "scroll_hover": "#4a2f6e",
        "row_active": "#2b1547", "on_accent": "#120a1f", "dot_off": "#7c6a8f",
    },
    "Claro": {
        "bg": "#eef1f5", "panel": "#ffffff", "hover": "#e3e8ef",
        "accent": "#0f9d58", "accent_dark": "#0b7c45",
        "text": "#1a1f26", "muted": "#5f6b7a",
        "track": "#d7dee8", "scroll": "#d7dee8", "scroll_hover": "#b9c4d2",
        "row_active": "#dff3e7", "on_accent": "#04120a", "dot_off": "#9aa5b1",
    },
}
DEFAULT_THEME = "Pedra"
LIGHT_THEMES = {"Claro"}

BG = "#0e1116"
PANEL = "#161a21"
HOVER = "#20262f"
ACCENT = "#1db954"
ACCENT_DARK = "#17a347"
TEXT = "#e8eaed"
MUTED = "#8a919c"
TRACK = "#2a313b"
SCROLL = "#2a313b"
SCROLL_HOVER = "#3a424e"
ROW_ACTIVE = "#1d2a22"
ON_ACCENT = "#06130a"
DOT_OFF = "#6b7280"

COVER_SIZE = 280
COVER_RADIUS = 22


def apply_theme(name: str) -> str:
    """Aplica uma paleta nos globais e devolve o nome efetivamente usado."""
    global BG, PANEL, HOVER, ACCENT, ACCENT_DARK, TEXT, MUTED
    global TRACK, SCROLL, SCROLL_HOVER, ROW_ACTIVE, ON_ACCENT, DOT_OFF
    chosen = name if name in THEMES else DEFAULT_THEME
    palette = THEMES[chosen]
    BG = palette["bg"]
    PANEL = palette["panel"]
    HOVER = palette["hover"]
    ACCENT = palette["accent"]
    ACCENT_DARK = palette["accent_dark"]
    TEXT = palette["text"]
    MUTED = palette["muted"]
    TRACK = palette["track"]
    SCROLL = palette["scroll"]
    SCROLL_HOVER = palette["scroll_hover"]
    ROW_ACTIVE = palette["row_active"]
    ON_ACCENT = palette["on_accent"]
    DOT_OFF = palette["dot_off"]
    return chosen


THEME_FIELDS = (
    "bg", "panel", "hover", "accent", "accent_dark", "text", "muted",
    "track", "scroll", "scroll_hover", "row_active", "on_accent", "dot_off",
)

# Opções de cor que podem existir nos widgets do CustomTkinter. As que não
# existirem no widget consultado simplesmente são ignoradas.
_COLOR_OPTIONS = (
    "fg_color", "bg_color", "text_color", "hover_color", "border_color",
    "progress_color", "button_color", "button_hover_color",
    "scrollbar_button_color", "scrollbar_button_hover_color",
    "selected_color", "selected_hover_color",
    "unselected_color", "unselected_hover_color",
    "dropdown_fg_color", "dropdown_hover_color", "dropdown_text_color",
    "placeholder_text_color",
    # Widgets internos do Tk (canvas, entry) usam bg em vez de fg_color.
    "bg", "background",
)


def current_palette() -> dict[str, str]:
    """Cópia da paleta atualmente aplicada nos globais."""
    return {field: globals()[field.upper()] for field in THEME_FIELDS}


def _map_color(value: Any, mapping: dict[str, str]) -> Any:
    """Traduz uma cor (ou lista de cores) da paleta antiga para a nova."""
    if isinstance(value, str):
        return mapping.get(value.lower())
    if isinstance(value, (list, tuple)):
        mapped = tuple(_map_color(item, mapping) or item for item in value)
        if mapped != tuple(value):
            return mapped
    return None


def recolor_tree(widget: Any, mapping: dict[str, str]) -> None:
    """Recolore uma árvore de widgets sem destruir nem recriar nada."""
    if not mapping:
        return
    for option in _COLOR_OPTIONS:
        try:
            value = widget.cget(option)
        except Exception:
            continue
        replacement = _map_color(value, mapping)
        if replacement is None:
            continue
        try:
            widget.configure(**{option: replacement})
        except Exception:
            pass
    try:
        children = widget.winfo_children()
    except Exception:
        return
    for child in children:
        recolor_tree(child, mapping)


def _config_path() -> Path:
    if os.name == "nt":
        base = Path(os.getenv("APPDATA", Path.home()))
    else:
        base = Path(os.getenv("XDG_CONFIG_HOME", Path.home() / ".config"))
    return base / "pedrada-player" / "config.json"


CONFIG_PATH = _config_path()


def app_directory() -> Path:
    """Pasta do script ou do executável, inclusive quando congelado."""
    if getattr(sys, "frozen", False):
        return Path(sys.executable).resolve().parent
    return Path(__file__).resolve().parent


def load_config() -> dict[str, Any]:
    try:
        with open(CONFIG_PATH, encoding="utf-8") as file:
            data = json.load(file)
        return data if isinstance(data, dict) else {}
    except (OSError, ValueError):
        return {}


def save_config(config: dict[str, Any]) -> None:
    try:
        CONFIG_PATH.parent.mkdir(parents=True, exist_ok=True)
        temporary = CONFIG_PATH.with_suffix(".tmp")
        with open(temporary, "w", encoding="utf-8") as file:
            json.dump(config, file, ensure_ascii=False, indent=2)
        temporary.replace(CONFIG_PATH)
    except OSError:
        pass


def normalize_text(text: str) -> str:
    """Minúsculas e sem acentos, para busca tolerante a digitação."""
    decomposed = unicodedata.normalize("NFKD", text.casefold())
    return "".join(char for char in decomposed if not unicodedata.combining(char))


def readable_text(color: str) -> str:
    """Escolhe texto claro ou escuro para ficar legível sobre a cor de acento."""
    try:
        red, green, blue = (int(color[index:index + 2], 16) / 255 for index in (1, 3, 5))
    except (ValueError, IndexError):
        return ON_ACCENT
    luminance = 0.2126 * red + 0.7152 * green + 0.0722 * blue
    return "#0b0b0b" if luminance > 0.55 else "#ffffff"


@dataclass(slots=True)
class Track:
    path: Path
    number: int | None
    title: str
    artist: str
    album: str
    genre: str
    duration: float
    cover: Image.Image | None
    source_url: str | None
    rpc_cover_name: str | None

    @property
    def display_title(self) -> str:
        return self.title or self.path.stem

    @property
    def display_artist(self) -> str:
        return self.artist or "Artista desconhecido"


class CoverUploader:
    """Envia a capa para um host público (Litterbox, 72h) e guarda a URL em cache."""

    UPLOAD_URL = "https://litterbox.catbox.moe/resources/internals/api.php"

    def __init__(self, on_ready: Any) -> None:
        self._cache: dict[str, str] = {}
        self._pending: set[str] = set()
        self._lock = threading.Lock()
        self._on_ready = on_ready

    def get(self, filename: str | None) -> str | None:
        if not filename:
            return None
        with self._lock:
            return self._cache.get(filename)

    def request(self, filename: str | None) -> None:
        if not filename:
            return
        with self._lock:
            if filename in self._cache or filename in self._pending:
                return
            self._pending.add(filename)
        threading.Thread(
            target=self._upload, args=(filename,), daemon=True, name="cover-upload"
        ).start()

    def _upload(self, filename: str) -> None:
        url = None
        try:
            with open(COVER_CACHE_DIR / filename, "rb") as file:
                response = requests.post(
                    self.UPLOAD_URL,
                    data={"reqtype": "fileupload", "time": "72h"},
                    files={"fileToUpload": (filename, file, "image/jpeg")},
                    timeout=20,
                )
            text = response.text.strip()
            if response.ok and text.startswith("https://"):
                url = text
        except Exception:
            url = None
        with self._lock:
            self._pending.discard(filename)
            if url:
                self._cache[filename] = url
        if url:
            self._on_ready(filename)


def parse_filename(filename: str) -> tuple[int | None, str, str]:
    """Fallback para arquivos sem tags: 01 - Título - Artista.mp3."""
    base = Path(filename).stem
    match = re.match(r"^(\d{1,3})[-_. ]+(.+)$", base)
    number = int(match.group(1)) if match else None
    rest = match.group(2) if match else base
    if " - " in rest:
        title, artist = rest.rsplit(" - ", 1)
    elif "-" in rest:
        title, artist = rest.rsplit("-", 1)
    else:
        title, artist = rest, ""
    return number, title.strip(), artist.strip()


def _tag_text(tags: Any, *keys: str) -> str:
    """Lê tags ID3, Vorbis e MP4 sem assumir o formato do arquivo."""
    if not tags:
        return ""
    for key in keys:
        try:
            value = tags.get(key)
        except (AttributeError, KeyError):
            value = None
        if value is None:
            continue
        if isinstance(value, (list, tuple)):
            value = value[0] if value else ""
        text = str(value).strip()
        if text:
            return text
    return ""


def _image_from_bytes(data: bytes) -> Image.Image | None:
    try:
        with Image.open(BytesIO(data)) as image:
            return image.convert("RGB").copy()
    except Exception:
        return None


def extract_embedded_cover(audio: Any) -> Image.Image | None:
    """Obtém a capa gravada no MP3, M4A/AAC, FLAC ou OGG/Opus."""
    if audio is None:
        return None

    pictures = getattr(audio, "pictures", None)
    if pictures:
        for picture in pictures:
            image = _image_from_bytes(getattr(picture, "data", b""))
            if image:
                return image

    tags = getattr(audio, "tags", None)
    if not tags:
        return None

    try:
        for tag in tags.values():
            if APIC is not None and isinstance(tag, APIC):
                image = _image_from_bytes(tag.data)
                if image:
                    return image
    except (AttributeError, TypeError):
        pass

    # MP4/M4A armazena a capa no átomo covr.
    try:
        for cover in tags.get("covr", []):
            image = _image_from_bytes(bytes(cover))
            if image:
                return image
    except (AttributeError, TypeError):
        pass

    # Alguns OGG/Opus usam uma FLAC picture codificada em base64.
    if FlacPicture is not None:
        try:
            for encoded in tags.get("metadata_block_picture", []):
                picture = FlacPicture(base64.b64decode(encoded))
                image = _image_from_bytes(picture.data)
                if image:
                    return image
        except (AttributeError, TypeError, ValueError):
            pass
    return None


def find_sidecar_cover(audio_path: Path) -> Image.Image | None:
    """Fallback local para quando a música não tem APIC/covr embutido."""
    candidates = [
        audio_path.with_suffix(ext)
        for ext in (".webp", ".jpg", ".jpeg", ".png")
    ]
    candidates.extend(audio_path.parent / name for name in ("cover.jpg", "folder.jpg", "cover.png"))
    for candidate in candidates:
        if not candidate.is_file():
            continue
        try:
            with Image.open(candidate) as image:
                return image.convert("RGB").copy()
        except Exception:
            continue
    return None


def extract_source_url(tags: Any) -> str | None:
    """Lê um link de origem opcional das tags, sem buscar capas na internet."""
    candidate = _tag_text(
        tags,
        "WOAR", "WXXX", "TXXX:purl", "purl", "website", "URL", "url",
    )
    match = re.search(r"https?://[^\s]+", candidate)
    return match.group(0) if match else None


def export_cover_for_rpc(track_path: Path, cover: Image.Image | None) -> str | None:
    """Exporta a mesma capa exibida no player em um JPEG leve para o RPC."""
    if cover is None:
        return None
    digest = hashlib.sha256(str(track_path.resolve()).encode("utf-8")).hexdigest()[:24]
    filename = f"{digest}.jpg"
    target = COVER_CACHE_DIR / filename
    try:
        COVER_CACHE_DIR.mkdir(parents=True, exist_ok=True)
        image = cover.copy()
        image.thumbnail((512, 512), Image.Resampling.LANCZOS)
        image.save(target, "JPEG", quality=90, optimize=True)
        return filename
    except Exception:
        return None


def read_track(path: Path) -> Track:
    number, fallback_title, fallback_artist = parse_filename(path.name)
    audio = None
    if MutagenFile is not None:
        try:
            audio = MutagenFile(path, easy=False)
        except Exception:
            audio = None

    tags = getattr(audio, "tags", None)
    title = _tag_text(tags, "TIT2", "title", "©nam") or fallback_title
    artist = _tag_text(tags, "TPE1", "artist", "©ART", "aART") or fallback_artist
    album = _tag_text(tags, "TALB", "album", "©alb")
    genre = _tag_text(tags, "TCON", "genre", "©gen")
    duration = float(getattr(getattr(audio, "info", None), "length", 0.0) or 0.0)
    cover = extract_embedded_cover(audio) or find_sidecar_cover(path)
    return Track(
        path=path,
        number=number,
        title=title,
        artist=artist,
        album=album,
        genre=genre,
        duration=duration,
        cover=cover,
        source_url=extract_source_url(tags),
        rpc_cover_name=export_cover_for_rpc(path, cover),
    )


def scan_folder(folder: str, recursive: bool = True) -> list[Track]:
    """Lê a pasta (e subpastas) agrupando as faixas por diretório."""
    root = Path(folder)
    candidates = root.rglob("*") if recursive else root.iterdir()
    tracks: list[Track] = []
    for path in candidates:
        try:
            relative = path.relative_to(root)
        except ValueError:
            relative = Path(path.name)
        if any(part.startswith(".") for part in relative.parts):
            continue
        if path.is_file() and path.suffix.lower() in AUDIO_EXTENSIONS:
            tracks.append(read_track(path))
    return sorted(
        tracks,
        key=lambda track: (
            str(track.path.parent).lower(),
            track.number is None,
            track.number if track.number is not None else 10_000,
            track.path.name.lower(),
        ),
    )


def format_time(seconds: float) -> str:
    seconds = max(0, int(seconds))
    return f"{seconds // 60}:{seconds % 60:02d}"


def format_duration_long(seconds: float) -> str:
    """Formata segundos para o painel de status (ex.: '2 h 07 min')."""
    seconds = max(0, int(seconds))
    hours, rest = divmod(seconds, 3600)
    minutes, secs = divmod(rest, 60)
    if hours:
        return f"{hours} h {minutes:02d} min"
    if minutes:
        return f"{minutes} min"
    return f"{secs} s"


def dominant_color(image: Image.Image | None) -> str:
    if image is None:
        return ACCENT
    try:
        small = image.copy()
        small.thumbnail((32, 32), Image.Resampling.LANCZOS)
        best, best_score = None, -1.0
        pixels = small.convert("RGB").tobytes()
        for index in range(0, len(pixels), 3):
            red, green, blue = pixels[index], pixels[index + 1], pixels[index + 2]
            hue, saturation, value = colorsys.rgb_to_hsv(red / 255, green / 255, blue / 255)
            score = saturation * value
            if score > best_score:
                best, best_score = (hue, saturation, value), score
        if best is None:
            return ACCENT
        hue, saturation, value = best
        red, green, blue = colorsys.hsv_to_rgb(hue, min(0.85, max(0.55, saturation)), min(0.95, max(0.70, value)))
        return f"#{int(red * 255):02x}{int(green * 255):02x}{int(blue * 255):02x}"
    except Exception:
        return ACCENT


def rounded_image(image: Image.Image, size: int, radius: int) -> Image.Image:
    image = image.copy()
    image.thumbnail((size, size), Image.Resampling.LANCZOS)
    background = Image.new("RGB", (size, size), PANEL)
    x = (size - image.width) // 2
    y = (size - image.height) // 2
    mask = Image.new("L", image.size, 0)
    ImageDraw.Draw(mask).rounded_rectangle((0, 0, image.width - 1, image.height - 1), radius, fill=255)
    background.paste(image, (x, y), mask)
    return background


class DiscordRPC:
    """RPC assíncrono, atualizado somente quando o estado realmente muda."""

    def __init__(self, client_id: str, on_status: Any = None) -> None:
        self.client_id = client_id
        self.on_status = on_status
        self._presence: Presence | None = None
        self._activity: dict[str, Any] | None = None
        self._lock = threading.Lock()
        self._wake = threading.Event()
        self._stop = threading.Event()
        self._connected = False
        self._thread = threading.Thread(target=self._run, daemon=True, name="discord-rpc")
        self._thread.start()

    def set_activity(self, activity: dict[str, Any] | None) -> None:
        with self._lock:
            self._activity = activity
        self._wake.set()

    def _snapshot(self) -> dict[str, Any] | None:
        with self._lock:
            return dict(self._activity) if self._activity else None

    @staticmethod
    def _clean(value: Any) -> Any:
        if isinstance(value, dict):
            return {key: DiscordRPC._clean(item) for key, item in value.items() if item not in (None, "", [], {})}
        if isinstance(value, list):
            return [DiscordRPC._clean(item) for item in value if item not in (None, "", {}, [])]
        return value

    def _send_current_activity(self) -> None:
        if self._presence is None:
            return
        activity = self._snapshot()
        if activity is None:
            self._presence.clear()
            return
        payload = {
            "cmd": "SET_ACTIVITY",
            "args": {"pid": os.getpid(), "activity": self._clean(activity)},
            "nonce": uuid.uuid4().hex,
        }
        # payload_override permite usar campos atuais de RPC sem depender de
        # uma versão específica do helper update() do pypresence.
        self._presence.update(payload_override=payload)

    def _connect(self) -> bool:
        if Presence is None:
            self._notify(False, "Instale pypresence")
            return False
        if not self.client_id or self.client_id.startswith("SEU_"):
            self._notify(False, "Configure o Client ID")
            return False
        try:
            self._presence = Presence(self.client_id)
            self._presence.connect()
            self._connected = True
            self._notify(True, "Discord conectado")
            return True
        except Exception:
            self._presence = None
            self._connected = False
            self._notify(False, "Abra o Discord")
            return False

    def _notify(self, connected: bool, message: str) -> None:
        if self.on_status:
            self.on_status(connected, message)

    def _disconnect(self) -> None:
        self._connected = False
        try:
            if self._presence:
                self._presence.close()
        except Exception:
            pass
        self._presence = None

    def _run(self) -> None:
        retry_seconds = 2
        while not self._stop.is_set():
            if not self._connected:
                if not self._connect():
                    self._stop.wait(retry_seconds)
                    retry_seconds = min(retry_seconds * 2, 30)
                    continue
                retry_seconds = 2
            try:
                self._send_current_activity()
                self._wake.wait(15)
                self._wake.clear()
            except Exception:
                self._disconnect()
                self._notify(False, "RPC reconectando")

    def close(self) -> None:
        self._stop.set()
        self._wake.set()
        try:
            if self._presence:
                self._presence.clear()
        except Exception:
            pass
        self._disconnect()


class ListeningStats:
    """Histórico de audição persistido em SQLite.

    Cada linha da tabela ``plays`` é uma vez em que uma faixa começou a tocar.
    ``listened_seconds`` só cresce enquanto o áudio avança de verdade, então
    pausas, saltos na barra e tempo com o player fechado não entram na conta.
    """

    def __init__(self, db_path: Path = STATS_DB) -> None:
        self.db_path = Path(db_path)
        self.db_path.parent.mkdir(parents=True, exist_ok=True)
        self._conn = sqlite3.connect(self.db_path, timeout=5)
        self._conn.row_factory = sqlite3.Row
        self._conn.execute("PRAGMA journal_mode=WAL")
        self._conn.execute("PRAGMA synchronous=NORMAL")
        self._conn.execute(
            """
            CREATE TABLE IF NOT EXISTS plays (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                track_path TEXT NOT NULL,
                title TEXT NOT NULL,
                artist TEXT NOT NULL,
                album TEXT NOT NULL,
                genre TEXT NOT NULL DEFAULT '',
                started_at REAL NOT NULL,
                ended_at REAL,
                listened_seconds REAL NOT NULL DEFAULT 0,
                track_duration REAL NOT NULL DEFAULT 0,
                completed INTEGER NOT NULL DEFAULT 0
            )
            """
        )
        self._conn.execute(
            "CREATE INDEX IF NOT EXISTS idx_plays_started ON plays(started_at)"
        )
        # Bancos criados antes da versão 2.0 não têm a coluna de gênero.
        columns = {row["name"] for row in self._conn.execute("PRAGMA table_info(plays)")}
        if "genre" not in columns:
            self._conn.execute(
                "ALTER TABLE plays ADD COLUMN genre TEXT NOT NULL DEFAULT ''"
            )
        # Se o programa foi fechado à força, encerra sessões antigas para não
        # deixá-las eternamente "em andamento".
        self._conn.execute(
            "UPDATE plays SET ended_at = started_at + listened_seconds "
            "WHERE ended_at IS NULL AND started_at < ?",
            (time.time() - 3600,),
        )
        self._conn.commit()
        self._play_id: int | None = None
        self._listened = 0.0
        self._pending = 0.0

    def start_track(self, track: Track) -> None:
        self.finish()
        cursor = self._conn.execute(
            "INSERT INTO plays (track_path, title, artist, album, genre, "
            "started_at, listened_seconds, track_duration) "
            "VALUES (?, ?, ?, ?, ?, ?, 0, ?)",
            (
                str(track.path),
                track.display_title,
                track.display_artist,
                track.album or "",
                track.genre or "",
                time.time(),
                max(0.0, track.duration),
            ),
        )
        self._conn.commit()
        self._play_id = int(cursor.lastrowid)
        self._listened = 0.0
        self._pending = 0.0

    def add_listened(self, seconds: float) -> None:
        if self._play_id is None or seconds <= 0:
            return
        self._listened += seconds
        self._pending += seconds
        if self._pending >= 15:
            self.flush()

    def flush(self) -> None:
        if self._play_id is None:
            return
        self._pending = 0.0
        self._conn.execute(
            "UPDATE plays SET listened_seconds = ? WHERE id = ?",
            (self._listened, self._play_id),
        )
        self._conn.commit()

    def finish(self, completed: bool = False) -> None:
        if self._play_id is None:
            return
        self.flush()
        self._conn.execute(
            "UPDATE plays SET ended_at = ?, completed = ? WHERE id = ?",
            (time.time(), int(completed), self._play_id),
        )
        self._conn.commit()
        self._play_id = None
        self._listened = 0.0
        self._pending = 0.0

    def close(self) -> None:
        self.finish()
        self._conn.close()

    def summary(self, days: int | None = None) -> dict[str, Any]:
        """Agrega o histórico. ``days=None`` significa todo o período."""
        if days:
            cutoff = (
                datetime.now().replace(hour=0, minute=0, second=0, microsecond=0)
                - timedelta(days=days - 1)
            ).timestamp()
        else:
            cutoff = None
        clauses = ["started_at >= ?"] if cutoff is not None else []
        where = "WHERE " + " AND ".join(clauses) if clauses else ""
        params: tuple[Any, ...] = (cutoff,) if cutoff is not None else ()

        def where_with(extra: str) -> str:
            return "WHERE " + " AND ".join(clauses + [extra])

        total = self._conn.execute(
            "SELECT COUNT(*) AS plays, COALESCE(SUM(listened_seconds), 0) AS seconds, "
            "COUNT(DISTINCT track_path) AS tracks, MIN(started_at) AS first_at, "
            "MAX(started_at) AS last_at FROM plays " + where,
            params,
        ).fetchone()
        days_active = self._conn.execute(
            "SELECT COUNT(DISTINCT strftime('%Y-%m-%d', started_at, 'unixepoch', "
            "'localtime')) FROM plays " + where,
            params,
        ).fetchone()[0]

        top_tracks = [
            {
                "title": row["title"],
                "artist": row["artist"],
                "plays": int(row["plays"]),
                "seconds": float(row["seconds"] or 0),
            }
            for row in self._conn.execute(
                "SELECT title, artist, COUNT(*) AS plays, "
                "SUM(listened_seconds) AS seconds FROM plays " + where + " "
                "GROUP BY title, artist ORDER BY seconds DESC, plays DESC LIMIT 8",
                params,
            )
        ]

        top_artists = [
            {
                "artist": row["artist"],
                "plays": int(row["plays"]),
                "seconds": float(row["seconds"] or 0),
            }
            for row in self._conn.execute(
                "SELECT artist, COUNT(*) AS plays, SUM(listened_seconds) AS seconds "
                "FROM plays " + where + " GROUP BY artist "
                "ORDER BY seconds DESC, plays DESC LIMIT 8",
                params,
            )
        ]

        top_albums = [
            {
                "album": row["album"],
                "plays": int(row["plays"]),
                "seconds": float(row["seconds"] or 0),
            }
            for row in self._conn.execute(
                "SELECT album, COUNT(*) AS plays, SUM(listened_seconds) AS seconds "
                "FROM plays " + where_with("album <> ''") + " GROUP BY album "
                "ORDER BY seconds DESC, plays DESC LIMIT 8",
                params,
            )
        ]

        top_genres = [
            {
                "genre": row["genre"],
                "plays": int(row["plays"]),
                "seconds": float(row["seconds"] or 0),
            }
            for row in self._conn.execute(
                "SELECT genre, COUNT(*) AS plays, SUM(listened_seconds) AS seconds "
                "FROM plays " + where_with("genre <> ''") + " GROUP BY genre "
                "ORDER BY seconds DESC, plays DESC LIMIT 8",
                params,
            )
        ]

        hour_rows = {
            int(row["hour"]): (float(row["seconds"] or 0), int(row["plays"]))
            for row in self._conn.execute(
                "SELECT CAST(strftime('%H', started_at, 'unixepoch', 'localtime') "
                "AS INTEGER) AS hour, SUM(listened_seconds) AS seconds, "
                "COUNT(*) AS plays FROM plays " + where + " GROUP BY hour",
                params,
            )
        }
        hours = [
            {
                "hour": hour,
                "seconds": hour_rows.get(hour, (0.0, 0))[0],
                "plays": hour_rows.get(hour, (0.0, 0))[1],
            }
            for hour in range(24)
        ]

        weekday_rows = {
            int(row["weekday"]): (float(row["seconds"] or 0), int(row["plays"]))
            for row in self._conn.execute(
                "SELECT CAST(strftime('%w', started_at, 'unixepoch', 'localtime') "
                "AS INTEGER) AS weekday, SUM(listened_seconds) AS seconds, "
                "COUNT(*) AS plays FROM plays " + where + " GROUP BY weekday",
                params,
            )
        }
        weekdays = [
            {
                "weekday": weekday,
                "seconds": weekday_rows.get(weekday, (0.0, 0))[0],
                "plays": weekday_rows.get(weekday, (0.0, 0))[1],
            }
            for weekday in range(7)
        ]

        # Série diária para o gráfico: 7 dias no filtro de 7 dias e 14 nos
        # demais (mais que isso fica ilegível na largura da janela).
        span = 7 if days == 7 else 14
        first_day = datetime.now().replace(
            hour=0, minute=0, second=0, microsecond=0
        ) - timedelta(days=span - 1)
        daily_rows = {
            row["day"]: float(row["seconds"] or 0)
            for row in self._conn.execute(
                "SELECT strftime('%Y-%m-%d', started_at, 'unixepoch', 'localtime') "
                "AS day, SUM(listened_seconds) AS seconds FROM plays "
                "WHERE started_at >= ? GROUP BY day",
                (first_day.timestamp(),),
            )
        }
        daily = []
        for offset in range(span):
            day = first_day + timedelta(days=offset)
            key = day.strftime("%Y-%m-%d")
            daily.append({"date": key, "seconds": daily_rows.get(key, 0.0)})

        recent = [
            {
                "track_path": row["track_path"],
                "title": row["title"],
                "artist": row["artist"],
                "started_at": float(row["started_at"]),
                "listened_seconds": float(row["listened_seconds"] or 0),
                "completed": bool(row["completed"]),
            }
            for row in self._conn.execute(
                "SELECT track_path, title, artist, started_at, listened_seconds, "
                "completed FROM plays " + where + " "
                "ORDER BY started_at DESC LIMIT 12",
                params,
            )
        ]

        peak_hour = max(hours, key=lambda item: item["seconds"])
        peak_weekday = max(weekdays, key=lambda item: item["seconds"])

        return {
            "period_days": days,
            "plays": int(total["plays"]),
            "seconds": float(total["seconds"] or 0),
            "tracks": int(total["tracks"]),
            "days_active": int(days_active or 0),
            "first_at": float(total["first_at"]) if total["first_at"] else None,
            "last_at": float(total["last_at"]) if total["last_at"] else None,
            "top_tracks": top_tracks,
            "top_artists": top_artists,
            "top_albums": top_albums,
            "top_genres": top_genres,
            "hours": hours,
            "weekdays": weekdays,
            "daily": daily,
            "recent": recent,
            "peak_hour": peak_hour if peak_hour["seconds"] > 0 else None,
            "peak_weekday": peak_weekday if peak_weekday["seconds"] > 0 else None,
        }


WEEKDAY_NAMES = ("Dom", "Seg", "Ter", "Qua", "Qui", "Sex", "Sáb")


class StatsWindow(ctk.CTkToplevel):
    """Painel de estatísticas aberto pelo botão Status."""

    PERIODS = {"7 dias": 7, "30 dias": 30, "Tudo": None}

    def __init__(self, master: Any, player: "PedradaPlayer") -> None:
        super().__init__(master)
        self.player = player
        self.title("Pedrada Player · Status")
        self.geometry("820x860")
        self.minsize(620, 560)
        self.configure(fg_color=BG)
        self.transient(master)
        self._period_days: int | None = 30
        self._build()

    def _build(self) -> None:
        """Monta (ou remonta) o conteúdo do painel com a paleta atual."""
        for widget in self.winfo_children():
            widget.destroy()
        self.configure(fg_color=BG)
        header = ctk.CTkFrame(self, fg_color="transparent")
        header.pack(fill="x", padx=20, pady=(16, 4))
        ctk.CTkLabel(
            header, text="Status de audição", text_color=TEXT,
            font=(FONT, 20, "bold"),
        ).pack(side="left")
        ctk.CTkButton(
            header, text="↻", width=36, height=32, corner_radius=10,
            command=self.refresh, fg_color=PANEL, hover_color=HOVER,
            text_color=TEXT, font=(FONT, 15),
        ).pack(side="right", padx=(8, 0))
        self.period = ctk.CTkSegmentedButton(
            header, values=list(self.PERIODS), command=self._change_period,
            fg_color=PANEL, selected_color=ACCENT, selected_hover_color=ACCENT_DARK,
            unselected_color=PANEL, unselected_hover_color=HOVER,
            text_color=TEXT, font=(FONT, 11),
        )
        current_period = next(
            (name for name, days in self.PERIODS.items() if days == self._period_days),
            "Tudo",
        )
        self.period.set(current_period)
        self.period.pack(side="right")

        self.subtitle = ctk.CTkLabel(
            self, text="", text_color=MUTED, font=(FONT, 11), anchor="w",
        )
        self.subtitle.pack(fill="x", padx=22, pady=(0, 6))

        self.body = ctk.CTkScrollableFrame(
            self, fg_color="transparent",
            scrollbar_button_color=SCROLL,
            scrollbar_button_hover_color=SCROLL_HOVER,
        )
        self.body.pack(fill="both", expand=True, padx=14, pady=(0, 14))
        self._render()

    def _change_period(self, value: str) -> None:
        self._period_days = self.PERIODS.get(value, 30)
        self._render()

    def refresh(self) -> None:
        self._render()

    def apply_theme(self, _mapping: dict[str, str] | None = None) -> None:
        """Remonta o conteúdo com a nova paleta, sem fechar a janela."""
        self._build()

    def _render(self) -> None:
        self.player.stats.flush()
        data = self.player.stats.summary(self._period_days)
        for widget in self.body.winfo_children():
            widget.destroy()

        period = (
            f"últimos {self._period_days} dias"
            if self._period_days else "todo o período"
        )
        self.subtitle.configure(text=f"Resumo de {period} · dados salvos localmente")

        if data["plays"] == 0:
            ctk.CTkLabel(
                self.body,
                text="Nenhuma música registrada neste período ainda.\n"
                     "Toque alguma faixa e volte aqui.",
                text_color=MUTED, font=(FONT, 13), justify="center",
            ).pack(pady=90)
            return

        self._cards(data)
        self._tracks_section(data)
        self._artists_section(data)
        self._albums_section(data)
        self._genres_section(data)
        self._hours_section(data)
        self._weekday_section(data)
        self._daily_section(data)
        self._recent_section(data)

    def _section(self, title: str, hint: str = "") -> ctk.CTkFrame:
        frame = ctk.CTkFrame(self.body, fg_color="transparent")
        frame.pack(fill="x", pady=(16, 0))
        head = ctk.CTkFrame(frame, fg_color="transparent")
        head.pack(fill="x")
        ctk.CTkLabel(
            head, text=title, text_color=TEXT, font=(FONT, 13, "bold"), anchor="w",
        ).pack(side="left")
        if hint:
            ctk.CTkLabel(
                head, text=hint, text_color=MUTED, font=(FONT, 10),
            ).pack(side="right")
        return frame

    def _cards(self, data: dict[str, Any]) -> None:
        cards = ctk.CTkFrame(self.body, fg_color="transparent")
        cards.pack(fill="x", pady=(8, 0))
        for column in range(2):
            cards.grid_columnconfigure(column, weight=1)

        average = data["seconds"] / max(1, data["days_active"])
        metrics = (
            ("Tempo ouvido", format_duration_long(data["seconds"]), "no período"),
            ("Músicas iniciadas", f"{data['plays']}", "reproduções registradas"),
            ("Faixas diferentes", f"{data['tracks']}", "títulos distintos"),
            ("Média por dia ativo", format_duration_long(average), "tempo de áudio"),
        )
        for index, (label, value, hint) in enumerate(metrics):
            card = ctk.CTkFrame(cards, fg_color=PANEL, corner_radius=14)
            card.grid(
                row=index // 2, column=index % 2, sticky="nsew",
                padx=(0, 6) if index % 2 == 0 else (6, 0), pady=4,
            )
            ctk.CTkLabel(
                card, text=label, text_color=MUTED, font=(FONT, 10), anchor="w",
            ).pack(fill="x", padx=14, pady=(10, 0))
            ctk.CTkLabel(
                card, text=value, text_color=self.player.accent,
                font=(FONT, 22, "bold"), anchor="w",
            ).pack(fill="x", padx=14)
            ctk.CTkLabel(
                card, text=hint, text_color=MUTED, font=(FONT, 9), anchor="w",
            ).pack(fill="x", padx=14, pady=(0, 10))

    def _tracks_section(self, data: dict[str, Any]) -> None:
        frame = self._section("Músicas mais ouvidas")
        items = data["top_tracks"]
        maximum = max((item["seconds"] for item in items), default=0) or 1
        for position, item in enumerate(items, start=1):
            line = ctk.CTkFrame(frame, fg_color="transparent")
            line.pack(fill="x", pady=(5, 0))
            ctk.CTkLabel(
                line, text=f"{position}. {item['title']}",
                text_color=TEXT, font=(FONT, 12, "bold"), anchor="w",
            ).pack(side="left")
            ctk.CTkLabel(
                line,
                text=f"{item['plays']}× · {format_duration_long(item['seconds'])}",
                text_color=MUTED, font=(FONT, 10),
            ).pack(side="right")
            ctk.CTkLabel(
                frame, text=item["artist"], text_color=MUTED,
                font=(FONT, 10), anchor="w",
            ).pack(fill="x")
            bar = ctk.CTkProgressBar(
                frame, height=5, corner_radius=3, fg_color=TRACK,
                progress_color=self.player.accent,
            )
            bar.pack(fill="x", pady=(2, 2))
            bar.set(item["seconds"] / maximum)

    def _artists_section(self, data: dict[str, Any]) -> None:
        frame = self._section("Artistas mais ouvidos")
        items = data["top_artists"]
        maximum = max((item["seconds"] for item in items), default=0) or 1
        for item in items:
            line = ctk.CTkFrame(frame, fg_color="transparent")
            line.pack(fill="x", pady=(5, 0))
            ctk.CTkLabel(
                line, text=item["artist"], text_color=TEXT,
                font=(FONT, 12), anchor="w",
            ).pack(side="left")
            ctk.CTkLabel(
                line,
                text=f"{item['plays']}× · {format_duration_long(item['seconds'])}",
                text_color=MUTED, font=(FONT, 10),
            ).pack(side="right")
            bar = ctk.CTkProgressBar(
                frame, height=5, corner_radius=3, fg_color=TRACK,
                progress_color=self.player.accent,
            )
            bar.pack(fill="x", pady=(2, 2))
            bar.set(item["seconds"] / maximum)

    def _ranked_section(
        self, title: str, items: list[dict[str, Any]], key: str,
    ) -> None:
        frame = self._section(title)
        if not items:
            ctk.CTkLabel(
                frame, text="Ainda sem dados para este período.",
                text_color=MUTED, font=(FONT, 10), anchor="w",
            ).pack(fill="x", pady=(6, 0))
            return
        maximum = max((item["seconds"] for item in items), default=0) or 1
        for item in items:
            line = ctk.CTkFrame(frame, fg_color="transparent")
            line.pack(fill="x", pady=(5, 0))
            ctk.CTkLabel(
                line, text=item[key], text_color=TEXT,
                font=(FONT, 12), anchor="w",
            ).pack(side="left")
            ctk.CTkLabel(
                line,
                text=f"{item['plays']}× · {format_duration_long(item['seconds'])}",
                text_color=MUTED, font=(FONT, 10),
            ).pack(side="right")
            bar = ctk.CTkProgressBar(
                frame, height=5, corner_radius=3, fg_color=TRACK,
                progress_color=self.player.accent,
            )
            bar.pack(fill="x", pady=(2, 2))
            bar.set(item["seconds"] / maximum)

    def _albums_section(self, data: dict[str, Any]) -> None:
        self._ranked_section("Álbuns mais ouvidos", data["top_albums"], "album")

    def _genres_section(self, data: dict[str, Any]) -> None:
        self._ranked_section("Gêneros mais ouvidos", data["top_genres"], "genre")

    def _hours_section(self, data: dict[str, Any]) -> None:
        peak = data["peak_hour"]
        hint = (
            f"Pico: {peak['hour']:02d}h · {format_duration_long(peak['seconds'])}"
            if peak else ""
        )
        frame = self._section("Horários em que você mais ouve", hint)
        values = [item["seconds"] for item in data["hours"]]
        labels = [f"{hour}h" for hour in range(24)]
        self._chart(frame, values, labels, label_step=3)

    def _weekday_section(self, data: dict[str, Any]) -> None:
        peak = data["peak_weekday"]
        hint = f"Pico: {WEEKDAY_NAMES[peak['weekday']]}" if peak else ""
        frame = self._section("Dias da semana", hint)
        values = [item["seconds"] for item in data["weekdays"]]
        self._chart(frame, values, list(WEEKDAY_NAMES), label_step=1)

    def _daily_section(self, data: dict[str, Any]) -> None:
        frame = self._section(f"Últimos {len(data['daily'])} dias")
        values = [item["seconds"] for item in data["daily"]]
        labels = [
            datetime.strptime(item["date"], "%Y-%m-%d").strftime("%d/%m")
            for item in data["daily"]
        ]
        self._chart(frame, values, labels, label_step=2 if len(values) > 7 else 1)

    def _recent_section(self, data: dict[str, Any]) -> None:
        frame = self._section("Histórico recente")
        for item in data["recent"]:
            line = ctk.CTkFrame(frame, fg_color=PANEL, corner_radius=8)
            line.pack(fill="x", pady=2)
            when = datetime.fromtimestamp(item["started_at"]).strftime("%d/%m %H:%M")
            ctk.CTkLabel(
                line, text=when, text_color=MUTED, font=(FONT, 9), width=84,
            ).pack(side="left", padx=(10, 4), pady=7)
            ctk.CTkLabel(
                line, text=f"{item['title']} — {item['artist']}",
                text_color=TEXT, font=(FONT, 10), anchor="w",
            ).pack(side="left", fill="x", expand=True)
            ctk.CTkLabel(
                line, text=format_duration_long(item["listened_seconds"]),
                text_color=MUTED, font=(FONT, 9),
            ).pack(side="right", padx=10)

    def _chart(
        self, parent: ctk.CTkFrame, values: list[float], labels: list[str],
        label_step: int = 1,
    ) -> None:
        height = 150
        canvas = tk.Canvas(
            parent, height=height, bg=PANEL, highlightthickness=0, bd=0,
        )
        canvas.pack(fill="x", pady=(6, 0))
        accent = self.player.accent
        maximum = max(values) or 1.0

        def redraw(_event: Any = None) -> None:
            try:
                canvas.delete("all")
                width = max(canvas.winfo_width(), 300)
                left, right, top, bottom = 10, width - 10, 18, height - 22
                slot = (right - left) / max(1, len(values))
                bar_width = max(2.0, slot * 0.6)
                for index, value in enumerate(values):
                    x = left + index * slot + (slot - bar_width) / 2
                    bar_height = (bottom - top) * (value / maximum) if value > 0 else 0
                    if bar_height > 0:
                        canvas.create_rectangle(
                            x, bottom - bar_height, x + bar_width, bottom,
                            fill=accent, outline="",
                        )
                    if index % label_step == 0:
                        canvas.create_text(
                            x + bar_width / 2, height - 8, text=labels[index],
                            fill=MUTED, font=(FONT, 8),
                        )
                if maximum > 1:
                    canvas.create_text(
                        right, 8, text=format_duration_long(maximum), anchor="ne",
                        fill=MUTED, font=(FONT, 8),
                    )
            except tk.TclError:
                # O painel foi fechado/redesenhado antes do callback.
                return

        canvas.bind("<Configure>", redraw)
        canvas.after(30, redraw)


class PedradaPlayer:
    def __init__(self, root: ctk.CTk, config: dict[str, Any] | None = None) -> None:
        self.root = root
        self.config = dict(config or {})
        self.theme_name = apply_theme(str(self.config.get("theme", DEFAULT_THEME)))
        ctk.set_appearance_mode("light" if self.theme_name in LIGHT_THEMES else "dark")
        self.root.title(f"Pedrada Player {APP_VERSION}")
        self.root.geometry("520x820")
        self.root.minsize(430, 680)
        self.root.configure(fg_color=BG)

        # Buffer pequeno reduz a latência de iniciar e trocar músicas.
        pygame.mixer.pre_init(44100, -16, 2, 512)
        # A fila sem intervalo usa eventos de fim de música. No pygame, a
        # fila de eventos pertence ao subsistema de vídeo, mesmo que toda a
        # interface seja feita em Tkinter. Inicializá-lo não cria janela.
        if not pygame.display.get_init():
            pygame.display.init()
        pygame.mixer.init()
        self.initial_volume = max(0, min(100, int(self.config.get("volume", 80))))
        pygame.mixer.music.set_volume(self.initial_volume / 100)
        pygame.mixer.music.set_endevent(MUSIC_END_EVENT)

        self.tracks: list[Track] = []
        self.current = -1
        self.queued_index: int | None = None
        self.playing = False
        self.paused = False
        self.position = 0.0
        self.position_anchor = time.monotonic()
        self.seek_after_id: str | None = None
        self.cover_photo: ctk.CTkImage | None = None
        self.row_buttons: dict[int, ctk.CTkButton] = {}
        self.accent = ACCENT
        self.folder = ""
        self.filter_field = "Tudo"
        self.visible_indices: list[int] = []
        self._filter_after_id: str | None = None
        self.search_var = tk.StringVar()
        self.filter_var = tk.StringVar(value="Tudo")
        self.theme_var = tk.StringVar(value=self.theme_name)
        self.shuffle = bool(self.config.get("shuffle", False))
        saved_repeat = str(self.config.get("repeat", "off"))
        self.repeat_mode = saved_repeat if saved_repeat in {"off", "all", "one"} else "off"
        self.play_history: list[int] = []
        self.rpc_queue: queue.Queue[tuple[bool, str]] = queue.Queue()
        self.cover_ready_queue: queue.Queue[str] = queue.Queue()
        self.cover_uploader = CoverUploader(self.cover_ready_queue.put)
        self.stats = ListeningStats()
        self.stats_last_position = 0.0
        self.stats_flush_at = time.monotonic() + 15
        self.stats_window: StatsWindow | None = None

        self.search_var.trace_add("write", lambda *_args: self._schedule_filter())
        self._build_ui()
        self.rpc = DiscordRPC(DISCORD_CLIENT_ID, self._rpc_status)
        self._tick()

    # ---------- Interface ----------
    def _build_ui(self) -> None:
        self.root.configure(fg_color=BG)
        header = ctk.CTkFrame(self.root, fg_color="transparent")
        header.pack(fill="x", padx=18, pady=(14, 5))

        ctk.CTkButton(
            header, text="▣  Pasta", command=self.pick_folder,
            fg_color=PANEL, hover_color=HOVER, text_color=TEXT,
            corner_radius=11, height=36, font=(FONT, 11, "bold"),
        ).pack(side="left")

        ctk.CTkButton(
            header, text="▤  Status", command=self.show_status,
            fg_color=PANEL, hover_color=HOVER, text_color=TEXT,
            corner_radius=11, height=36, font=(FONT, 11, "bold"),
        ).pack(side="left", padx=(7, 0))

        self.theme_menu = ctk.CTkOptionMenu(
            header, values=list(THEMES), variable=self.theme_var,
            command=self._change_theme, width=104, height=36,
            fg_color=PANEL, button_color=PANEL, button_hover_color=HOVER,
            text_color=TEXT, dropdown_fg_color=PANEL, dropdown_hover_color=HOVER,
            dropdown_text_color=TEXT, font=(FONT, 10),
        )
        self.theme_menu.pack(side="right")

        info_row = ctk.CTkFrame(self.root, fg_color="transparent")
        info_row.pack(fill="x", padx=18, pady=(0, 6))
        self.folder_label = ctk.CTkLabel(
            info_row, text="Nenhuma pasta selecionada", text_color=MUTED,
            font=(FONT, 10), anchor="w",
        )
        self.folder_label.pack(side="left", fill="x", expand=True)

        rpc_frame = ctk.CTkFrame(info_row, fg_color="transparent")
        rpc_frame.pack(side="right")
        self.rpc_dot = ctk.CTkLabel(rpc_frame, text="●", text_color=DOT_OFF, font=(FONT, 13))
        self.rpc_dot.pack(side="left", padx=(0, 4))
        self.rpc_label = ctk.CTkLabel(rpc_frame, text="Conectando RPC", text_color=MUTED, font=(FONT, 9))
        self.rpc_label.pack(side="left")

        # Busca, filtro e limpar ficam dentro de uma única barra arredondada
        # para não parecerem três controles soltos.
        search_row = ctk.CTkFrame(self.root, fg_color=PANEL, corner_radius=12, height=40)
        search_row.pack(fill="x", padx=18, pady=(0, 6))
        search_row.pack_propagate(False)
        self.search_entry = ctk.CTkEntry(
            search_row, height=36, border_width=0,
            placeholder_text="Buscar música, artista ou álbum",
            fg_color="transparent", text_color=TEXT,
            placeholder_text_color=MUTED, font=(FONT, 11),
        )
        self.search_entry.pack(side="left", fill="both", expand=True, padx=(10, 0), pady=2)
        self.search_entry.bind("<KeyRelease>", self._on_search_key)
        self.search_entry.bind("<FocusOut>", self._on_search_key)
        self.search_entry.bind("<<Paste>>", self._sync_search_soon)
        self.search_entry.bind("<<Cut>>", self._sync_search_soon)
        self.filter_menu = ctk.CTkOptionMenu(
            search_row, values=["Tudo", "Título", "Artista", "Álbum"],
            variable=self.filter_var, command=self._change_filter,
            width=82, height=30, fg_color=PANEL, button_color=PANEL,
            button_hover_color=HOVER, text_color=MUTED,
            dropdown_fg_color=PANEL, dropdown_hover_color=HOVER,
            dropdown_text_color=TEXT, font=(FONT, 10),
        )
        self.filter_menu.pack(side="left", padx=(2, 0))
        ctk.CTkButton(
            search_row, text="✕", width=26, height=26, command=self._clear_filter,
            fg_color="transparent", hover_color=HOVER, text_color=MUTED,
            corner_radius=8, font=(FONT, 11),
        ).pack(side="left", padx=(0, 7))

        self.cover_frame = ctk.CTkFrame(
            self.root, fg_color=PANEL, corner_radius=COVER_RADIUS,
            width=COVER_SIZE, height=COVER_SIZE,
        )
        self.cover_frame.pack(pady=(4, 2))
        self.cover_frame.pack_propagate(False)
        self.cover_label = ctk.CTkLabel(self.cover_frame, text="")
        self.cover_label.pack(fill="both", expand=True)
        self._show_cover(None)

        self.title_label = ctk.CTkLabel(self.root, text="Escolha uma pasta", text_color=TEXT, font=(FONT, 17, "bold"), wraplength=450, justify="center")
        self.title_label.pack(pady=(10, 0))
        self.artist_label = ctk.CTkLabel(self.root, text="", text_color=ACCENT, font=(FONT, 12), wraplength=450, justify="center")
        self.artist_label.pack(pady=(0, 2))
        self.num_label = ctk.CTkLabel(self.root, text="", text_color=MUTED, font=(FONT, 9, "bold"))
        self.num_label.pack()

        progress_frame = ctk.CTkFrame(self.root, fg_color="transparent")
        progress_frame.pack(fill="x", padx=24, pady=(9, 0))
        self.progress = ctk.CTkSlider(
            progress_frame, from_=0, to=1, height=14, command=self._seek,
            progress_color=ACCENT, button_color=ACCENT, button_hover_color=ACCENT_DARK, fg_color=TRACK,
        )
        self.progress.pack(fill="x")

        time_frame = ctk.CTkFrame(self.root, fg_color="transparent")
        time_frame.pack(fill="x", padx=26, pady=(2, 0))
        self.time_label = ctk.CTkLabel(time_frame, text="0:00 / 0:00", text_color=MUTED, font=(FONT, 9))
        self.time_label.pack(side="left")
        self.vol_label = ctk.CTkLabel(time_frame, text=f"Vol {self.initial_volume}%", text_color=MUTED, font=(FONT, 9))
        self.vol_label.pack(side="right")
        self.volume = ctk.CTkSlider(
            time_frame, from_=0, to=100, number_of_steps=100, width=104, height=10,
            command=self._volume, progress_color=ACCENT, button_color=ACCENT,
            button_hover_color=ACCENT_DARK, fg_color=TRACK,
        )
        self.volume.set(self.initial_volume)
        self.volume.pack(side="right", padx=(8, 8))

        controls = ctk.CTkFrame(self.root, fg_color="transparent")
        controls.pack(pady=(6, 2))
        self.shuffle_btn = self._control_button(controls, "⇄", 40, self.toggle_shuffle)
        self.shuffle_btn.pack(side="left", padx=(0, 2))
        self._control_button(controls, "⏮", 44, self.prev).pack(side="left", padx=6)
        self.play_btn = ctk.CTkButton(
            controls, text="▶", width=64, height=64, corner_radius=32, command=self.toggle_play,
            fg_color=ACCENT, hover_color=ACCENT_DARK, text_color=ON_ACCENT, font=(FONT, 24, "bold"),
        )
        self.play_btn.pack(side="left", padx=8)
        self._control_button(controls, "⏭", 44, self.next).pack(side="left", padx=6)
        self.repeat_btn = self._control_button(controls, "↻", 40, self.cycle_repeat)
        self.repeat_btn.pack(side="left", padx=(2, 0))

        self.playlist = ctk.CTkScrollableFrame(
            self.root, fg_color=PANEL, corner_radius=16,
            scrollbar_button_color=SCROLL, scrollbar_button_hover_color=SCROLL_HOVER,
        )
        self.playlist.pack(fill="both", expand=True, padx=18, pady=(6, 14))

        self.root.bind("<space>", self._key_space)
        self.root.bind("<Right>", self._key_next)
        self.root.bind("<Left>", self._key_prev)
        self.root.protocol("WM_DELETE_WINDOW", self._on_close)
        self._update_mode_buttons()
        self._update_play_button()

    @staticmethod
    def _is_text_input(event: Any) -> bool:
        try:
            return isinstance(event.widget, (tk.Entry, tk.Text)) or event.widget.winfo_class() in {
                "Entry", "TEntry", "Text",
            }
        except Exception:
            return False

    def _key_space(self, event: Any) -> None:
        if not self._is_text_input(event):
            self.toggle_play()

    def _key_next(self, event: Any) -> None:
        if not self._is_text_input(event):
            self.next()

    def _key_prev(self, event: Any) -> None:
        if not self._is_text_input(event):
            self.prev()

    @staticmethod
    def _control_button(parent: Any, text: str, size: int, command: Any) -> ctk.CTkButton:
        return ctk.CTkButton(
            parent, text=text, width=size, height=size, corner_radius=size // 2, command=command,
            fg_color="transparent", hover_color=HOVER, text_color=TEXT, font=(FONT, 16),
        )

    # ---------- Biblioteca ----------
    def pick_folder(self) -> None:
        from tkinter import filedialog
        folder = filedialog.askdirectory(title="Escolha a pasta com as músicas")
        if folder:
            self.load_folder(folder)

    def load_folder(self, folder: str) -> None:
        self.folder = folder
        self.tracks = scan_folder(folder)
        if not self.tracks:
            from tkinter import messagebox
            messagebox.showwarning("Sem músicas", "Nenhum arquivo de áudio compatível foi encontrado.")
            return
        self.search_var.set("")
        self.filter_var.set("Tudo")
        self.filter_field = "Tudo"
        self.play_history.clear()
        if hasattr(self, "search_entry") and self.search_entry.get():
            self.search_entry.delete(0, "end")
        self.folder_label.configure(text=f"{Path(folder).name} · {len(self.tracks)} faixas")
        self._build_playlist()
        self.play_track(0)

    def _on_search_key(self, _event: Any = None) -> None:
        """Mantém a variável de busca sincronizada com o campo de texto."""
        self.search_var.set(self.search_entry.get())

    def _sync_search_soon(self, _event: Any = None) -> None:
        """Sincroniza depois de colar/recortar, quando o texto já mudou."""
        self.root.after_idle(self._on_search_key)

    def _schedule_filter(self) -> None:
        if not hasattr(self, "playlist"):
            return
        if self._filter_after_id is not None:
            try:
                self.root.after_cancel(self._filter_after_id)
            except Exception:
                pass
        self._filter_after_id = self.root.after(120, self._render_playlist)

    def _change_filter(self, value: str) -> None:
        self.filter_field = value
        self._render_playlist()

    def _clear_filter(self) -> None:
        if hasattr(self, "search_entry") and self.search_entry.get():
            self.search_entry.delete(0, "end")
        self.search_var.set("")
        self.filter_var.set("Tudo")
        self.filter_field = "Tudo"
        self._render_playlist()

    @staticmethod
    def _track_matches(track: Track, query: str, field: str) -> bool:
        if not query:
            return True
        if field == "Título":
            haystack = track.display_title
        elif field == "Artista":
            haystack = track.display_artist
        elif field == "Álbum":
            haystack = track.album
        else:
            haystack = " ".join(
                (track.display_title, track.display_artist, track.album, track.genre, track.path.name)
            )
        return query in normalize_text(haystack)

    def _build_playlist(self) -> None:
        """Cria as linhas uma única vez; a busca só mostra ou esconde."""
        if not hasattr(self, "playlist"):
            return
        for widget in self.playlist.winfo_children():
            widget.destroy()
        self.row_buttons.clear()
        for index, track in enumerate(self.tracks):
            prefix = f"{track.number:02d} · " if track.number is not None else ""
            label = prefix + track.display_title
            if track.artist:
                label += f"   —   {track.artist}"
            self.row_buttons[index] = ctk.CTkButton(
                self.playlist, text=label, anchor="w", height=35,
                command=lambda i=index: self.play_track(i),
                fg_color="transparent", hover_color=HOVER, text_color=TEXT,
                corner_radius=9, font=(FONT, 11),
            )
        self.empty_label = ctk.CTkLabel(
            self.playlist, text="Nenhuma faixa encontrada.",
            text_color=MUTED, font=(FONT, 12),
        )
        self._render_playlist()

    def _render_playlist(self) -> None:
        if not hasattr(self, "playlist") or not hasattr(self, "empty_label"):
            return
        self._filter_after_id = None
        query = normalize_text(self.search_var.get().strip())
        field = self.filter_var.get()
        self.visible_indices = [
            index for index, track in enumerate(self.tracks)
            if self._track_matches(track, query, field)
        ]
        # Reempacota na ordem original: esconder/mostrar sem recriar mantém a
        # interface estável e evita o piscar a cada tecla digitada.
        for button in self.row_buttons.values():
            button.pack_forget()
        for index in self.visible_indices:
            self.row_buttons[index].pack(fill="x", padx=0, pady=0)
        if self.visible_indices:
            self.empty_label.pack_forget()
        else:
            self.empty_label.pack(pady=30)
        self._highlight_playlist()

    def _highlight_playlist(self) -> None:
        for index, button in self.row_buttons.items():
            button.configure(
                fg_color=ROW_ACTIVE if index == self.current else "transparent",
                text_color=self.accent if index == self.current else TEXT,
            )


    # ---------- Reprodução ----------
    def play_track(self, index: int, remember: bool = True) -> None:
        if not 0 <= index < len(self.tracks):
            return
        if remember and 0 <= self.current < len(self.tracks) and self.current != index:
            self._remember_track(self.current)
        self._finish_stats_session()
        try:
            # Desabilita o evento durante stop para não confundir troca manual
            # com o fim natural da música anterior.
            pygame.mixer.music.set_endevent()
            pygame.mixer.music.stop()
            pygame.event.clear(MUSIC_END_EVENT)
            pygame.mixer.music.load(str(self.tracks[index].path))
            pygame.mixer.music.play()
            pygame.mixer.music.set_endevent(MUSIC_END_EVENT)
        except pygame.error as error:
            from tkinter import messagebox
            messagebox.showerror("Não foi possível tocar", f"{self.tracks[index].path.name}\n\n{error}")
            pygame.mixer.music.set_endevent(MUSIC_END_EVENT)
            return

        self.current = index
        self.queued_index = None
        self.playing = True
        self.paused = False
        self.position = 0.0
        self.position_anchor = time.monotonic()
        self._begin_stats_session(index)
        self._queue_next_track()
        self._refresh_track_ui()
        self._update_play_button()
        self._update_rpc()

    def _remember_track(self, index: int) -> None:
        if index < 0:
            return
        self.play_history.append(index)
        if len(self.play_history) > 200:
            del self.play_history[:-200]

    # ---------- Aleatório e repetição ----------
    def _pick_next(self, natural: bool) -> int | None:
        if not self.tracks or self.current < 0:
            return None
        if natural and self.repeat_mode == "one":
            return self.current
        if self.shuffle:
            if len(self.tracks) == 1:
                return 0
            choices = [index for index in range(len(self.tracks)) if index != self.current]
            return random.choice(choices)
        if self.current + 1 < len(self.tracks):
            return self.current + 1
        if self.repeat_mode == "all" or not natural:
            return 0
        return None

    def toggle_shuffle(self) -> None:
        self.shuffle = not self.shuffle
        self._update_mode_buttons()
        self._requeue_next()
        self._save_preferences()

    def cycle_repeat(self) -> None:
        order = ("off", "all", "one")
        self.repeat_mode = order[(order.index(self.repeat_mode) + 1) % len(order)]
        self._update_mode_buttons()
        self._requeue_next()
        self._save_preferences()

    def _update_mode_buttons(self) -> None:
        if hasattr(self, "shuffle_btn"):
            self.shuffle_btn.configure(
                text_color=self.accent if self.shuffle else MUTED,
                fg_color=ROW_ACTIVE if self.shuffle else "transparent",
            )
        if hasattr(self, "repeat_btn"):
            labels = {"off": "↻", "all": "↻", "one": "↻¹"}
            self.repeat_btn.configure(
                text=labels[self.repeat_mode],
                text_color=self.accent if self.repeat_mode != "off" else MUTED,
                fg_color=ROW_ACTIVE if self.repeat_mode != "off" else "transparent",
            )

    def _requeue_next(self) -> None:
        """Recalcula a próxima faixa quando aleatório/repetição mudam."""
        if not self.tracks or self.current < 0:
            return
        previous = self.queued_index
        next_index = self._pick_next(natural=True)
        if next_index is None:
            # O SDL_mixer não tem "desenfileirar": reinicia a faixa atual para
            # limpar uma fila antiga e respeitar o fim da playlist.
            if previous is not None:
                position = self.current_position()
                duration = self.tracks[self.current].duration
                position = min(position, max(0.0, duration - 0.25))
                try:
                    pygame.mixer.music.play(start=position)
                    if self.paused:
                        pygame.mixer.music.pause()
                except pygame.error:
                    pass
                self.position = position
                self.position_anchor = time.monotonic()
                self.stats_last_position = position
            self.queued_index = None
            return
        self.cover_uploader.request(self.tracks[next_index].rpc_cover_name)
        try:
            pygame.mixer.music.queue(str(self.tracks[next_index].path))
            self.queued_index = next_index
        except pygame.error:
            self.queued_index = None

    # ---------- Estatísticas ----------
    def show_status(self) -> None:
        if self.stats_window is not None and self.stats_window.winfo_exists():
            self.stats_window.refresh()
            self.stats_window.focus()
            self.stats_window.lift()
            return
        self.stats_window = StatsWindow(self.root, self)

    def _begin_stats_session(self, index: int) -> None:
        if not 0 <= index < len(self.tracks):
            return
        self.stats.start_track(self.tracks[index])
        self.stats_last_position = 0.0
        self.stats_flush_at = time.monotonic() + 15

    def _finish_stats_session(self, completed: bool = False) -> None:
        if 0 <= self.current < len(self.tracks):
            track = self.tracks[self.current]
            position = self.current_position()
            if track.duration > 0 and position >= track.duration * 0.9:
                completed = True
        self.stats.finish(completed=completed)

    def _queue_next_track(self) -> None:
        """Pré-carrega a próxima música: o SDL_mixer muda sem o atraso do load()."""
        if not self.tracks or self.current < 0:
            return
        next_index = self._pick_next(natural=True)
        self.queued_index = None
        if next_index is None:
            return
        # Já envia a capa da próxima faixa para o host público, para que ela
        # apareça no Discord imediatamente quando a troca acontecer.
        self.cover_uploader.request(self.tracks[next_index].rpc_cover_name)
        try:
            pygame.mixer.music.queue(str(self.tracks[next_index].path))
            self.queued_index = next_index
        except pygame.error:
            # Caso o formato não suporte queue(), ainda toca a próxima faixa.
            self.queued_index = None

    def _on_natural_track_end(self) -> None:
        if not self.playing or self.paused or self.current < 0:
            return
        if self.queued_index is None:
            next_index = self._pick_next(natural=True)
            if next_index is None:
                self._stop_at_end()
                return
            self.play_track(next_index)
            return

        # A próxima já começou no mixer. Atualizamos somente estado, UI e RPC;
        # não chamamos stop/load/play e, portanto, não introduzimos silêncio.
        self._finish_stats_session(completed=True)
        if self.queued_index != self.current:
            self._remember_track(self.current)
        self.current = self.queued_index
        self.queued_index = None
        self.position = 0.0
        self.position_anchor = time.monotonic()
        self._begin_stats_session(self.current)
        self._queue_next_track()
        self._refresh_track_ui()
        self._update_play_button()
        self._update_rpc()

    def _stop_at_end(self) -> None:
        self._finish_stats_session(completed=True)
        self.playing = False
        self.paused = False
        self.queued_index = None
        if 0 <= self.current < len(self.tracks):
            track = self.tracks[self.current]
            self.position = track.duration
            self.progress.set(self.position)
            self.time_label.configure(
                text=f"{format_time(self.position)} / {format_time(track.duration)}"
            )
        self._update_play_button()
        self.rpc.set_activity(None)

    def toggle_play(self) -> None:
        if not self.tracks:
            return
        if not self.playing:
            self.play_track(max(0, self.current))
            return
        if self.paused:
            pygame.mixer.music.unpause()
            self.paused = False
            self.position_anchor = time.monotonic()
            self.stats_last_position = self.position
        else:
            self.position = self.current_position()
            self.stats.flush()
            pygame.mixer.music.pause()
            self.paused = True
        self._update_play_button()
        self._update_rpc()

    def next(self) -> None:
        if self.tracks:
            next_index = self._pick_next(natural=False)
            if next_index is not None:
                self.play_track(next_index)

    def prev(self) -> None:
        if not self.tracks:
            return
        if self.shuffle and self.play_history:
            self.play_track(self.play_history.pop(), remember=False)
        else:
            self.play_track((self.current - 1) % len(self.tracks))

    def _seek(self, value: float) -> None:
        if not self.playing or self.current < 0:
            return
        target = max(0.0, min(float(value), self.tracks[self.current].duration))
        try:
            pygame.mixer.music.set_pos(target)
        except pygame.error:
            # Alguns backends do SDL_mixer não implementam set_pos para MP3.
            try:
                pygame.mixer.music.play(start=target)
                if self.paused:
                    pygame.mixer.music.pause()
            except pygame.error:
                return
        self.position = target
        self.position_anchor = time.monotonic()
        self.stats_last_position = target
        if self.seek_after_id is not None:
            self.root.after_cancel(self.seek_after_id)
        self.seek_after_id = self.root.after(250, self._update_rpc)

    def _volume(self, value: float) -> None:
        self.initial_volume = int(float(value))
        pygame.mixer.music.set_volume(float(value) / 100)
        self.vol_label.configure(text=f"Vol {self.initial_volume}%")

    def current_position(self) -> float:
        if self.current < 0:
            return 0.0
        if self.paused:
            return self.position
        duration = self.tracks[self.current].duration
        return min(duration, self.position + time.monotonic() - self.position_anchor)

    def _tick(self) -> None:
        self._drain_rpc_queue()

        # Quando o upload de uma capa termina, atualiza o RPC se for a faixa atual.
        try:
            while True:
                ready = self.cover_ready_queue.get_nowait()
                if 0 <= self.current < len(self.tracks) and self.tracks[self.current].rpc_cover_name == ready:
                    self._update_rpc()
        except queue.Empty:
            pass

        try:
            for _event in pygame.event.get([MUSIC_END_EVENT]):
                self._on_natural_track_end()
        except pygame.error:
            pass

        if self.playing and self.current >= 0:
            track = self.tracks[self.current]
            position = self.current_position()
            self.time_label.configure(text=f"{format_time(position)} / {format_time(track.duration)}")
            self.progress.set(position)
            if not self.paused:
                delta = position - self.stats_last_position
                # Ignora saltos da barra de progresso e travadas longas da
                # interface: só conta o avanço real do áudio.
                if 0 < delta <= 1.5:
                    self.stats.add_listened(delta)
                self.stats_last_position = position
                if time.monotonic() >= self.stats_flush_at:
                    self.stats.flush()
                    self.stats_flush_at = time.monotonic() + 15
        self.root.after(50, self._tick)

    # ---------- Discord RPC ----------
    def _rpc_status(self, connected: bool, message: str) -> None:
        self.rpc_queue.put((connected, message))

    def _drain_rpc_queue(self) -> None:
        try:
            while True:
                connected, message = self.rpc_queue.get_nowait()
                self.rpc_dot.configure(text_color=ACCENT if connected else DOT_OFF)
                self.rpc_label.configure(text=message)
        except queue.Empty:
            pass

    def _discord_cover_url(self, track: Track) -> str | None:
        """Retorna uma URL pública da arte extraída da faixa (nunca localhost)."""
        if not track.rpc_cover_name:
            return None
        if PUBLIC_COVER_BASE_URL:
            return f"{PUBLIC_COVER_BASE_URL}/{urllib.parse.quote(track.rpc_cover_name, safe='')}"
        url = self.cover_uploader.get(track.rpc_cover_name)
        if url is None:
            # Ainda não foi enviada: dispara o upload e o RPC é atualizado
            # automaticamente quando terminar (ver _tick).
            self.cover_uploader.request(track.rpc_cover_name)
        return url

    def _update_rpc(self) -> None:
        if self.current < 0 or not self.playing:
            self.rpc.set_activity(None)
            return
        track = self.tracks[self.current]
        position = self.current_position()
        timestamp_start = int(time.time() - position)
        timestamps: dict[str, int] = {}
        if not self.paused:
            timestamps = {
                "start": timestamp_start,
                "end": timestamp_start + max(1, int(track.duration)),
            }

        state = track.display_artist
        if track.album:
            state += f" • {track.album}"
        if self.paused:
            state += " • Pausado"

        cover_url = self._discord_cover_url(track)
        assets: dict[str, Any] = {"large_text": f"{track.display_title} — {track.display_artist}"}
        if cover_url:
            assets["large_image"] = cover_url

        activity: dict[str, Any] = {
            "type": 2,  # Listening / Ouvindo
            "name": DISCORD_ACTIVITY_NAME,
            "details": track.display_title,
            "state": state,
            "timestamps": timestamps,
            "assets": assets,
            "status_display_type": 2,  # Mostra título da faixa no status.
            "instance": False,
        }
        if track.source_url:
            activity["buttons"] = [{"label": "Abrir música", "url": track.source_url}]
        self.rpc.set_activity(activity)

    # ---------- Aparência ----------
    def _refresh_track_ui(self) -> None:
        if not 0 <= self.current < len(self.tracks):
            return
        track = self.tracks[self.current]
        number = track.number if track.number is not None else self.current + 1
        self.title_label.configure(text=track.display_title)
        self.artist_label.configure(text=track.display_artist)
        self.num_label.configure(text=f"FAIXA {number:02d} DE {len(self.tracks)}")
        self.progress.configure(to=max(1.0, track.duration))
        self.progress.set(0)
        self._show_cover(track.cover)
        self._apply_accent(track.cover)
        self._highlight_playlist()
        self._update_play_button()

    def _update_play_button(self) -> None:
        if hasattr(self, "play_btn"):
            self.play_btn.configure(text="❚❚" if self.playing and not self.paused else "▶")

    def _apply_accent(self, image: Image.Image | None) -> None:
        self.accent = dominant_color(image)
        self._apply_accent_colors()

    def _apply_accent_colors(self) -> None:
        dark = self._darken(self.accent)
        self.play_btn.configure(
            fg_color=self.accent, hover_color=dark, text_color=readable_text(self.accent),
        )
        self.progress.configure(progress_color=self.accent, button_color=self.accent, button_hover_color=dark)
        self.volume.configure(progress_color=self.accent, button_color=self.accent, button_hover_color=dark)
        self.artist_label.configure(text_color=self.accent)

    def _change_theme(self, name: str) -> None:
        name = str(name)
        if name == self.theme_name:
            return
        old_palette = current_palette()
        self.theme_name = apply_theme(name)
        self.theme_var.set(self.theme_name)
        ctk.set_appearance_mode("light" if self.theme_name in LIGHT_THEMES else "dark")
        new_palette = current_palette()

        # Sem faixa tocando, o acento volta a ser o da paleta. Com uma faixa
        # tocando, ele continua vindo da capa e é reaplicado logo abaixo.
        if self.current < 0:
            self.accent = ACCENT
        mapping = {
            old_palette[field].lower(): new_palette[field].lower()
            for field in THEME_FIELDS
            if old_palette[field].lower() != new_palette[field].lower()
        }
        recolor_tree(self.root, mapping)
        self.root.configure(fg_color=BG)
        self._apply_accent_colors()
        self._highlight_playlist()
        self._update_mode_buttons()
        cover = (
            self.tracks[self.current].cover
            if 0 <= self.current < len(self.tracks)
            else None
        )
        self._show_cover(cover)
        if self.stats_window is not None and self.stats_window.winfo_exists():
            self.stats_window.apply_theme(mapping)
        self._save_preferences()

    def _save_preferences(self) -> None:
        self.config.update({
            "theme": self.theme_name,
            "volume": int(self.initial_volume),
            "shuffle": self.shuffle,
            "repeat": self.repeat_mode,
        })
        save_config(self.config)

    @staticmethod
    def _darken(color: str, factor: float = 0.82) -> str:
        try:
            red = int(color[1:3], 16)
            green = int(color[3:5], 16)
            blue = int(color[5:7], 16)
            return f"#{int(red * factor):02x}{int(green * factor):02x}{int(blue * factor):02x}"
        except (ValueError, IndexError):
            return ACCENT_DARK

    def _show_cover(self, image: Image.Image | None) -> None:
        if image is None:
            image = Image.new("RGB", (COVER_SIZE, COVER_SIZE), PANEL)
            draw = ImageDraw.Draw(image)
            draw.text(
                (COVER_SIZE // 2, COVER_SIZE // 2), "♪",
                fill=SCROLL_HOVER, anchor="mm",
            )
        inner = COVER_SIZE - 8
        display = rounded_image(image, inner, COVER_RADIUS)
        self.cover_photo = ctk.CTkImage(light_image=display, dark_image=display, size=(inner, inner))
        self.cover_label.configure(image=self.cover_photo)

    def _on_close(self) -> None:
        self._save_preferences()
        self._finish_stats_session()
        self.stats.close()
        self.rpc.close()
        pygame.mixer.music.stop()
        pygame.mixer.quit()
        if pygame.display.get_init():
            pygame.display.quit()
        self.root.destroy()


def _text_bar(value: float, maximum: float, width: int = 18) -> str:
    if maximum <= 0:
        return "·" * width
    filled = max(0, min(width, int(round(width * value / maximum))))
    return "█" * filled + "·" * (width - filled)


def print_status(days: int | None, as_json: bool = False) -> None:
    """Relatório de audição no terminal, sem abrir a interface."""
    stats = ListeningStats()
    try:
        data = stats.summary(days)
    finally:
        stats.close()

    if as_json:
        print(json.dumps(data, ensure_ascii=False, indent=2))
        return

    period = f"últimos {days} dias" if days else "todo o período"
    print()
    print(f"  PEDRADA PLAYER · STATUS — {period}")
    print("  " + "─" * 58)
    if data["plays"] == 0:
        print("  Nenhuma música registrada ainda. Toque algo no player primeiro.")
        print()
        return

    print(f"  Tempo ouvido ....... {format_duration_long(data['seconds']):>14}")
    print(f"  Músicas iniciadas .. {data['plays']:>14}")
    print(f"  Faixas diferentes .. {data['tracks']:>14}")
    print(f"  Dias com audição ... {data['days_active']:>14}")
    if data["first_at"]:
        first = datetime.fromtimestamp(data["first_at"]).strftime("%d/%m/%Y %H:%M")
        print(f"  Primeiro registro .. {first:>14}")

    print("\n  MÚSICAS MAIS OUVIDAS")
    if data["top_tracks"]:
        maximum = data["top_tracks"][0]["seconds"] or 1
        for position, item in enumerate(data["top_tracks"], start=1):
            print(f"  {position:>2}. {item['title']} — {item['artist']}")
            print(
                f"      {item['plays']}× · {format_duration_long(item['seconds'])}  "
                f"{_text_bar(item['seconds'], maximum)}"
            )
    else:
        print("  (sem dados)")

    print("\n  ARTISTAS MAIS OUVIDOS")
    if data["top_artists"]:
        maximum = data["top_artists"][0]["seconds"] or 1
        for position, item in enumerate(data["top_artists"], start=1):
            print(
                f"  {position:>2}. {item['artist']}  "
                f"{format_duration_long(item['seconds'])}  "
                f"{_text_bar(item['seconds'], maximum)}"
            )
    else:
        print("  (sem dados)")

    print("\n  ÁLBUNS MAIS OUVIDOS")
    if data["top_albums"]:
        maximum = data["top_albums"][0]["seconds"] or 1
        for position, item in enumerate(data["top_albums"], start=1):
            print(
                f"  {position:>2}. {item['album']}  "
                f"{format_duration_long(item['seconds'])}  "
                f"{_text_bar(item['seconds'], maximum)}"
            )
    else:
        print("  (sem dados)")

    print("\n  GÊNEROS MAIS OUVIDOS")
    if data["top_genres"]:
        maximum = data["top_genres"][0]["seconds"] or 1
        for position, item in enumerate(data["top_genres"], start=1):
            print(
                f"  {position:>2}. {item['genre']}  "
                f"{format_duration_long(item['seconds'])}  "
                f"{_text_bar(item['seconds'], maximum)}"
            )
    else:
        print("  (sem dados)")

    peak = data["peak_hour"]
    print("\n  HORÁRIOS EM QUE VOCÊ MAIS OUVE")
    if peak:
        print(f"  Pico: {peak['hour']:02d}h com {format_duration_long(peak['seconds'])}")
    maximum = max((item["seconds"] for item in data["hours"]), default=0) or 1
    for item in data["hours"]:
        if item["seconds"] > 0:
            print(
                f"  {item['hour']:02d}h  {_text_bar(item['seconds'], maximum, 28)}  "
                f"{format_duration_long(item['seconds'])}"
            )

    peak = data["peak_weekday"]
    print("\n  DIAS DA SEMANA")
    if peak:
        print(f"  Pico: {WEEKDAY_NAMES[peak['weekday']]}")
    maximum = max((item["seconds"] for item in data["weekdays"]), default=0) or 1
    for item in data["weekdays"]:
        print(
            f"  {WEEKDAY_NAMES[item['weekday']]:<3}  "
            f"{_text_bar(item['seconds'], maximum, 28)}  "
            f"{format_duration_long(item['seconds'])}"
        )

    print("\n  HISTÓRICO RECENTE")
    for item in data["recent"]:
        when = datetime.fromtimestamp(item["started_at"]).strftime("%d/%m %H:%M")
        print(
            f"  {when}  {item['title']} — {item['artist']}  "
            f"({format_duration_long(item['listened_seconds'])})"
        )
    print()


def main() -> None:
    parser = argparse.ArgumentParser(
        description="Player local com Discord Rich Presence e estatísticas de audição."
    )
    parser.add_argument("folder", nargs="?", help="pasta de músicas para abrir")
    parser.add_argument(
        "--status", action="store_true",
        help="mostra o relatório de audição no terminal e sai",
    )
    parser.add_argument(
        "--days", type=int, default=None, metavar="N",
        help="limita o relatório aos últimos N dias",
    )
    parser.add_argument(
        "--json", action="store_true",
        help="imprime o relatório em JSON (use junto com --status)",
    )
    parser.add_argument(
        "--version", action="version", version=f"Pedrada Player {APP_VERSION}",
    )
    args = parser.parse_args()

    if args.status:
        print_status(args.days, as_json=args.json)
        return

    config = load_config()
    theme = apply_theme(str(config.get("theme", DEFAULT_THEME)))
    ctk.set_appearance_mode("light" if theme in LIGHT_THEMES else "dark")
    ctk.set_default_color_theme("blue" if theme in LIGHT_THEMES else "dark-blue")
    root = ctk.CTk()
    app = PedradaPlayer(root, config)
    default_folder = app_directory() / "pedrada_downloads"
    if args.folder:
        app.load_folder(args.folder)
    elif default_folder.is_dir():
        app.load_folder(str(default_folder))
    root.mainloop()


if __name__ == "__main__":
    main()
