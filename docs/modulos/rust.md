# Cliente em Rust (`rust/`)

A reescrita segue as etapas de [`docs/plano-rust.md`](../plano-rust.md), no branch `rust`. O cliente em C++ continua sendo a referência de comportamento até a etapa 23. Hoje existem a base, o protocolo (`qwcore::proto`), a leitura dos mapas e o movimento (`qwcore::world`), os arquivos do jogo (`qwcore::fs`), a rede (`qwcore::net`), a sessão com o servidor, a cena, as configurações e os comandos (`qwcore::client`), as gravações (`qwcore::demo`), o desenho em Vulkan (`qwrender`), o som (`qwsound`) e a janela, com menus, console e HUD (`qwnext`). O programa entra num servidor e joga ou assiste, abre e grava demos, assiste a QTV e abre partidas neste computador, com bots. Ainda não há CSQC nem os efeitos de partículas do QWNext.

## Arquivos

| Caminho | O que é |
|---|---|
| `rust/Cargo.toml` | Workspace: versão, edição, lints e perfis, herdados por todos os crates |
| `rust/rust-toolchain.toml` | Versão exata do compilador; o `rustup` a instala sozinho |
| `rust/clippy.toml` | Exceções do clippy dentro de testes |
| `rust/Cargo.lock` | Versões exatas das dependências, no repositório |
| `rust/crates/qwcore` | Biblioteca sem janela nem Vulkan, como o `qwcore` do C++ |
| `rust/crates/qwcore/src/proto` | Protocolo 28 e extensões: ver [Protocolo](#protocolo) |
| `rust/crates/qwcore/src/world` | Mapas, colisão e movimento: ver [Mapas e movimento](#mapas-e-movimento) |
| `rust/crates/qwcore/src/fs` | Arquivos soltos, PAK e PK3: ver [Arquivos, rede e sessão](#arquivos-rede-e-sessão) |
| `rust/crates/qwcore/src/net` | UDP, netchan, QTV, lista de servidores e mapas da web |
| `rust/crates/qwcore/src/demo` | Leitura e escrita de gravações: ver [Gravações e downloads](#gravações-e-downloads) |
| `rust/crates/qwcore/src/client` | Sessão com o servidor, predição, movimento suave, partículas e cena, configurações, comandos e mixagem do som |
| `rust/crates/qwrender` | Desenho em Vulkan: ver [Imagem e janela](#imagem-e-janela) |
| `rust/crates/qwserver` | O servidor das partidas deste computador: ver [Partida neste computador](#partida-neste-computador) |
| `rust/crates/qwsound` | Saída de som: ver [Som](#som) |
| `rust/crates/qwnext` | O programa: janela, menu, console, HUD e gravações |
| `rust/parity` | Comparação com o C++ |
| `.github/workflows/rust.yml` | CI de Windows e Linux |

## Compilar e testar

Requer o [`rustup`](https://rustup.rs) e, no Windows, as ferramentas de C++ do Visual Studio (alvo MSVC, o mesmo da CI). No Linux, um compilador de C (`gcc` ou `clang`) e o `libasound2-dev` (som). O C é só o do servidor, o build não baixa os fontes dele: ver [Partida neste computador](#partida-neste-computador). Rode dentro de `rust/`:

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo build --workspace --release --locked
./target/release/qwnext --version
```

A CI roda estes comandos nos dois sistemas quando muda algo em `rust/`, no `CMakeLists.txt` ou no próprio workflow. A CI do C/C++ (`ci.yml`) não mudou.

## Convenções

**Módulos**
- Cada pasta de `src/` vira um módulo de `qwcore` com o mesmo nome (`src/proto/` → `qwcore::proto`), criado pela etapa que o porta.
- Um crate novo só quando traz dependência que os outros não devem ter (Vulkan, janela, áudio).
- O que é público é o contrato da etapa; o resto fica `pub(crate)` ou privado.

**Erros**
- Dado de rede ou de arquivo nunca encerra o programa: a função devolve `Result`. O clippy recusa `unwrap`, `expect` e `panic!` fora de testes. Índice fora do limite ele não acusa: em leitura de dados externos, use `get`.
- Cada módulo tem o seu `enum` de erro, com `Display` e `std::error::Error`, e diz o que estava errado (o que se esperava, o que veio). Sem um tipo de erro global.
- Conta com número vindo de fora usa `checked_*`, `saturating_*` ou `wrapping_*`, conforme o que o C++ faz. O build de release também para em estouro (`overflow-checks`), para a diferença aparecer; a etapa 23 mede o custo e decide se fica.

**`unsafe`**
- Proibido no workspace. O módulo que precisar (Vulkan, sistema) usa `#[allow(unsafe_code)]` nele mesmo, e cada bloco leva um comentário `// SAFETY:` com o que precisa ser verdade.

**Dependências**
- Cada nova entra com a justificativa no PR e a versão em `[workspace.dependencies]`.
- `miniz_oxide`: descompacta os `.pk3` (deflate). É Rust puro, sem `unsafe`; no C++ quem faz isso é a `stb_image`.
- `ureq`: baixa mapas por HTTPS, no lugar da WinHTTP e do `curl` do C++. É síncrono e pequeno. No Windows usa o TLS do sistema (`native-tls`), que não exige compilar C; nos outros, `rustls`.
- `ash`: as funções do Vulkan 1.3 como elas são, carregadas em tempo de execução. O renderizador do C++ também chama o Vulkan direto, então o port é linha a linha, sem outra camada no meio. Só em `qwrender`.
- `ash-window` e `raw-window-handle`: criam a superfície do Vulkan na janela de cada sistema. Só em `qwrender`.
- `cpal`: abre a saída de som de cada sistema (WASAPI, ALSA). No Windows não pede nada instalado; no Linux liga com a `libasound`. Só em `qwsound`.
- `regex-lite`: os operadores `=~` e `!~` do comando `if` dos cfgs. Pequena e sem as tabelas de Unicode da `regex`, que aqui não servem: o texto do jogo é de um byte por letra. Só em `qwcore`.
- `fontdue`: desenha as letras das fontes de `ui/fonts`. É Rust puro; no C++ quem faz isso é a FreeType, por baixo da RmlUi. Só em `qwnext`.
- `zune-jpeg`: lê os `.jpg` das telas do menu. É Rust puro. Só em `qwnext`.
- `cc`: compila os fontes em C do MVDSV no build de `qwserver`, com o compilador do sistema (MSVC, MinGW, `gcc`, `clang`). Já vinha com a `ureq`. Não entra no programa.
- `winit`: janela, teclado e mouse sem aceleração. É Rust puro, então compila sem instalar nada; a SDL3 do C++ exigiria compilar C. Só em `qwnext`. A escolha final para janela e controle é da etapa 12.

**Versão**
- É a do `project()` no `CMakeLists.txt`. Um teste compara as duas: quem muda uma muda a outra e roda `cargo generate-lockfile`.

## Protocolo

O significado de cada campo está em [proto.md](proto.md) e vale para as duas versões. O que é próprio do Rust:

| C++ | Rust |
|---|---|
| `MsgReader`, `MsgWriter` | `msg::Reader`, `msg::Writer`. Ler além do fim devolve `BadRead` e não move o cursor |
| `coordSize`, `angleSize` | `Reader::wide`: os dois sempre mudam juntos |
| `BadRead` e `ProtocolError` (exceções) | `svc::Error`. O que veio antes no pacote já foi aplicado, então a sessão deve acabar |
| `SvcEvents` (funções) e `csqc` | `trait Host`, passado a `Parser::parse`. Recebe o `Parser` e pode mudá-lo no meio do pacote, como faz `fullserverinfo` |
| `std::string` | `Vec<u8>`: o texto do Quake não é UTF-8. `text::readable` e `text::glyphs` convertem para a tela |
| -1 ou "nenhum" em `watched`, `statsOf`, `following` | `Option` |
| `SoundEvent::sound` e `local` | `Sound::{Listed, Local, Stop}` |
| `rdBaselines` com 32768 posições | Cresce até o maior número visto |

Diferença aceita: números fora do formato decimal (hexadecimal, `nan`, `inf`) nas linhas `//tinfo` e `//ktx di` são recusados; o `sscanf` do C++ os aceita.

## Mapas e movimento

As regras estão em [client.md](client.md) ("Predição") e valem para as duas versões. O que é próprio do Rust:

| C++ | Rust |
|---|---|
| `world/pmove.h`: `Collision` | `world::collision::Collision`. Um mapa recusado diz por quê (`BadMap`) |
| `Physent::model` 0, 1.., `kPlayerBox` | `Shape::Model(n)` e `Shape::Player` |
| `hull1Solid` por modelo | `Collision::fits`, de todos de uma vez |
| `world/pmove.h`: `playerMove`, `spectatorMove` | `world::pmove::{player_move, spectator_move}` |
| `world/bsp.h`: `loadBspWorld`, `readLit`, `findSpawn` | `world::bsp::{World::load, World::read_lit, find_spawn}` |
| `fs/vfs.h`: `mapChecksums`, `clientMapChecksum`, `validBsp` | `world::{checksums, client_checksum, is_valid}` |
| `textureAnims`, `appendBspModel` | `world::texture::animations`, `World::append` |
| `world/lightmap.h` | `world::lightmap::{Atlas, FloorLight, style_scale}` |
| `world/mdl.h`, sprites e skins PCX | `world::mdl::{Model, load_sprite, load_pcx}` |
| `client/textures.*`: imagens | `world::image::load` (PNG e TGA) |
| `client/settings.*`: opções gráficas | `client::look::Look` |

O movimento tem de terminar onde o do servidor termina, até o último bit. Por isso a ordem das contas é a do C++, e `least` e `most` repetem `std::min` e `std::max`, que diferem de `f32::min` com `NaN` e com os dois zeros. Seno, cosseno e `hypot` são os da biblioteca C do sistema nas duas versões.

Ainda não portados: `worldCreases`, `skyTriangles`, `lamps` e `fillBlankTextures`.

## Arquivos, rede e sessão

| C++ | Rust |
|---|---|
| `fs/vfs.h`: `Vfs` | `fs::Vfs`: `read`, `read_pack_first`, `read_copy`, `files`, `folders` |
| `net/`: UDP, netchan, lista de servidores | `net::{udp, netchan, browser}` |
| `client/live.h` | `client::live::Session`: `connect`, `step`, `command`, `leave` |
| Predição | `client::predict::{Predictor, Pending, solids}` |

Para experimentar, dentro de `rust/`:

```sh
qwnext --browse                                        # servidores que respondem
qwnext HOST:PORTA --basedir PASTA                      # abre a janela e joga; --watch assiste
qwnext HOST:PORTA --basedir PASTA --headless           # espectador por 20 s, sem janela
qwnext HOST:PORTA --basedir PASTA --headless --play --seconds 14  # joga sozinho e confere a predição
```

`PASTA` é a que tem `id1` e `qw`. Com `--play` o programa corre e pula sozinho e compara onde a predição termina com a resposta do servidor: use num servidor local, não num público.

Ainda não portados: proxies, busca de rota, CSQC e SafeStrafe.

## Gravações e downloads

As regras estão em [demo.md](demo.md) e [fs.md](fs.md). O que é próprio do Rust:

| C++ | Rust |
|---|---|
| `demo/player.h`: `DemoPlayer` | `demo::DemoPlayer`: `open`, `advance`, `seek`, `pause`, `set_speed`, `watch`, `parser`, `now` |
| `demo/qwd.h` | `demo::qwd::{read, QwdWriter}` |
| `record` e `stop` de `client/live.h` | `Session::{record, stop_record, is_recording}` |
| `fs/download.h`: `Download`, `saveMap` | `fs::download::{Download, save_map}` |
| `MapDownload` (web) | `net::mirror::MapFetch`, em outra thread, com progresso e cancelamento |

- `demo::report` toca uma gravação até o fim sem janela e escreve o que há nela.
- Um mapa que falta é pedido ao servidor; `Session::download` diz quanto já veio. Se o servidor não o der, a sessão o procura nos endereços de `Options::mirrors`; o C++ não faz isso ao entrar.
- Só entram mapas: nome de arquivo simples, até 64 MiB e com cabeçalho de BSP. O arquivo é gravado com outro nome e só no fim recebe o seu.
- Também tocam, ao contrário do C++: `.qwd.gz`, `.qwd` de ezQuake compilado com `ANTILAG` (comando 4 bytes maior) e `.qwd` gravados com CSQC, sem o que só a CSQC desenha.
- Se um comando do servidor não couber no filtro da gravação, ela acaba e a partida segue; no C++ a sessão cai.

Ainda não portado: download de skins e da CSQC.

## Assistir: QTV, relógio dos itens, momentos e câmera automática

As regras estão em [app-spectate.md](app-spectate.md) e [demo.md](demo.md). O que é próprio do Rust:

| C++ | Rust |
|---|---|
| `net/qtv.h` | `net::qtv::{Address, Stream}`: a conexão, em outra thread, e o chat |
| `DemoPlayer` numa transmissão | `demo::DemoPlayer::live`, `is_live`, `is_filling`, `ahead`, `say` |
| `demo/item_clock.h` | `demo::items::ItemClock` |
| `demo/moments.h` | `demo::moments` |
| `client/director.h` | `client::director::{watched, Director}` |
| `app/spectate.cpp` | `qwnext`: `client/watching` (comandos, câmera e reconexão) e `watch` (quadro dos jogadores, relógio e barras) |
| Lista de partidas ao vivo | `qwnext`: `menu/cast`, a página Transmissão |

| Comando | O que faz |
|---|---|
| `qtvplay [N@]HOST[:PORTA] [SENHA]` | Assiste à transmissão `N` do QTV |
| `broadcast HOST:PORTA` ou `broadcast N@HOST:PORTA` | Assiste com a câmera automática: no servidor, como espectador, ou por QTV |
| `qtvreconnect`, `qtvusers` | Reconecta; mostra quem assiste |
| `say_game`, `messagemodeqtvtogame` | Fala para o jogo; `say` fala só com quem está no QTV |
| `track next`, `prev`, `off` ou `NOME`; `trackteam`, `trackkiller`, `autotrack [0 ou 1]`, `viewer_cam N` | Escolhem quem a câmera segue. As teclas de 1 a 9 valem `viewer_cam` quando estão livres ou com uma arma |
| `demo_jump_moment`, `demo_jump_kill`, `demo_jump_mark` `[back ou NÚMERO]`, `demo_jump_end` | Pulam na gravação |

- Os momentos são lidos em outra thread ao abrir a gravação; até lá os pulos pedem para tentar de novo.
- **Diferenças do C++**:
  - Uma transmissão não acaba no intervalo: mostra o placar e segue no mapa seguinte. O fim da gravação que o QTV manda entre dois mapas é ignorado.
  - Se a conexão cai, tenta de novo até 3 vezes (1, 2 e 3 s de espera). A conta volta a zero depois de 30 s de transmissão boa. Não tenta quando o QTV pede senha.
  - `//ktx matchstart` zera o relógio dos itens; no C++ essa linha nunca é reconhecida.
  - `hud_itemsclock_show` vem ligado e `hud_itemsclock_timelimit` vem em 30 (no C++, 0 e 5).
- A senha do QTV fica só na memória. O modo `PLAIN`, que a mandaria às claras, é recusado.
- Ainda não portados: tela dividida (`cl_multiview`), minimapa e mapa de calor da transmissão, raio X, `viewer_split`, `viewer_hud`, demos da web (`client/hub`) e `match_save`.

## Imagem e janela

| C++ | Rust |
|---|---|
| `render/renderer.h`: `Renderer` | `qwrender::Renderer`: `new` (janela), `offscreen`, `load_world`, `load_model`, `add_skin`, `draw`, `pixels` |
| `viewProjection`, `angleVectors` | `client::camera` |
| `client/motion.h`, `client/particles.h`, `client/scene.h` | `client::{motion, particles, scene}` |
| `client/assets.h`: `Assets` | `qwnext`: `assets::{load, Stage}`. `load` não usa a GPU e roda em outra thread |
| `app/client.cpp` | `qwnext`: `client` (junta tudo e encaminha teclas e comandos), `game` (um quadro da partida ou gravação), `window` (janela), `keys` (nomes das teclas), `hud`, `demos` (achar e tocar gravações) |
| `ui/*.rml`, menus em RmlUi | `qwnext`: `menu` (Início, Servidores, Demos, Ajustes, Transmissão) e `options` (tabela dos ajustes), desenhados no próprio programa |
| `app/view.cpp`: `qwnext-view` | `qwnext --map NOME --picture ARQUIVO.ppm`, com as mesmas opções `--pos`, `--angles`, `--fov`, `--size` e `--model` |

- Todo o `unsafe` do cliente está em `qwrender`.
- Os shaders são os do C++ (`src/render/*.vert` e `*.frag`), compilados em `rust/crates/qwrender/shaders/*.spv`, que ficam no repositório para o build não precisar de compilador de shaders. Quem muda um deles roda `rust/crates/qwrender/shaders/compile.sh`; um teste acusa quando esquece.
- O visual é o clássico: sem os modelos e texturas dos pacotes de arte, efeitos novos, céu em 3D, bloom, FSR ou sombras.
- As opções gráficas ficam em `qwcore::client::look::Look`: `set(nome, valor)` aceita os nomes do cliente em C++ (`r_fastsky`, `teamskin`...) e `allowed(parser)` tira o que o servidor não deixa um jogador usar. O padrão é o do Quake, não o do C++ (que tem, por exemplo, `r_anisotropy 16` e `r_wateralpha 0.6`). `Renderer::set_look` recebe o que é do desenho; `scene::build`, `Particles::frame` e `Stage` recebem o resto. Vale no próximo quadro, menos `gl_loadlitfiles`, que vale no próximo mapa.
- Skins em imagem (`qw/skins/NOME.png` ou `.tga`) entram como são; as `.pcx` recebem as cores do jogador. JPG e PNG entrelaçado não são lidos.
- `--set NOME VALOR`, quantas vezes for preciso, muda uma opção na linha de comando, também com `--picture`.
- O limite de quadros é o `cl_maxfps` e a espera pela tela é o `vsync`.
- Sem `HOST`, `qwnext` abre o menu. `--config ARQUIVO` lê os ajustes de outro arquivo; sem ele, `qwnext/configs/qwnext.cfg` da pasta do jogo.
- `--do COMANDOS` roda comandos do console ao abrir, com ou sem janela.
- `screenshot` grava um PNG em `screenshots`, ao lado do arquivo de ajustes.
- `QWNEXT_VALIDATION=1` liga a camada de validação do Vulkan, se estiver instalada.


## Partida neste computador

`map NOME [MODO] [BOTS] [HABILIDADE]` no console, ou a página Bots do menu (`menu_bots`), abre um servidor aqui e entra nele. O servidor é o mesmo do C++ (MVDSV com KTX; ver [app-client.md](app-client.md), "`map NOME`").

**Decisão: o MVDSV é compilado dentro do programa, mas roda em outro processo.** O cliente chama a si mesmo com `--local-server` (`qwnext::local`), e esse processo só faz isso (`qwserver::run`).

| Alternativa | Por que não |
|---|---|
| Numa thread do cliente, como no C++ | O MVDSV guarda tudo em variáveis globais e sai com `exit`: só inicia uma vez por execução, e uma falha de memória nele fecha o jogo |
| Um `mvdsv` separado | Mais um programa no pacote, para compilar, assinar e achar |

- **Reinício:** cada `map` é um processo novo, então o modo e os bots valem desde o começo e nada sobra da partida anterior.
- **Falha:** se o servidor cair, o cliente volta à página Bots com o erro que ele escreveu, ou com o código de saída.
- **Fim:** `disconnect`, outro `map`, entrar em outro servidor ou sair manda `quit` e espera até 1 s; depois disso o processo é encerrado. A entrada padrão dele é um cano aberto pelo cliente, e o fim dela também vale `quit`: ele não sobra nem quando o cliente é derrubado.
- **Firewall:** o servidor escuta só em `127.0.0.1`, numa porta livre, como no C++. O Windows não pergunta por isso, e ninguém de fora entra.
- **Sem rede no build:** os fontes estão em `rust/crates/qwserver/mvdsv`, sem mudanças, com a licença (GPLv2) e o commit ao lado (`LICENSE.md`, `COMMIT`). É o commit do `CMakeLists.txt`; um teste acusa se diferirem. `rust/crates/qwserver/update.sh CLONE` copia de novo. O que é nosso fica em `src/host.c` e `src/lib.rs`.
- **KTX:** não é compilado pelo `cargo`. Vem de `tools/build-server.sh PASTA`, em `qwnext/server/` da pasta do Quake ou em `server/` ao lado do programa, e é copiado para `qwnext-ktx/`. Se só `qwnext-ktx/` existir, ela serve. Sem `qwprogs.dll` (`.so` no Linux), a mensagem diz qual arquivo falta.
- **Mapas:** o MVDSV não lê `.pk3` nem `qwnext/`; um mapa que só está ali é copiado para `qwnext-ktx/maps`.
- **Bots:** o KTX os traz sozinho até o número pedido (`k_fb_autoadd_limit`), e de novo depois de cada partida. Mudar `bot_count` ou `bot_skill` no meio do jogo vale na hora; `botcmd removebot` não adianta, porque o KTX repõe o bot.

| Ajuste | Padrão | O que é |
|---|---|---|
| `bot_mode` | `ffa` | `ffa`, `1on1`, `2on2`, `3on3` ou `4on4` |
| `bot_count` | 3 | Quantos bots; no máximo os que cabem no modo (15, 1, 3, 5, 7) |
| `bot_skill` | 5 | De 0 a 20 |
| `bot_ready` | 1 | Diz `ready` pelo jogador quando os bots entraram; 0 espera ele dizer |

- **Diferença do C++:** lá, `map` abre sem bots. Aqui usa os ajustes acima; `map dm4 0` abre sem nenhum, e o que se escreve depois do nome passa a ser o ajuste.
- **Mapa sem rotas** (sem `qwnext-ktx/bots/maps/NOME.bot`): `map NOME` abre sem bots e avisa na tela e no console; pedindo o número de bots, não abre e diz por quê. A página marca esses mapas.
- Num modo de times, quem não tem `team` entra como `red`: o KTX não começa partida com jogador sem time.
- Ainda não portados: Speed Jump e corridas (`speedjump`, `races`, `race_watch`).

## Som

As regras estão em [client.md](client.md) ("Som") e valem para as duas versões. O que é próprio do Rust:

| C++ | Rust |
|---|---|
| `client/sound.h`: `loadWav`, `Mixer`, `tempEventSound` | `client::sound::{Wav::load, Mixer, temp_event_sound}`. O mixer não tem mutex: quem o divide com a saída é `qwsound` |
| O trecho "sounds" de `app/client.cpp` | `client::sound::Heard`: o que um quadro começa, os sons fixos do mapa, o vento e a água |
| `SDL_AudioStream` | `qwsound::Sound` |

- `Sound::new(volume)` abre a saída padrão do sistema na taxa dela. Sem saída, avisa e o jogo segue mudo. Se ela sumir no meio do jogo, procura outra a cada 2 s, por 1 minuto.
- `Sound::new_map(&parser)` silencia o mapa anterior e devolve um `Loader`, que lê os arquivos na thread que lê o mapa (`Loader::read(&vfs)`). `Sound::frame` toca o que é novo desde o último quadro. O que aconteceu durante a leitura não toca depois.
- `Sound::play_local(nome)` toca um som do próprio cliente. Arquivos escolhidos pelo jogador precisam antes de `Sound::load(&vfs, nomes)`; os mapas seguintes também os leem.
- `Sound::settings` tem `cl_staticsounds`, `s_ambientlevel` e `s_ambientfade`. `set_muted` serve ao `sys_inactivesound 0` e ao `mutesound`; `stop`, ao `stopsound`; `skip`, ao pulo de demo.
- **Diferença do C++**: o som de uma entidade cujo arquivo tem `cue` (portas e elevadores) repete até outro tomar o canal dela, como no Quake. No C++ ele toca uma vez.
- Ainda não portados: `s_silent_racing`, os sons do CSQC e a escolha do som de mensagem (`s_mm1_file` e os outros). Toda mensagem toca `misc/talk.wav`.

`listen` entra num servidor e ouve sem janela. Sem o arquivo, toca na saída do sistema; com ele, grava e mede. Volume com `-` só assiste:

```sh
cargo run --release -p qwsound --example listen -- HOST:PORTA PASTA SEGUNDOS VOLUME [ARQUIVO.wav]
```

## Testes

| Teste | Cobre |
|---|---|
| `qwcore`: `version_is_the_one_of_the_cpp_client` | Versão igual à do `CMakeLists.txt` |
| `qwcore::proto` | Vetores dos padrões (CRC, MD4, SHA-1, SHA3), mensagens montadas à mão, entradas cortadas e números fora do limite |
| `rust/parity/proto.sh [SEED] [SESSÕES] [QWD...]` | Os mesmos pacotes no C++ e no Rust, comparando o estado inteiro depois de cada um. Gera sessões aleatórias com todas as extensões, com parte dos pacotes cortada ou alterada; aceita gravações |
| `qwcore::world` | Os mesmos casos de `tests/test_main.cpp` num mapa montado à mão nos três formatos; mapas cortados em cada byte e com cada byte trocado |
| `rust/parity/world.sh [SEED] [VOLTAS] [BSP...]` | Os mesmos mapas, traços e comandos no C++ e no Rust, comparando cada número até o último bit. Sem mapas, inventa 60, sem material comercial; parte deles é danificada de propósito |
| `qwcore::{fs, net, client}` | Arquivos e pacotes montados à mão, inclusive cortados e danificados |
| `rust/parity/sound.sh [SEED] [VOLTAS]` | Os mesmos WAV, parte deles danificada, e os mesmos passos do mixer no C++ e no Rust, comparando cada amostra até o último bit. Fica de fora o som de entidade que repete |
| `qwsound` | Troca de mapa, volume e mudo sem saída de som; número de canais da saída |
| `qwcore::demo` | Gravações montadas à mão, cortadas e danificadas; voltar e avançar termina no mesmo estado que tocar |
| `rust/parity/demo.sh PASSO ARQUIVOS...` | As mesmas gravações no C++ e no Rust, comparando o estado inteiro, o relógio dos itens e os momentos a cada passo. O repositório não tem gravações: use as suas |
| `qwcore::net::qtv` | Transmissões montadas à mão num servidor local: senha, recusa, chat, cortes e dados inválidos |
| `qwrender` | Shaders compilados das fontes atuais; níveis de textura; um retângulo desenhado sem janela, onde houver Vulkan |
| `qwnext`: `local` | Nomes de mapa, o que `map` aceita, a cópia do KTX. A partida em si foi conferida à mão |
| `qwserver` | O commit do MVDSV é o do C++ |
| `qwnext`: `tests/cli.rs` | `--version`; argumento desconhecido sai com código 2 e nada na saída padrão; sem os arquivos do Quake, diz o que falta |

## Limites

- A CI usa Windows com MSVC. O cliente em C++ é compilado com MinGW; o alvo GNU do Rust não é testado.
- A comparação com o C++ roda só em Linux (precisa de `g++`). Em outro sistema, seno e cosseno podem diferir no último bit, como já acontece entre builds do C++.
- A leitura de arquivos e a sessão não têm comparação automática com o C++ no repositório: foram conferidas à mão, a leitura contra o C++ em pastas reais e a sessão contra um MVDSV com KTX.
- Gravar, baixar em blocos e baixar do modo antigo foram conferidos à mão contra um MVDSV com KTX.
- Gravações de servidores com mais de 2048 entidades são recusadas nas duas versões (`MAX_EDICTS`).
- A imagem não tem comparação automática com o C++: foi conferida à mão contra o `qwnext-view` em dm3, dm4 e dm6.
- A janela só foi testada no Windows.
- QTV: assistir foi conferido num QTV público; o chat, a troca de mapa e a reconexão, só num QTV de teste, e a senha, só nos testes.
- Faltam: CSQC, os efeitos de `r_particles 2`, FSR, contornos, neblina e os pacotes de arte.
- Não há pacote nem instalador do programa em Rust (etapa 22).
