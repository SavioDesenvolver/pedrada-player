# -*- mode: python ; coding: utf-8 -*-
"""Receita do PyInstaller para gerar um executável único do Pedrada Player."""

from PyInstaller.utils.hooks import collect_data_files

# O CustomTkinter carrega temas e fontes de arquivos JSON empacotados.
datas = collect_data_files("customtkinter")

hiddenimports = [
    "pypresence",
    "mutagen",
    "PIL._tkinter_finder",
]

a = Analysis(
    ["play.py"],
    pathex=[],
    binaries=[],
    datas=datas,
    hiddenimports=hiddenimports,
    hookspath=[],
    hooksconfig={},
    runtime_hooks=[],
    excludes=[],
    noarchive=False,
)

pyz = PYZ(a.pure)

exe = EXE(
    pyz,
    a.scripts,
    a.binaries,
    a.datas,
    [],
    name="PedradaPlayer",
    debug=False,
    bootloader_ignore_signals=False,
    strip=False,
    upx=True,
    upx_exclude=[],
    runtime_tmpdir=None,
    console=False,
    disable_windowed_traceback=False,
    argv_emulation=False,
    target_arch=None,
    codesign_identity=None,
    entitlements_file=None,
)
