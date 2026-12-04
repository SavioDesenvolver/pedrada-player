<p align="center">
  <img src="docs/banner.png" alt="Pedrada Player" width="100%">
</p>

<p align="center">
  <img alt="Python 3.10+" src="https://img.shields.io/badge/Python-3.10%2B-3776AB?style=flat-square&logo=python&logoColor=white">
  <img alt="CustomTkinter" src="https://img.shields.io/badge/UI-CustomTkinter-1DB954?style=flat-square">
  <img alt="pygame" src="https://img.shields.io/badge/audio-pygame-1DB954?style=flat-square">
  <img alt="SQLite" src="https://img.shields.io/badge/stats-SQLite-003B57?style=flat-square&logo=sqlite&logoColor=white">
  <img alt="Discord Rich Presence" src="https://img.shields.io/badge/Rich%20Presence-Discord-5865F2?style=flat-square&logo=discord&logoColor=white">
  <img alt="License MIT" src="https://img.shields.io/badge/license-MIT-1DB954?style=flat-square">
  <img alt="Status" src="https://img.shields.io/badge/status-ativo-1DB954?style=flat-square">
</p>

<p align="center">
  <strong>Player de música local para desktop com visual moderno, Discord Rich Presence e estatísticas de audição.</strong>
</p>

<p align="center">
  <a href="#-preview">Preview</a> ·
  <a href="#-funcionalidades">Funcionalidades</a> ·
  <a href="#-instalação">Instalação</a> ·
  <a href="#-como-usar">Como usar</a> ·
  <a href="#-estatísticas">Estatísticas</a> ·
  <a href="#-discord-rich-presence">Discord</a>
</p>

---

## 📸 Preview

<p align="center">
  <em>Interface e painel de status com dados de demonstração.</em>
</p>

| Player | Status |
| :---: | :---: |
| <img src="docs/screenshot-player.png" alt="Pedrada Player" width="420"> | <img src="docs/screenshot-status.png" alt="Painel de status" width="420"> |

<p align="center">
  <img src="docs/screenshot-insights.png" alt="Gráficos de audição" width="720">
</p>

---

## ✨ Funcionalidades

- 🎧 **Reprodução local** de MP3, M4A, WAV, OGG, FLAC e OPUS.
- ⚡ **Troca de faixas com pré-carregamento** usando `pygame.mixer.music.queue`, reduzindo o silêncio entre músicas.
- 📂 **Varredura recursiva** de pastas e subpastas, agrupando a biblioteca por diretório.
- 🎨 **Interface moderna** em CustomTkinter, com capa em destaque e cor de acento extraída da própria arte.
- 💿 **Leitura de metadados e capas** embutidas (ID3, Vorbis, MP4) com `mutagen`, além de capas locais (`cover.jpg`, `folder.jpg`, etc.).
- 🔎 **Busca e filtro na playlist** por título, artista ou álbum, com tolerância a acentos e atualização ao digitar.
- 🔀 **Modo aleatório e repetição** (desligada, tudo ou uma faixa), com histórico para voltar no aleatório.
- 🟣 **Discord Rich Presence** com título, artista, álbum, capa, botão de origem e barra de progresso.
- ☁️ **Capas no Discord** enviadas automaticamente para o Litterbox (72h) ou para um host público próprio.
- 📊 **Estatísticas persistentes em SQLite**: tempo ouvido, músicas, artistas, álbuns e gêneros mais tocados, horários, dias da semana e histórico.
- 🔎 **Filtros de período** no painel: 7 dias, 30 dias ou todo o histórico.
- 🎨 **Temas de interface**: Pedra, Meia-noite, Neon e Claro, com preferência salva.
- ⌨️ **Atalhos de teclado**: `Espaço` para play/pause, `←` e `→` para faixa anterior/próxima.
- 🖥️ **Modo de terminal** com relatório completo e saída em JSON.
- 📦 **Empacotamento com PyInstaller** para gerar um executável único no Linux ou Windows.
- 🔒 **Privacidade**: os arquivos de áudio e o histórico ficam somente na sua máquina. Apenas a capa JPEG é enviada para a internet, e somente para aparecer no Discord.

---

## 🚀 Instalação

### Requisitos

- Python **3.10+**
- Linux ou Windows
- No Linux, o Tkinter precisa estar instalado:

```bash
sudo apt install python3-tk
```

### Passo a passo

```bash
git clone https://github.com/SavioDesenvolver/pedrada-player.git
cd pedrada-player

python3 -m venv .venv
source .venv/bin/activate        # Windows: .venv\Scripts\activate

pip install --upgrade pip
pip install -r requirements.txt

python play.py
```

Na primeira execução, clique em **Selecionar pasta** e escolha a pasta com seus arquivos de áudio.

> Também é possível abrir uma pasta direto pela linha de comando:
>
> ```bash
> python play.py "/caminho/para/suas/musicas"
> ```

### Gerar executável com PyInstaller

O projeto inclui uma receita pronta (`pedrada-player.spec`) e scripts de build.

**Linux:**

```bash
./build.sh
# saída: dist/PedradaPlayer
```

**Windows:**

```bat
build.bat
REM saída: dist\PedradaPlayer.exe
```

Ou manualmente, em qualquer sistema:

```bash
pip install -r requirements-build.txt
pyinstaller --noconfirm --clean pedrada-player.spec
```

O executável é gerado em `dist/`. Ele já inclui Python, CustomTkinter, pygame, mutagen, Pillow e pypresence; não é necessário ter Python instalado na máquina de destino.

> O executável é uma aplicação gráfica. O modo `--status` no terminal é pensado para uso a partir do código-fonte; no Windows empacotado não há console.

### Testes

```bash
python -m unittest discover -s tests -v
```

Os testes cobrem a leitura recursiva de pastas, a normalização da busca, a migração do banco de estatísticas, as agregações por álbum e gênero e o mapeamento de cores dos temas.

---

## 🎮 Como usar

1. Abra o player com `python play.py`.
2. Selecione a pasta da sua biblioteca. Subpastas são lidas automaticamente.
3. Escolha uma faixa na lista ou use os controles na parte inferior.
4. Use a busca e o filtro acima da playlist para encontrar músicas.
5. Clique em **Status** para abrir o painel de estatísticas.

### Controles

| Ação | Como fazer |
| --- | --- |
| Play / Pause | `Espaço` ou botão central |
| Faixa anterior | `←` ou botão ⏮ |
| Próxima faixa | `→` ou botão ⏭ |
| Avançar / voltar | Arraste a barra de progresso |
| Volume | Slider inferior |
| Buscar | Campo de busca acima da playlist |
| Filtrar | Menu **Tudo / Título / Artista / Álbum** |
| Aleatório | Botão `⇄` (destacado quando ativo) |
| Repetição | Botão `↻`: desligada → tudo → uma faixa (`↻¹`) |
| Tema | Menu no canto superior direito |
| Estatísticas | Botão **Status** |

### Busca e filtros

A busca ignora maiúsculas/minúsculas e acentos. Com o filtro em **Tudo**, ela procura em título, artista, álbum, gênero e nome do arquivo. Os filtros **Título**, **Artista** e **Álbum** restringem a busca a um campo específico. O botão **✕** limpa tudo.

### Aleatório e repetição

- **Aleatório** (`⇄`): escolhe a próxima faixa aleatoriamente, sem repetir a atual. O botão **⏮** volta pelo histórico de reprodução.
- **Repetição** (`↻`): alterna entre **desligada**, **repetir tudo** e **repetir uma faixa** (`↻¹`). Com a repetição desligada, a playlist para ao chegar na última faixa.
- As duas preferências ficam salvas para a próxima execução.

### Temas

O menu de temas no topo oferece quatro paletas:

| Tema | Estilo |
| --- | --- |
| **Pedra** | Escuro com verde (padrão) |
| **Meia-noite** | Escuro com azul |
| **Neon** | Escuro com roxo |
| **Claro** | Claro com verde |

O tema escolhido é salvo em `~/.config/pedrada-player/config.json` (Linux) ou `%APPDATA%\pedrada-player\config.json` (Windows). A troca é aplicada na hora, sem fechar nem reconstruir a janela, e a cor de destaque continua sendo extraída da capa de cada música.

---

## 📊 Estatísticas

O player registra automaticamente cada reprodução em um banco SQLite local.

O painel **Status** mostra:

- tempo total ouvido, reproduções e faixas diferentes;
- músicas mais ouvidas, com número de reproduções e tempo;
- artistas mais ouvidos;
- álbuns mais ouvidos;
- gêneros mais ouvidos;
- gráfico de horários do dia, com o horário de pico;
- gráfico de dias da semana;
- gráfico dos últimos dias;
- histórico recente.

O tempo é contado apenas enquanto o áudio realmente avança. Pausas, saltos na barra e tempo com o player fechado não entram na conta.

> Álbuns e gêneros vêm das tags dos arquivos (`TALB`/`©alb` e `TCON`/`©gen`). Faixas sem essas tags aparecem apenas nas demais estatísticas.

### Pelo terminal

```bash
# Todo o histórico
python play.py --status

# Últimos 30 dias
python play.py --status --days 30

# Saída em JSON (útil para scripts e dashboards)
python play.py --status --json
```

Exemplo de saída:

```text
PEDRADA PLAYER · STATUS — últimos 30 dias
──────────────────────────────────────────────────────────
Tempo ouvido .......    22 h 12 min
Músicas iniciadas ..            466
Faixas diferentes ..              6
Dias com audição ...             30

MÚSICAS MAIS OUVIDAS
 1. Cidade Neon — Luna Prado
    152× · 6 h 19 min  ██████████████████
 2. Meia-Noite — Kaique Lima
    87× · 5 h 14 min   ███████████████···
...
```

### Onde os dados ficam

| Sistema | Caminho padrão |
| --- | --- |
| Linux (estatísticas) | `~/.local/share/pedrada-player/stats.db` |
| Windows (estatísticas) | `%LOCALAPPDATA%\pedrada-player\stats.db` |
| Linux (preferências) | `~/.config/pedrada-player/config.json` |
| Windows (preferências) | `%APPDATA%\pedrada-player\config.json` |

Para usar outro local, defina:

```bash
export PEDRADA_STATS_DB="/caminho/para/stats.db"
```

> O histórico começa na primeira execução desta versão. Versões anteriores do player não registravam audições. Apagar o arquivo `stats.db` zera todo o histórico.

---

## 🟣 Discord Rich Presence

O Rich Presence usa o Client ID público incluído no código. Ao tocar uma música, o Discord mostra:

- título e artista;
- álbum;
- capa da faixa;
- tempo decorrido/total;
- botão opcional para abrir o link de origem.

### Capas no Discord

O Discord só aceita imagens por URL pública. Por isso, o player exporta a capa em JPEG e a envia para o **Litterbox** (arquivos temporários de 72h).

Se preferir não depender do Litterbox, coloque as capas em um host seu e defina:

```bash
export PEDRADA_COVER_BASE_URL="https://seu-host.com/capas"
```

O player espera que os arquivos estejam nomeados com o hash usado em `~/.cache/pedrada-player/discord-covers`.

### Client ID próprio

Se quiser usar seu próprio aplicativo do Discord, altere no topo do `play.py`:

```python
DISCORD_CLIENT_ID = "seu_client_id_aqui"
```

---

## ⚙️ Variáveis de ambiente

| Variável | Padrão | Descrição |
| --- | --- | --- |
| `PEDRADA_STATS_DB` | `~/.local/share/pedrada-player/stats.db` | Caminho do banco de estatísticas |
| `PEDRADA_COVER_BASE_URL` | vazio | URL pública própria para as capas do Discord |
| `PEDRADA_DISCORD_ACTIVITY_NAME` | `Música` | Nome exibido na atividade do Discord |

---

## 🧱 Estrutura do projeto

```text
pedrada-player/
├── play.py                    # aplicação completa (UI, player, RPC e estatísticas)
├── requirements.txt           # dependências de execução
├── requirements-build.txt     # dependências de empacotamento
├── pedrada-player.spec        # receita do PyInstaller
├── build.sh                   # build no Linux
├── build.bat                  # build no Windows
├── tests/
│   └── test_core.py           # testes sem interface
├── README.md
├── LICENSE
└── docs/
    ├── banner.png
    ├── screenshot-player.png
    ├── screenshot-status.png
    └── screenshot-insights.png
```

O projeto foi mantido em um único arquivo para ser fácil de executar, estudar e adaptar. Internamente ele é dividido em:

- **`PedradaPlayer`** — interface, busca/filtro, playlist, aleatório/repetição e controle de reprodução;
- **`ListeningStats`** — persistência e agregação das estatísticas em SQLite (com migração automática do banco);
- **`StatsWindow`** — painel visual de status, incluindo álbuns e gêneros;
- **`DiscordRPC`** — thread de conexão e atualização do Rich Presence;
- **`CoverUploader`** — upload assíncrono das capas para URL pública.

---

## 🗺️ Roadmap

- [x] Player local com capas e metadados
- [x] Discord Rich Presence
- [x] Estatísticas de audição em SQLite
- [x] Relatório de status no terminal e em JSON
- [x] Busca e filtro na playlist
- [x] Modo aleatório e repetição
- [x] Estatísticas por álbum e por gênero
- [x] Empacotamento com PyInstaller
- [x] Temas de interface

### Próximos passos

- [ ] Estatísticas por ano e por década
- [ ] Exportar histórico em CSV
- [ ] Suporte a múltiplas pastas na mesma biblioteca
- [ ] Integração contínua para gerar builds de Linux e Windows

---

## 🤝 Contribuindo

Sugestões, correções e melhorias são bem-vindas.

1. Faça um fork do projeto.
2. Crie uma branch: `git checkout -b feature/minha-feature`.
3. Commit suas mudanças: `git commit -m "feat: minha feature"`.
4. Envie a branch: `git push origin feature/minha-feature`.
5. Abra um Pull Request.

Para bugs, abra uma [issue](https://github.com/SavioDesenvolver/pedrada-player/issues) com o máximo de contexto possível.

---

## 📄 Licença

Distribuído sob a licença MIT. Veja [LICENSE](LICENSE) para mais informações.

---

<p align="center">
  Feito com ♥ por <a href="https://github.com/SavioDesenvolver">SavioDesenvolver</a>
</p>

<p align="center">
  Se este projeto te ajudou ou você curtiu a ideia, deixe uma ⭐ no repositório.
</p>
