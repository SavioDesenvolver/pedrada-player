# Pedrada Player em Rust

Esta pasta é o ponto de partida da migração do Pedrada Player de Python para
Rust. O app Python continua funcionando normalmente na raiz do repositório; a
ideia é portar o projeto em partes, mantendo os dois lados utilizáveis até a
paridade.

## Status

- [x] Esqueleto do workspace
- [x] Modelo de faixa (`Track`)
- [x] Normalização de busca (`normalize_text`)
- [x] Leitura de nomes sem tags (`parse_filename`)
- [x] Varredura recursiva de pastas
- [x] Leitura de metadados e capas
- [x] Busca e filtro da playlist
- [x] Configurações (`config.json` compatível)
- [x] Reprodução de áudio (`rodio`)
- [x] Fila, aleatório, repetição e histórico
- [x] Estatísticas em SQLite
- [x] Interface gráfica (`eframe`/`egui`)
- [x] Discord Rich Presence e capas
- [x] Empacotamento (`build.sh` / `build.bat`)

## Estrutura

```text
rust/
├── Cargo.toml                 # workspace
└── crates/
    ├── pedrada-core/          # domínio, sem dependência de UI
    │   └── src/
    │       ├── config.rs      # preferências e caminhos do app
    │       ├── cover.rs       # detecção de imagem e capa lateral
    │       ├── player.rs      # fila + motor de áudio
    │       ├── playlist.rs    # busca e filtro
    │       ├── scan.rs        # varredura e metadados
    │       ├── stats.rs       # histórico em SQLite
    │       ├── text.rs        # normalização, parser e formatação
    │       └── track.rs       # modelo de faixa
    └── pedrada-app/           # binário/interface
        └── src/
            ├── discord.rs     # Rich Presence e upload de capas
            ├── gui.rs         # janela principal e painel Status (egui)
            └── main.rs        # CLI e ponto de entrada
```

A separação existe para que a lógica de biblioteca (faixas, busca, banco,
metadados) seja testável sem abrir janela e possa ser reaproveitada por
qualquer escolha de interface. A fila de reprodução também é testável sem
placa de som: `Playback` decide a próxima faixa e `AudioEngine` só cuida do
`rodio`. A GUI fica isolada em `pedrada-app`, então a CLI continua funcionando
sem alterações.

## Como rodar

Pré-requisito: instalar o Rust com [rustup](https://rustup.rs/). No Linux, o
`rodio` usa ALSA, então também é preciso ter as bibliotecas de desenvolvimento
(`libasound2-dev` no Debian/Ubuntu).

```bash
cd rust
cargo run -p pedrada-app -- --version
cargo run -p pedrada-app -- --gui
cargo run -p pedrada-app -- --gui "caminho/da/pasta"
cargo run -p pedrada-app -- "caminho/da/pasta"
cargo run -p pedrada-app -- "caminho/da/pasta" --search "hungria"
cargo run -p pedrada-app -- "caminho/da/pasta" --play
cargo test
```

Opções principais:

```text
--gui              abre a interface gráfica (padrão quando não há pasta)
--search <texto>   busca por título, artista, álbum, gênero ou nome do arquivo
--field <campo>    Tudo, Título, Artista ou Álbum
--play             toca as faixas encontradas
--volume <0-100>   volume inicial (padrão: 80)
--shuffle          começa no modo aleatório
--repeat <modo>    off, all ou one (padrão: off)
--record <banco>   grava o histórico de audição durante o --play
--stats <banco>    mostra as estatísticas de audição
--days <n>         filtra as estatísticas pelos últimos N dias
--json             imprime faixas ou estatísticas em JSON
--no-recursive     lê apenas a pasta informada
```

Na GUI, `Espaço` toca/pausa e as setas `←`/`→` trocam de faixa.

Para testes automatizados de interface, `PEDRADA_GUI_STATUS=1` abre direto no
painel Status e `PEDRADA_GUI_STATUS_SCROLL=<pixels>` abre o painel já rolado.

Exemplo de histórico:

```bash
cargo run -p pedrada-app -- "~/Music/Atmosfera" --play --record /tmp/pedrada.db
cargo run -p pedrada-app -- --stats /tmp/pedrada.db --days 7
```

## Empacotamento

O build de release usa `opt-level = 3`, LTO fino e binário sem símbolos. No
Linux:

```bash
./build.sh
./dist/pedrada-player --version
```

No Windows (Prompt de Comando):

```bat
build.bat
dist\PedradaPlayer.exe --version
```

O resultado é um executável único: não é preciso Python nem instalar as
bibliotecas de áudio/imagem separadamente. A pasta `dist/` já é ignorada pelo
`.gitignore`. O `build.sh` foi validado no Linux; o `build.bat` está pronto para
o mesmo fluxo no Windows.

## Mapa da migração

| Hoje (Python)              | Destino em Rust                          |
| -------------------------- | ---------------------------------------- |
| `play.py` / CustomTkinter  | `eframe`/`egui` (implementado)           |
| `mutagen`                  | `lofty`                                  |
| `pygame.mixer`             | `rodio` + `symphonia`                    |
| `sqlite3`                  | `rusqlite`                               |
| `Pillow`                   | `image`                                  |
| `requests`                 | `reqwest`                               |
| `pypresence`               | IPC do Discord (implementado)            |
| `json` / `Path`            | `serde` + `serde_json` + `directories`  |
| PyInstaller                | `cargo build --release` + empacotador   |

## O que já está equivalente

- Leitura de MP3, M4A, WAV, OGG e FLAC via `lofty`/`symphonia`.
- Fallback de título/artista pelo nome do arquivo.
- Capa embutida com fallback para `cover.jpg`, `folder.jpg` e `cover.png`.
- Busca sem acentos e filtro por campo.
- Fila sequencial, aleatória, repetição `off`/`all`/`one` e histórico de
  "anterior" no aleatório.
- Volume, pausa/retomada, busca de posição e detecção de fim de faixa.
- Banco SQLite no mesmo esquema do Python, incluindo migração da coluna
  `genre` em bancos antigos.
- Caminhos de configuração e dados iguais aos do Python
  (`~/.config/pedrada-player` e `~/.local/share/pedrada-player`).
- GUI em `eframe`/`egui` com a mesma janela 520x820 do Python: cabeçalho,
  busca e filtro, capa, progresso, volume, controles e playlist.
- Painel Status em janela própria 820x860, com período de 7/30 dias ou tudo,
  cards, rankings, gráficos (horas, dias da semana e diário) e histórico.
- Cores, fontes (Noto Sans com DejaVu Sans de apoio), espaçamentos e acento
  derivado da capa iguais aos do app Python.
- Discord Rich Presence: atividade "Ouvindo" com título, artista, álbum,
  tempo decorrido/restante, capa e botão "Abrir música" quando a tag tem link.
- Capas do Discord exportadas em JPEG 512×512 para
  `~/.cache/pedrada-player/discord-covers`, com upload em segundo plano para o
  Litterbox (72h) ou uso de `PEDRADA_COVER_BASE_URL` para um host próprio.
- Atalhos: `Espaço` toca/pausa, `←` volta e `→` avança.

Variáveis de ambiente aceitas pelo RPC:

```text
PEDRADA_DISCORD_ACTIVITY_NAME  nome da atividade (padrão: "Música")
PEDRADA_COVER_BASE_URL         URL HTTPS própria que serve a pasta de capas
```

## Limitações conhecidas

- O `rodio` 0.23 não decodifica Opus; os arquivos `.opus` aparecem na lista,
  mas falham ao tocar. O player Python também depende do suporte do SDL_mixer.
- O RPC fala o socket Unix do Discord (`discord-ipc-*`), como o `pypresence`
  no Linux/macOS. No Windows o named pipe ainda não foi portado, então o
  indicador mostra "Abra o Discord".
- O seletor de pasta usa o diálogo nativo via `rfd`; em ambientes sem portal
  XDG ele pode abrir um seletor alternativo.

## Fases sugeridas

1. **Núcleo**: modelo de faixa, varredura de pastas, busca, parser de nomes.
2. **Biblioteca**: metadados, capas embutidas e capas locais.
3. **Áudio**: tocar, pausar, buscar posição, volume, fila e modos aleatório/repetição.
4. **Persistência**: estatísticas e configurações com o mesmo formato/banco atual.
5. **Interface**: GUI em `eframe`/`egui` com o mesmo layout do Python.
6. **Integrações**: Discord Rich Presence e capas (implementado).
7. **Empacotamento**: binário único para Linux e Windows (implementado).

## Decisões em aberto

- **Opus**: decidir entre aceitar a limitação do `rodio` ou adicionar um
  decodificador separado.
- **Windows**: implementar o RPC pelo named pipe do Discord para a paridade
  completa no empacotamento.
- **Paridade**: o Python só deve ser aposentado quando o empacotamento estiver
  equivalente.

## Princípios

- Não quebrar o app Python durante a migração.
- Portar primeiro o que tem testes e regras claras.
- Manter o banco e os arquivos de configuração compatíveis.
- Fazer commits pequenos e por funcionalidade.
