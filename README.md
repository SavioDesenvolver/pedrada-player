<p align="center">
  <img src="docs/banner.png" alt="Pedrada Player" width="100%">
</p>

<p align="center">
  <img alt="Rust" src="https://img.shields.io/badge/Rust-1.85%2B-CE422B?style=flat-square&logo=rust&logoColor=white">
  <img alt="eframe/egui" src="https://img.shields.io/badge/UI-eframe%20%2B%20egui-1DB954?style=flat-square">
  <img alt="rodio" src="https://img.shields.io/badge/audio-rodio%20%2B%20rubato-1DB954?style=flat-square">
  <img alt="SQLite" src="https://img.shields.io/badge/stats-SQLite-003B57?style=flat-square&logo=sqlite&logoColor=white">
  <img alt="Discord Rich Presence" src="https://img.shields.io/badge/Rich%20Presence-Discord-5865F2?style=flat-square&logo=discord&logoColor=white">
  <img alt="License MIT" src="https://img.shields.io/badge/license-MIT-1DB954?style=flat-square">
  <img alt="Status" src="https://img.shields.io/badge/status-ativo-1DB954?style=flat-square">
</p>

<p align="center">
  <strong>Player de música local para desktop com visual moderno, Discord Rich Presence, estatísticas de audição e atualização automática.</strong>
</p>

<p align="center">
  <a href="#-preview">Preview</a> ·
  <a href="#-funcionalidades">Funcionalidades</a> ·
  <a href="#-instalação">Instalação</a> ·
  <a href="#-como-usar">Como usar</a> ·
  <a href="#-atualização-automática">Atualização</a> ·
  <a href="#-estatísticas">Estatísticas</a> ·
  <a href="#-discord-rich-presence">Discord</a>
</p>

---

> **Rust é o app principal.** Todo o player, a interface, o áudio, as estatísticas e a
> atualização automática estão em Rust (`crates/`). A versão Python original foi
> preservada em `python/` apenas como base de referência e não é necessária para
> compilar ou executar o player.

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

- 🦀 **100% Rust**: um único binário leve, sem runtime Python.
- 🎧 **Reprodução local** de MP3, M4A, WAV, OGG e FLAC.
- ▶️ **Fila independente da janela**: a troca automática de faixa roda em uma
  thread própria, então o player continua avançando mesmo com a janela
  minimizada, coberta por outro programa ou fora de foco.
- 🎚️ **Áudio na taxa nativa da faixa**: o dispositivo é aberto em 44,1 kHz, 48 kHz
  etc. quando possível, sem resample (caminho transparente como o `ffplay`). Quando
  a saída não aceita a taxa, a conversão usa um filtro **sinc polifásico**
  (`rubato`), preservando os agudos — o conversor embutido do `rodio` interpola
  linearmente e perde qualidade.
- 📂 **Varredura recursiva** de pastas, agrupando a biblioteca por diretório. A
  leitura acontece em segundo plano, sem travar a janela em bibliotecas grandes.
- 🎨 **Interface moderna** em `eframe`/`egui`, com capa em destaque e cor de acento
  extraída da própria arte.
- 💿 **Metadados e capas** embutidas (ID3, Vorbis, MP4) via `lofty`, com capas
  locais (`cover.jpg`, `folder.jpg`, `cover.png`).
- 🔎 **Busca e filtro** por título, artista ou álbum, sem diferenciar acentos e
  maiúsculas.
- 🔀 **Aleatório de verdade e repetição** (desligada, tudo ou uma faixa); o sorteio
  avança o gerador a cada faixa e passa por toda a biblioteca.
- 🟣 **Discord Rich Presence** com título, artista, álbum, capa, tempo e botão de
  origem; a capa da próxima faixa é enviada com antecedência.
- ☁️ **Capas no Discord** via Litterbox (72h) ou host público próprio, com
  renovação automática antes de a URL expirar e limpeza do cache local.
- 📊 **Estatísticas em SQLite**: tempo ouvido, músicas, artistas, álbuns, gêneros,
  horários, dias da semana, histórico e filtros de 7/30 dias ou tudo. O banco
  suporta mais de uma instância do player aberta ao mesmo tempo.
- 🖥️ **Modo de terminal** com relatório completo e saída em JSON; o `--play`
  encerra com `Ctrl+C` salvando a sessão de audição.
- 🔄 **Atualização automática**: verifica as releases do GitHub ao abrir e
  periodicamente, mostra o progresso do download, confere o SHA-256 e se atualiza —
  no Linux e no Windows.
- 🔒 **Privacidade**: áudio e histórico ficam só na sua máquina; apenas a capa JPEG
  vai para a internet, e somente para aparecer no Discord.

---

## 🚀 Instalação

### Requisitos

- **Rust stable 1.85+** (edition 2021; testado com 1.100)
- **Linux**: dependências de sistema para janela e áudio:

```bash
sudo apt install build-essential pkg-config libasound2-dev \
  libxkbcommon-dev libwayland-dev libgl1-mesa-dev libegl1-mesa-dev \
  libxi-dev libxcursor-dev libxrandr-dev
```

> Os binários prontos são compilados em Ubuntu 22.04 e exigem **glibc 2.35+**
> (Debian 12+, Ubuntu 22.04+ e derivados).

- **Windows**: apenas o toolchain Rust (`x86_64-pc-windows-msvc`). Nenhuma
  dependência extra.

### Compilar e executar

```bash
git clone https://github.com/SavioDesenvolver/pedrada-player.git
cd pedrada-player

# desenvolvimento
cargo run --release -p pedrada-app

# ou gere o binário final
./build.sh          # Linux  -> dist/pedrada-player-linux-x86_64
build.bat           # Windows -> dist\pedrada-player-windows-x86_64.exe
```

Os scripts de build também geram o arquivo `.sha256` usado pelo atualizador.

### Instalação do binário

Copie o executável para onde preferir. O app é portátil: configuração, banco e
capas ficam nas pastas do usuário (veja [Onde os dados ficam](#onde-os-dados-ficam)).
Se existir uma pasta `pedrada_downloads` ao lado do executável, ela é aberta
automaticamente ao iniciar.

---

## 🎮 Como usar

```bash
# abre a interface gráfica (pasta pedrada_downloads ao lado do executável, se houver)
pedrada-app

# abre a interface já em uma pasta
pedrada-app "/caminho/para/suas/musicas"

# lista as faixas no terminal
pedrada-app "/caminho/para/suas/musicas"

# toca direto no terminal, gravando estatísticas
pedrada-app "/caminho/para/suas/musicas" --play --record ~/.local/share/pedrada-player/stats.db

# busca sem acentos em um campo específico
pedrada-app "/caminho/para/suas/musicas" --search "cidade" --field Título

# saída em JSON
pedrada-app "/caminho/para/suas/musicas" --json
```

### Opções

| Opção | Descrição |
| --- | --- |
| `--gui` | abre a interface gráfica |
| `--play` | toca as faixas encontradas |
| `--volume <0-100>` | volume inicial (padrão: 80) |
| `--shuffle` | começa no modo aleatório |
| `--repeat <off\|all\|one>` | modo de repetição |
| `--record <banco>` | grava o histórico durante o `--play` |
| `--search <texto>` | busca por título, artista ou álbum |
| `--field <campo>` | Tudo, Título, Artista ou Álbum |
| `--json` | imprime em JSON |
| `--no-recursive` | lê apenas a pasta informada |
| `--stats <banco>` | mostra as estatísticas do banco informado |
| `--status` | usa o banco padrão de estatísticas |
| `--days <n>` | filtra as estatísticas pelos últimos N dias |
| `--check-update` | verifica se há versão nova no GitHub |
| `--update` | baixa e instala a versão mais recente |
| `--version` / `--help` | versão e ajuda |

### Controles na interface

- `Espaço` — tocar/pausar
- `←` / `→` — faixa anterior/próxima
- Clique na capa ou na playlist para trocar de faixa

### Temas

Pedra, Meia-noite, Neon e Claro, com preferência salva em
`~/.config/pedrada-player/config.json` (Linux) ou
`%APPDATA%\pedrada-player\config.json` (Windows).

---

## 🔄 Atualização automática

O app consulta `releases/latest` no repositório
[`SavioDesenvolver/pedrada-player`](https://github.com/SavioDesenvolver/pedrada-player)
e compara a versão publicada com a compilada:

1. **Ao abrir a interface**, a verificação acontece em segundo plano e, em sessões
   longas, é repetida a cada 6 horas. Se houver versão nova, aparece uma janela com
   as notas, o progresso do download e os botões **Atualizar agora**, **Ignorar
   esta versão** e **Depois**.
2. **Ignorar esta versão** grava a escolha em `config.json`; o aviso automático não
   volta para aquela tag (a verificação manual continua mostrando).
3. No painel **Status**, o botão **⟳ Verificar atualização** força uma nova
   consulta e mostra o resultado.
4. Pelo terminal: `pedrada-app --check-update` ou `pedrada-app --update`.

O download escolhe o binário da plataforma (`pedrada-player-linux-x86_64` ou
`pedrada-player-windows-x86_64.exe`), confere o arquivo `.sha256` publicado na
release e só então troca o executável:

- **Linux**: a troca é imediata e o app reinicia na versão nova.
- **Windows**: como o `.exe` em uso fica travado, um script aguarda o processo
  sair, substitui o arquivo e abre o app de novo.

Se não houver release publicada, a verificação é silenciosa e o app continua
funcionando normalmente (sem depender de internet).

### Publicar uma atualização

1. Atualize a versão em `Cargo.toml` (`[workspace.package] version`).
2. Crie e envie uma tag: `git tag v2.2.0 && git push origin v2.2.0`.
3. O workflow `.github/workflows/release.yml` compila Linux e Windows, gera os
   `.sha256` e publica os dois binários na release.
4. Se precisar repetir a publicação (ou disparar sem uma nova tag):
   `gh workflow run Release -f tag=v2.2.0`.

Para testar o atualizador sem publicar nada, aponte a API para um servidor local:

```bash
PEDRADA_UPDATE_API="http://127.0.0.1:8000/release.json" \
PEDRADA_UPDATE_TARGET="/tmp/pedrada-teste" \
PEDRADA_UPDATE_NO_RESTART=1 \
pedrada-app --update
```

---

## 📊 Estatísticas

O player registra automaticamente cada reprodução em SQLite. O painel **Status**
mostra tempo total, reproduções, faixas diferentes, rankings de músicas, artistas,
álbuns e gêneros, gráficos de horários/dias e o histórico recente. O tempo só conta
enquanto o áudio avança de verdade.

### Pelo terminal

```bash
# todo o histórico
pedrada-app --status

# últimos 30 dias
pedrada-app --status --days 30

# banco específico
pedrada-app --stats "/caminho/stats.db"

# JSON para scripts e dashboards
pedrada-app --status --json
```

### Onde os dados ficam

| Sistema | Estatísticas | Preferências |
| --- | --- | --- |
| Linux | `~/.local/share/pedrada-player/stats.db` | `~/.config/pedrada-player/config.json` |
| Windows | `%LOCALAPPDATA%\pedrada-player\stats.db` | `%APPDATA%\pedrada-player\config.json` |

Bancos da versão 2.0 ganham automaticamente a coluna `genre`; o esquema é
compatível com o player Python.

---

## 🟣 Discord Rich Presence

Ao tocar uma música, o Discord mostra título, artista, álbum, capa, tempo
decorrido/total e, quando a tag tiver link, um botão para abrir a origem. O
protocolo IPC é falado diretamente (socket Unix no Linux/macOS, named pipe no
Windows), sem dependência de RPC externa.

As capas são exportadas em JPEG 512×512 para
`~/.cache/pedrada-player/discord-covers` e enviadas ao **Litterbox** (72h). A URL
pública é renovada automaticamente pouco antes de expirar, e arquivos de capa sem
uso há mais de 30 dias são removidos. Para usar um host próprio:

```bash
export PEDRADA_COVER_BASE_URL="https://seu-host.com/capas"
```

O Client ID público está em `crates/pedrada-app/src/discord.rs`
(`CLIENT_ID`), caso queira usar seu próprio aplicativo do Discord.

---

## ⚙️ Variáveis de ambiente

| Variável | Padrão | Descrição |
| --- | --- | --- |
| `PEDRADA_STATS_DB` | caminho padrão do sistema | banco de estatísticas |
| `PEDRADA_COVER_BASE_URL` | vazio | URL pública própria para capas do Discord |
| `PEDRADA_DISCORD_ACTIVITY_NAME` | `Música` | nome da atividade no Discord |
| `PEDRADA_DISABLE_UPDATE_CHECK` | — | desliga a verificação automática da GUI |
| `PEDRADA_UPDATE_API` | API do GitHub | URL da release (testes/host próprio) |
| `PEDRADA_UPDATE_TARGET` | executável atual | arquivo substituído pelo `--update` |
| `PEDRADA_UPDATE_NO_RESTART` | — | não reinicia após atualizar |

---

## 🧱 Estrutura do projeto

```text
pedrada-player/
├── Cargo.toml                  # workspace Rust
├── build.sh / build.bat        # binários de release + sha256
├── crates/
│   ├── pedrada-core/           # domínio, sem UI
│   │   └── src/
│   │       ├── config.rs       # preferências e caminhos
│   │       ├── cover.rs        # detecção de capa
│   │       ├── player.rs       # fila + motor de áudio
│   │       ├── playlist.rs     # busca e filtro
│   │       ├── resample.rs     # resample sinc de alta qualidade
│   │       ├── scan.rs         # varredura e metadados
│   │       ├── stats.rs        # histórico SQLite
│   │       ├── text.rs         # normalização e formatação
│   │       └── track.rs        # modelo de faixa
│   └── pedrada-app/            # binário e interface
│       ├── src/
│       │   ├── discord.rs      # Rich Presence e upload de capas
│       │   ├── gui.rs          # janela principal e painel Status
│       │   ├── main.rs         # CLI e ponto de entrada
│       │   └── updater.rs      # atualização via GitHub Releases
│       └── tests/
│           └── acceptance.rs   # 13 testes de aceitação do binário
├── python/                     # versão Python original (referência)
├── android/                    # app Android (Kotlin + Compose + Media3)
│   └── app/src/main/
│       ├── java/com/pedrada/player/
│       │   ├── data/           # Room + leitura do MediaStore
│       │   ├── playback/       # MediaSessionService (segundo plano)
│       │   └── ui/             # telas em Jetpack Compose
│       └── res/                # tema, ícone e notificação
├── docs/                       # capturas de tela
└── .github/workflows/          # CI e publicação de releases
```

O núcleo (`pedrada-core`) não conhece interface: fila, áudio, leitura de
metadados, SQLite e formatação são testáveis isoladamente. O app (`pedrada-app`)
cuida da GUI, do Discord, da CLI e do atualizador.

---

## 🧪 Testes

```bash
# todos os testes do workspace
cargo test --workspace

# somente a bateria de aceitação (13 testes do binário real)
cargo test -p pedrada-app --test acceptance

# formatação e lints
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
```

A bateria cobre varredura recursiva, busca sem acentos, JSON, estatísticas totais
e por período, migração de bancos antigos, concorrência de instâncias no SQLite,
avanço do modo aleatório, cache/TTL das capas do Discord, verificação de versão,
progresso de download, checksum, instalação do binário e rejeição de arquivo
corrompido. O teste de atualização sobe um servidor HTTP local e não acessa a
internet.

---

## 📱 Android

O app Android fica em `android/` e usa **Kotlin + Jetpack Compose + Media3**:

- 📚 **Biblioteca persistida**: as faixas são lidas do MediaStore e guardadas em
  um banco Room. Ao abrir o app, músicas e álbuns já estão lá — não é preciso
  adicionar pasta toda vez. Arquivos novos entram ao atualizar (⟳) ou voltar ao app.
- 📂 **Pasta própria**: se o sistema não indexar seus áudios, toque no ícone de
  pasta (ou em “Escolher pasta de músicas”) e autorize a pasta onde eles estão.
  A escolha fica salva e é lida junto com o MediaStore.
- 🔔 **Atualização pelo app**: ao abrir, o app consulta a última release no GitHub
  e, se houver versão nova, pergunta se pode baixar e instalar. Com o app fechado,
  a verificação continua a cada hora e avisa por notificação, com as opções
  **Atualizar agora** e **Mais tarde**. Sem internet, a verificação falha em
  silêncio e o app abre normalmente.
- 🖼️ **Capas de álbum**: lidas da arte embutida no arquivo ou do thumbnail oficial
  do MediaStore, funcionando também em Android recente, onde a URI antiga de
  capa deixou de ser acessível ao app.
- 🎧 **Reprodução em segundo plano**: o `MediaSessionService` com ExoPlayer
  continua tocando com a tela bloqueada ou o app minimizado, com controles na
  notificação, na tela de bloqueio e em fones Bluetooth.
- 🔎 **Busca** por música, artista ou álbum, **álbuns com capa** e fila por álbum.
- 🎨 **Mesma paleta do desktop**, com capa grande no player completo.
- 🚫 Sem Discord Rich Presence no mobile.

### Instalar

Baixe `pedrada-player-android.apk` na
[última release](https://github.com/SavioDesenvolver/pedrada-player/releases/latest),
autorize a instalação de fontes desconhecidas quando o Android pedir e conceda o
acesso aos áudios na primeira abertura.

Requisitos: Android 8.0 (API 26) ou superior.

### Compilar

```bash
cd android

# JDK 17+ e Android SDK 35 (ANDROID_HOME ou android/local.properties)
echo "sdk.dir=$HOME/Android/Sdk" > local.properties

./gradlew assembleDebug    # APK de teste
./gradlew assembleRelease  # APK de release
```

O APK fica em `android/app/build/outputs/apk/`.

Para assinar a release, crie `android/keystore.properties` (fora do git):

```properties
storeFile=pedrada-release.jks
storePassword=...
keyAlias=pedrada
keyPassword=...
```

Sem esse arquivo, o `assembleRelease` gera um APK não assinado. O keystore usado
nas versões publicadas deve ser guardado — o Android exige a mesma assinatura
para instalar atualizações por cima do app.

---

## 🐍 Versão Python (referência)

A implementação original continua em `python/`, preservada para consulta e
comparação:

```bash
cd python
python3 -m pip install -r requirements.txt
python3 play.py
```

Ela não é mais o foco do projeto e não é necessária para compilar o player Rust.

---

## 🗺️ Roadmap

- [x] Player local com capas e metadados
- [x] Discord Rich Presence
- [x] Estatísticas de audição em SQLite
- [x] Relatório de status no terminal e em JSON
- [x] Busca e filtro na playlist
- [x] Modo aleatório e repetição
- [x] Estatísticas por álbum e por gênero
- [x] Migração completa para Rust
- [x] Áudio na taxa nativa com resample sinc
- [x] Atualização automática Linux/Windows
- [x] Integração contínua e releases automatizadas
- [ ] Estatísticas por ano e por década
- [ ] Exportar histórico em CSV
- [ ] Suporte a múltiplas pastas na mesma biblioteca

---

## 🤝 Contribuindo

1. Faça um fork do projeto.
2. Crie uma branch: `git checkout -b feature/minha-feature`.
3. Rode `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings` e
   `cargo test --workspace`.
4. Abra um pull request descrevendo a mudança.

---

## 📄 Licença

MIT — veja [LICENSE](LICENSE).
