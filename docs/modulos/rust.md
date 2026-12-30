# Cliente em Rust (`rust/`)

A reescrita segue as etapas de [`docs/plano-rust.md`](../plano-rust.md), no branch `rust`. O cliente em C++ continua sendo o que se joga e a referência de comportamento até a etapa 23. Hoje existem a base, o protocolo (`qwcore::proto`), a leitura dos mapas e o movimento (`qwcore::world`), os arquivos do jogo (`qwcore::fs`), a rede (`qwcore::net`), a sessão com o servidor e a cena (`qwcore::client`), as gravações (`qwcore::demo`), o desenho em Vulkan (`qwrender`) e a janela (`qwnext`). O programa já entra num servidor e joga ou assiste, com um HUD provisório. Ainda não há som, menus nem configurações, e a janela ainda não abre gravações.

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
| `rust/crates/qwcore/src/net` | UDP, netchan, lista de servidores e mapas da web |
| `rust/crates/qwcore/src/demo` | Leitura e escrita de gravações: ver [Gravações e downloads](#gravações-e-downloads) |
| `rust/crates/qwcore/src/client` | Sessão com o servidor, predição, movimento suave, partículas e cena |
| `rust/crates/qwrender` | Desenho em Vulkan: ver [Imagem e janela](#imagem-e-janela) |
| `rust/crates/qwnext` | O programa: janela, teclado, mouse e HUD provisório |
| `rust/parity` | Comparação com o C++ |
| `.github/workflows/rust.yml` | CI de Windows e Linux |

## Compilar e testar

Requer o [`rustup`](https://rustup.rs) e, no Windows, as ferramentas de C++ do Visual Studio (alvo MSVC, o mesmo da CI). Rode dentro de `rust/`:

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
- `winit`: janela, teclado e mouse sem aceleração. É Rust puro, então compila sem instalar nada; a SDL3 do C++ exigiria compilar C. Só em `qwnext`. A escolha final para janela, controle e áudio é da etapa 12.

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

Ainda não portados: proxies, busca de rota, CSQC, QTV e SafeStrafe.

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

Ainda não portados: relógio dos itens, momentos marcados por busca, QTV e download de skins e da CSQC.

## Imagem e janela

| C++ | Rust |
|---|---|
| `render/renderer.h`: `Renderer` | `qwrender::Renderer`: `new` (janela), `offscreen`, `load_world`, `load_model`, `add_skin`, `draw`, `pixels` |
| `viewProjection`, `angleVectors` | `client::camera` |
| `client/motion.h`, `client/particles.h`, `client/scene.h` | `client::{motion, particles, scene}` |
| `client/assets.h`: `Assets` | `qwnext`: `assets::{load, Stage}`. `load` não usa a GPU e roda em outra thread |
| `app/client.cpp` | `qwnext`: `game` (um quadro da partida), `window` (janela e teclas), `hud` (provisório) |
| `app/view.cpp`: `qwnext-view` | `qwnext --map NOME --picture ARQUIVO.ppm`, com as mesmas opções `--pos`, `--angles`, `--fov`, `--size` e `--model` |

- Todo o `unsafe` do cliente está em `qwrender`.
- Os shaders são os do C++ (`src/render/*.vert` e `*.frag`), compilados em `rust/crates/qwrender/shaders/*.spv`, que ficam no repositório para o build não precisar de compilador de shaders. Quem muda um deles roda `rust/crates/qwrender/shaders/compile.sh`; um teste acusa quando esquece.
- O visual é o clássico: sem os pacotes de arte, efeitos novos, céu em 3D, bloom, água transparente, sombras ou anti-aliasing.
- Sem limite de quadros e sem esperar a tela, salvo com `--vsync`.
- `QWNEXT_VALIDATION=1` liga a camada de validação do Vulkan, se estiver instalada.

As teclas aparecem em `qwnext` sem argumentos e ainda não podem ser trocadas.

## Testes

| Teste | Cobre |
|---|---|
| `qwcore`: `version_is_the_one_of_the_cpp_client` | Versão igual à do `CMakeLists.txt` |
| `qwcore::proto` | Vetores dos padrões (CRC, MD4, SHA-1, SHA3), mensagens montadas à mão, entradas cortadas e números fora do limite |
| `rust/parity/proto.sh [SEED] [SESSÕES] [QWD...]` | Os mesmos pacotes no C++ e no Rust, comparando o estado inteiro depois de cada um. Gera sessões aleatórias com todas as extensões, com parte dos pacotes cortada ou alterada; aceita gravações |
| `qwcore::world` | Os mesmos casos de `tests/test_main.cpp` num mapa montado à mão nos três formatos; mapas cortados em cada byte e com cada byte trocado |
| `rust/parity/world.sh [SEED] [VOLTAS] [BSP...]` | Os mesmos mapas, traços e comandos no C++ e no Rust, comparando cada número até o último bit. Sem mapas, inventa 60, sem material comercial; parte deles é danificada de propósito |
| `qwcore::{fs, net, client}` | Arquivos e pacotes montados à mão, inclusive cortados e danificados |
| `qwcore::demo` | Gravações montadas à mão, cortadas e danificadas; voltar e avançar termina no mesmo estado que tocar |
| `rust/parity/demo.sh PASSO ARQUIVOS...` | As mesmas gravações no C++ e no Rust, comparando o estado inteiro a cada passo. O repositório não tem gravações: use as suas |
| `qwrender` | Shaders compilados das fontes atuais; níveis de textura; um retângulo desenhado sem janela, onde houver Vulkan |
| `qwnext`: `tests/cli.rs` | `--version`; argumento desconhecido sai com código 2 e nada na saída padrão; sem os arquivos do Quake, diz o que falta |

## Limites

- A CI usa Windows com MSVC. O cliente em C++ é compilado com MinGW; o alvo GNU do Rust não é testado.
- A comparação com o C++ roda só em Linux (precisa de `g++`). Em outro sistema, seno e cosseno podem diferir no último bit, como já acontece entre builds do C++.
- A leitura de arquivos e a sessão não têm comparação automática com o C++ no repositório: foram conferidas à mão, a leitura contra o C++ em pastas reais e a sessão contra um MVDSV com KTX.
- Gravar, baixar em blocos e baixar do modo antigo foram conferidos à mão contra um MVDSV com KTX.
- Gravações de servidores com mais de 2048 entidades são recusadas nas duas versões (`MAX_EDICTS`).
- A imagem não tem comparação automática com o C++: foi conferida à mão contra o `qwnext-view` em dm3, dm4 e dm6.
- A janela só foi testada no Windows.
- Não há pacote nem instalador do programa em Rust (etapa 22).
