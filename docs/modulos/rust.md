# Cliente em Rust (`rust/`)

A migração segue [o quadro de etapas](../plano-rust.md) na branch `rust`. O C/C++ continua sendo o cliente jogável e a referência. Rust tem fundação Cargo e a camada de protocolo headless; ainda não tem sessão de rede, janela ou gameplay integrado.

## Estrutura e contratos

| Caminho | Responsabilidade |
|---|---|
| `rust/Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml` | Workspace, dependências e compilador fixados |
| `rust/crates/qwcore` | Biblioteca sem janela/Vulkan |
| `rust/crates/qwnext` | CLI inicial, por enquanto apenas `--version` |
| `qwcore::proto::{Reader, Writer, ReadError}` | Leitura/escrita little-endian, strings Quake, coordenadas e ângulos |
| `proto::protocol` | Versão 28, opcodes SVC/CLC, masks de extensões e `Usercmd` |
| `proto::svc::{Parser, ServerData, Event, ProtocolError}` | Decodificação de mensagens e estado de sessão independente de transporte |
| `proto::entities` | Baselines, deltas clássicos, frames e playerinfo live/MVD |
| `proto::replacement` | Replacement deltas FTE, reset e conversão para jogadores |
| `proto::effects` | Payloads de sons e eventos temporários, sem backend gráfico/áudio |
| `proto::info` | Info strings com nomes/valores em bytes e limites compatíveis |
| `proto::checksum` | Checksums e formatação RCON existentes, usando RustCrypto para hashes |
| `qwcore::fs` | VFS read-only (soltos, `.pak`, `.pk3` deflate via `miniz_oxide`), contenção de caminhos e checksums de mapas BSP |
| `qwcore::world::{bsp, mdl, lightmap, picture, textures}` | Loaders sem GPU para BSP29/BSP2/2PSB, `QLIT`/`BSPX`, `world_creases`, `lamps`, MDL, MD3, SPR, PCX skin, atlas de lightmap, `FloorLight` e helpers de texturas/skybox/WAD2 |
| `qwcore::client::{console, script, settings, cfgimport}` | Console com histórico/completion/Cbuf, scripting (`$name`, `if`, expressões, armas, `StatusSearch`), `Settings` com save atômico e partes, e importação ezQuake (`cl_chasecam` invertido) |
| `tools/compat/` | Adapters C++, corpora sintéticos e comparação diferencial |
| `.github/workflows/rust.yml` | fmt, Clippy, testes e release em Windows/Linux; comparação diferencial no Linux |

Dados de texto Quake são `Vec<u8>`, não UTF-8: nomes podem conter bytes arbitrários. O leitor empresta o buffer; leituras fixas inválidas não avançam, strings sem NUL consomem o restante e falham. `take`/`seek` validam limites; floats preservam os bits.

`Parser::parse` recebe payload sem cabeçalho netchan e emite eventos em ordem. Erros são explícitos; estado/eventos de mensagens anteriores já decodificadas podem ter sido publicados. O consumidor deve descartar o pacote que falhou. Não executar `Stufftext` arbitrário: só cues locais permitidos são traduzidos em eventos próprios.

## Integração das próximas etapas

### Etapa 07 em implementação

`demo/` acrescenta QWD tipado (reader/writer), filtro incremental de comandos, gravação filtrada, limites MVD/gzip, relógios KTX, playback QWD/MVD/QTV e agregação de momentos. `Parser::parse_one` permite aplicar eventos da demo antes de ler a próxima mensagem, preservando a ordem de `fullserverinfo`/negociação. O comando `qwnext --demo PATH` executa playback headless e imprime um resumo. Este checkpoint tem 76 testes locais, fmt/Clippy e release aprovados; a comparação diferencial e a validação remota da etapa 07 ainda estão em andamento.

### Retomada da etapa 06

O trabalho interrompido já tinha parsers de `netchan`, browser, QTV e rotas, mas não compilava por nomes de métodos incompatíveis com `Writer` e uma `String` movida duas vezes. A retomada corrige a integração, parsing QTV em bytes, charset Quake do browser, ping inicial/espectadores e a escolha de rotas. Acrescenta `net::qtv_stream::QtvStream`, `net::browser_query::ServerBrowser` e `net::probe` para completar TCP, DNS assíncrono, consultas UDP e medições canceláveis.

`QtvStream::connect` inicia um worker: o loop do cliente usa `take`, `tell`, `over` e `error`. O drop sinaliza cancelamento sem aguardar DNS; conexão tem timeout de 8 s, I/O espera no máximo 50 ms, silêncio após BEGIN expira em 30 s. Limites da referência: cabeçalho 16 KiB, dados esperando consumo 64 MiB, comandos de até 1.000 bytes. Só hashes dos desafios são enviados quando há senha.

`ServerBrowser::refresh` resolve DNS fora do frame; `poll(now_ms)` usa relógio monotônico em milissegundos. Consultas usam socket novo por refresh, favoritos explícitos podem ser locais e listas de masters aceitam apenas IPv4 público unicast. Cada poll recebe até 256 datagramas/4 respostas de master e envia até 16 consultas; mantém no máximo 1.024 servidores. Respostas de status só são aceitas dos endereços consultados. Rust usa `Option` para timestamps, permitindo iniciar o relógio em zero.

`probe::best_ports` e `find_proxy_route` são chamadas de worker, não do render thread. São canceláveis e drenam respostas entre envios para não incluir atraso artificial de fila na medição. `best_ports` preserva o socket inicial salvo ganho mínimo de 1 ms; limita a chamada a 64 portas/16 rodadas. Descoberta usa até 1.024 candidatos e 128 proxies, valida remetentes e escolhe até dois hops com penalidade de 3 ms por hop.

Validação local da retomada: 65 testes, Clippy/fmt e release passaram; 145 snapshots diferenciais C++ × Rust cobrem netchan, QTV, browser e rotas. Os testes TCP/UDP usam apenas loopback: header fragmentado, payload binário, desafio/resposta sintético, comandos, favoritos, remetente falso, timeout de refresh, probes e cancelamento. Isso não mede latência real nem valida servidores públicos; a integração de uma sessão jogável fica para as próximas etapas.

Etapa 06 concluída na revisão `7c60c4d`, com [CI Rust Windows/Linux aprovado](https://github.com/tibazera/qwnext/actions/runs/52853777478). O trabalho local interrompido foi preservado e integrado a `rust` em `8337004`; a validação diferencial entrou em `bd81fc7`. `UdpSocket::new` já faz bind efêmero; `bind_port` constrói um socket com porta explícita, diferença de API em relação ao C++ que deve ser respeitada pelos consumidores.

Comparação de rede, após compilar os examples Cargo e o alvo CMake:

```sh
cmake --build build/win --target qwnext-net-reference --parallel 4
python tools/compat/check_assets.py --label network --reference build/win/qwnext-net-reference.exe --candidate rust/target/debug/examples/net.exe
```

- A sessão da etapa 06 fornece `incoming_sequence`, `outgoing_sequence` e `frames[incoming & 63].delta_sequence` antes de decodificar a resposta.
- `offered` começa zerado. O consumidor define exatamente as extensões oferecidas; `SUPPORTED` descreve as masks da referência C++. O servidor não pode ativar bits fora de `offered`.
- Demos configuram `mvd`, `stats_of`, `for_others`, relógio `now` e `watch`. Os índices são validados. `player_stats` preserva stats de todos; `stats` acompanha quem está sendo observado.
- Downloads são eventos com bytes próprios; o protocolo não grava no disco. A etapa 21 implementa contenção de caminhos e instalação.
- `GameStream` é a fronteira para CSQC/preditor. Sized blocks usam subleitores limitados ao payload; unsized blocks precisam de handler ou descartam o restante do pacote. Hooks incluem entidades, eventos, temporárias, rotação, beams, explosões e setup.
- Sons/temporárias saem como dados; as etapas de áudio/render mantêm filas, clocks, lifetimes e limites de apresentação. KTX/teamplay/diretor consomem os eventos e textos na etapa 18. O protocolo não implementa essas regras de produto.
- Stats numéricas/textuais, playerinfo, userinfo/role, listas, modelos, estáticas e frames ficam no parser. Os helpers de apresentação da referência não obrigam a reproduzir sua arquitetura interna.

## Compilar e validar

Requer rustup e, no Windows, ferramentas C++ do Visual Studio para o alvo MSVC. Dentro de `rust/`:

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo build --workspace --release --locked
cargo build -p qwcore --examples --locked
```

A versão Cargo acompanha `project()` no CMake; um teste recusa divergência. Atualizar ambas e regenerar `Cargo.lock` quando mudar versão.

Na raiz, com Python 3 e GCC C++20:

```sh
python tools/compat/check.py
python tools/compat/check.py --scenario wire --candidate rust/target/debug/examples/wire.exe
python tools/compat/check.py --scenario checksum --candidate rust/target/debug/examples/checksum.exe
cmake --build build/win --target qwnext-proto-reference --parallel 4
python tools/compat/check_svc.py --reference build/win/qwnext-proto-reference.exe --candidate rust/target/debug/examples/svc.exe
```

No Linux remover `.exe` e usar o diretório de build CMake correspondente. O alvo de referência é `EXCLUDE_FROM_ALL`; compila o `SvcParser` real, não uma cópia. A suíte diferencial cobre cenários válidos e todos os prefixos truncados desses cenários; compara aceitação/rejeição e snapshots de campos selecionados. Isso não prova equivalência de todos os estados possíveis. O corpus não contém dados comerciais nem conecta a servidores.

Evidência local Windows: 26 testes passaram, Clippy sem avisos, build release e comparações wire/checksum; 1.685 pacotes/prefixos do corpus SVC coincidiram. O CI verifica as mesmas regras de compilação em Windows/Linux e a comparação SVC no Linux.

Etapa 03 concluída na revisão `a6786de`: [CI Rust Windows/Linux](https://github.com/tibazera/qwnext/actions/runs/52795675658) e [CI C++ com testes, render, fuzz e pacote Linux](https://github.com/tibazera/qwnext/actions/runs/52795675670) passaram. O corpus SVC contém 61 cenários independentes; incluindo seus prefixos truncados, são 1.685 entradas. As diferenças deliberadas abaixo permanecem parte do contrato e precisam ser respeitadas pelos consumidores.

## Convenções e dependências

- Módulos por domínio em `qwcore`; criar crates separados quando houver dependência que não pertença ao core.
- APIs públicas pequenas; erros próprios por módulo. Entradas externas retornam `Result`; não usar `unwrap`, `expect` ou `panic!` em produção. Clippy aplica essa regra; bounds usam slices validados.
- `unsafe_code` negado por padrão. Uma fronteira nativa futura exige permissão local e comentário `SAFETY` com invariantes. Dependências transitivas não ficam automaticamente sob o mesmo lint.
- `overflow-checks` também em release. Inteiros com semântica de bits/conversão usam operações explícitas; a etapa 23 mede custos.
- RustCrypto `md4` 0.11, `sha1` 0.11 e `sha3` 0.12 (MIT/Apache-2.0; versões exatas no lockfile) preservam interoperabilidade dos hashes já existentes. Evitam reimplementar primitivas criptográficas. Não são uma mudança do esquema de segurança do jogo.
- `miniz_oxide` 0.8 (MIT/Apache-2.0/Zlib; Rust puro sem `unsafe`) descomprime entradas `.pk3` deflate com limite explícito de tamanho.
- `image` 0.25 (`png`, `tga`, `jpeg`, sem `default-features`, MIT/Apache-2.0) substitui `stb_image` na decodificação de texturas de substituição, skyboxes e charsets.
- Tabela `chktbl` vem de QuakeWorld/id Software, GPLv2+, mesma fonte e bytes do C++ em `src/proto/chktbl.h`.

## Diferenças deliberadas e limites

- `ServerData` só é publicado depois da leitura completa; o C++ pode alterar parte do estado antes de uma falha.
- Sized CSQC/temporárias não podem ler além do bloco; o C++ permite ao handler acessar o leitor do pacote inteiro e depois reposiciona. Rust rejeita sobreleitura, testada com handler adversarial.
- Pacotes clássicos inválidos podem retornar erro explícito onde o C++ faz flush silencioso. O chamador deve descartar o pacote, nunca tratar uma falha como frame válido.
- O C++ mantém alguns efeitos em filas; Rust emite eventos para que os futuros consumidores controlem essas filas. O snapshot diferencial cobre contagem em cenários selecionados, não o renderer.
- Módulos CSQC reais, servidores externos, demos comerciais, perda real de rede, áudio e gráficos ainda não foram validados nesta entrega. Integração e corpus dessas áreas ficam nas etapas correspondentes.
- Não há pacote/instalador Rust, cliente jogável ou benchmark de performance comparativo. O ranking C++ × Rust está previsto na etapa 23.
