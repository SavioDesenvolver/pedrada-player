"""Testes das partes sem interface do Pedrada Player.

Execute com:
    python -m unittest discover -s tests -v
"""

from __future__ import annotations

import os
import sqlite3
import tempfile
import unittest
from pathlib import Path

os.environ.setdefault("SDL_AUDIODRIVER", "dummy")
os.environ.setdefault("SDL_VIDEODRIVER", "dummy")

import play  # noqa: E402  (precisa das variáveis de ambiente acima)


def make_track(title: str, artist: str, album: str, genre: str) -> play.Track:
    return play.Track(
        path=Path(f"/tmp/{title}.mp3"),
        number=1,
        title=title,
        artist=artist,
        album=album,
        genre=genre,
        duration=120.0,
        cover=None,
        source_url=None,
        rpc_cover_name=None,
    )


class TextHelpersTest(unittest.TestCase):
    def test_normalize_removes_accents_and_case(self) -> None:
        self.assertEqual(play.normalize_text("Coração de Carro Forte"), "coracao de carro forte")

    def test_parse_filename(self) -> None:
        number, title, artist = play.parse_filename("07-Segunda Opcao-Mc Moreno, Dj Luizinho MPC.mp3")
        self.assertEqual(number, 7)
        self.assertEqual(title, "Segunda Opcao")
        self.assertEqual(artist, "Mc Moreno, Dj Luizinho MPC")

    def test_readable_text_contrast(self) -> None:
        self.assertEqual(play.readable_text("#1db954"), "#0b0b0b")
        self.assertEqual(play.readable_text("#0e1116"), "#ffffff")


class ScanFolderTest(unittest.TestCase):
    def test_recursive_scan_groups_subfolders(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "Album A").mkdir()
            (root / "Album B").mkdir()
            (root / "Album A" / "01 - Primeira - Artista.mp3").write_bytes(b"")
            (root / "Album B" / "02 - Segunda - Artista.mp3").write_bytes(b"")
            (root / "raiz.mp3").write_bytes(b"")

            tracks = play.scan_folder(directory)
            self.assertEqual(len(tracks), 3)
            self.assertEqual(
                [track.path.parent for track in tracks],
                [root, root / "Album A", root / "Album B"],
            )

    def test_non_recursive_scan(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "sub").mkdir()
            (root / "sub" / "a.mp3").write_bytes(b"")
            (root / "b.mp3").write_bytes(b"")
            self.assertEqual(len(play.scan_folder(directory, recursive=False)), 1)


class ListeningStatsTest(unittest.TestCase):
    def setUp(self) -> None:
        self.temporary = tempfile.TemporaryDirectory()
        self.db = Path(self.temporary.name) / "stats.db"
        self.stats = play.ListeningStats(self.db)

    def tearDown(self) -> None:
        self.stats.close()
        self.temporary.cleanup()

    def test_album_and_genre_aggregation(self) -> None:
        self.stats.start_track(make_track("Preta", "Hungria", "Atmosfera", "Rap"))
        self.stats.add_listened(30)
        self.stats.finish(completed=True)
        self.stats.start_track(make_track("Temporal", "Hungria", "Atmosfera", "Rap"))
        self.stats.add_listened(20)
        self.stats.finish(completed=True)
        self.stats.start_track(make_track("Outra", "Outro", "Disco", "Rock"))
        self.stats.add_listened(10)
        self.stats.finish(completed=True)

        data = self.stats.summary(None)
        self.assertEqual(data["plays"], 3)
        self.assertEqual(data["top_albums"][0]["album"], "Atmosfera")
        self.assertEqual(data["top_albums"][0]["plays"], 2)
        self.assertEqual(data["top_genres"][0]["genre"], "Rap")
        self.assertEqual(data["top_genres"][0]["plays"], 2)

    def test_migrates_database_without_genre_column(self) -> None:
        old = Path(self.temporary.name) / "old.db"
        connection = sqlite3.connect(old)
        connection.execute(
            """
            CREATE TABLE plays (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                track_path TEXT NOT NULL,
                title TEXT NOT NULL,
                artist TEXT NOT NULL,
                album TEXT NOT NULL,
                started_at REAL NOT NULL,
                ended_at REAL,
                listened_seconds REAL NOT NULL DEFAULT 0,
                track_duration REAL NOT NULL DEFAULT 0,
                completed INTEGER NOT NULL DEFAULT 0
            )
            """
        )
        connection.commit()
        connection.close()

        migrated = play.ListeningStats(old)
        try:
            columns = {row["name"] for row in migrated._conn.execute("PRAGMA table_info(plays)")}
            self.assertIn("genre", columns)
        finally:
            migrated.close()


class ThemePaletteTest(unittest.TestCase):
    def test_palette_mapping(self) -> None:
        original = play.apply_theme("Pedra")
        try:
            old = play.current_palette()
            play.apply_theme("Claro")
            new = play.current_palette()
            mapping = {
                old[field].lower(): new[field].lower()
                for field in play.THEME_FIELDS
                if old[field].lower() != new[field].lower()
            }
            self.assertEqual(play._map_color(old["bg"], mapping), new["bg"])
            self.assertEqual(
                play._map_color(("transparent", old["panel"]), mapping),
                ("transparent", new["panel"]),
            )
            self.assertIsNone(play._map_color("#abcdef", mapping))
        finally:
            play.apply_theme(original)


if __name__ == "__main__":
    unittest.main()
