# Cliente em Rust (`rust/`)

A reescrita segue as etapas de [`docs/plano-rust.md`](../plano-rust.md), no branch `rust`. O cliente em C++ continua sendo o que se joga e a referência de comportamento até a etapa 23. Hoje existem a base, o protocolo (`qwcore::proto`), a leitura dos mapas e o movimento (`qwcore::world`), os arquivos do jogo (`qwcore::fs`), a rede (`qwcore::net`) e a sessão com o servidor (`qwcore::client`). O programa em Rust ainda não tem janela: lista os servidores e entra em um deles pelo terminal.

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
| `rust/crates/qwcore/src/net` | UDP, netchan e lista de servidores |
| `rust/crates/qwcore/src/client` | Sessão com o servidor e predição |
| `rust/crates/qwnext` | O programa |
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

O movimento tem de terminar onde o do servidor termina, até o último bit. Por isso a ordem das contas é a do C++, e `least` e `most` repetem `std::min` e `std::max`, que diferem de `f32::min` com `NaN` e com os dois zeros. Seno, cosseno e `hypot` são os da biblioteca C do sistema nas duas versões.

Ainda não portados, porque só o renderizador os usa: `textureAnims`, `appendBspModel`, `worldCreases`, `skyTriangles`, `lamps`, lightmaps e modelos MDL.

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
qwnext HOST:PORTA --basedir PASTA                      # entra como espectador por 20 s
qwnext HOST:PORTA --basedir PASTA --play --seconds 14  # joga sozinho e confere a predição
```

`PASTA` é a que tem `id1` e `qw`. Com `--play` o programa corre e pula sozinho e compara onde a predição termina com a resposta do servidor: use num servidor local, não num público.

Ainda não portados: download (sem o mapa, a entrada falha com erro), gravação, proxies, busca de rota, CSQC, QTV, skins e SafeStrafe.

## Testes

| Teste | Cobre |
|---|---|
| `qwcore`: `version_is_the_one_of_the_cpp_client` | Versão igual à do `CMakeLists.txt` |
| `qwcore::proto` | Vetores dos padrões (CRC, MD4, SHA-1, SHA3), mensagens montadas à mão, entradas cortadas e números fora do limite |
| `rust/parity/proto.sh [SEED] [SESSÕES] [QWD...]` | Os mesmos pacotes no C++ e no Rust, comparando o estado inteiro depois de cada um. Gera sessões aleatórias com todas as extensões, com parte dos pacotes cortada ou alterada; aceita gravações |
| `qwcore::world` | Os mesmos casos de `tests/test_main.cpp` num mapa montado à mão nos três formatos; mapas cortados em cada byte e com cada byte trocado |
| `rust/parity/world.sh [SEED] [VOLTAS] [BSP...]` | Os mesmos mapas, traços e comandos no C++ e no Rust, comparando cada número até o último bit. Sem mapas, inventa 60, sem material comercial; parte deles é danificada de propósito |
| `qwcore::{fs, net, client}` | Arquivos e pacotes montados à mão, inclusive cortados e danificados |
| `qwnext`: `tests/cli.rs` | `--version`; argumento desconhecido sai com código 2 e nada na saída padrão |

## Limites

- A CI usa Windows com MSVC. O cliente em C++ é compilado com MinGW; o alvo GNU do Rust não é testado.
- A comparação com o C++ roda só em Linux (precisa de `g++`). Em outro sistema, seno e cosseno podem diferir no último bit, como já acontece entre builds do C++.
- A leitura de arquivos e a sessão não têm comparação automática com o C++ no repositório: foram conferidas à mão, a leitura contra o C++ em pastas reais e a sessão contra um MVDSV com KTX.
- Não há pacote nem instalador do programa em Rust (etapa 22).
