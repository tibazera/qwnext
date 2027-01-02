# Cliente em Rust (`rust/`)

A migração segue [o quadro de etapas](../plano-rust.md) na branch `rust`. O C/C++ continua sendo o cliente jogável e a referência. O servidor Rust já executa sessões locais sem interface gráfica. A integração com o cliente jogável ainda está pendente.

## Estrutura e contratos

| Caminho | Responsabilidade |
|---|---|
| `rust/Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml` | Workspace, dependências e compilador fixados |
| `rust/crates/qwcore` | Biblioteca sem janela/Vulkan |
| `rust/crates/qwnext` | CLI com `--version`, `--demo PATH`, recuperação ao abrir e `--rollback` |
| `rust/crates/qwweb` | HTTPS, publicação de arquivos, pacotes de arte e atualização |
| `rust/crates/qwserver` | Servidor QuakeWorld local e exemplos de sessão |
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
| `qwcore::csqc::{Vm, Context, Module, VmError}` | Bytecode QuakeC v6, builtins puros e callbacks de mensagens |
| `rust/crates/qwgpu` | Vulkan: placa, memória, recursos, comandos e imagens da janela |
| `qwcore::client::{mouse, pacing, sound}` | Movimento e aceleração do mouse, ritmo dos quadros e mixer, sem sistema operacional |
| `rust/crates/qwplatform` | Janela, teclado, mouse, aparelho de som e relógio do quadro, sobre SDL 3 |
| `tools/compat/` | Adapters C++, corpora sintéticos e comparação diferencial |
| `.github/workflows/rust.yml` | fmt, Clippy, testes e release em Windows/Linux; comparação diferencial no Linux |

Dados de texto Quake são `Vec<u8>`, não UTF-8: nomes podem conter bytes arbitrários. O leitor empresta o buffer; leituras fixas inválidas não avançam, strings sem NUL consomem o restante e falham. `take`/`seek` validam limites; floats preservam os bits.

`Parser::parse` recebe payload sem cabeçalho netchan e emite eventos em ordem. Erros são explícitos; estado/eventos de mensagens anteriores já decodificadas podem ter sido publicados. O consumidor deve descartar o pacote que falhou. Não executar `Stufftext` arbitrário: só cues locais permitidos são traduzidos em eventos próprios.

## Integração das próximas etapas

### Etapa 07: demos e reprodução headless

`demo/` acrescenta QWD tipado (reader/writer), filtro incremental de comandos, gravação filtrada, limites MVD/gzip, relógios KTX, playback QWD/MVD/QTV e agregação de momentos.

| API | Contrato |
|---|---|
| `qwd::{QwdReader, QwdWriter, Record, Kind}` | Fontes/sinks genéricos `Read`/`Write`, caminhos `Path`, layout little-endian incluindo padding e viewangles; pacotes de até 65.536 bytes; erros de I/O propagados |
| `stuff_filter::StuffFilter` | Acumula comandos fragmentados; preserva separadores/aspas/comentários; remove `packet` e nomes com `$`; overflow de 8 KiB invalida a gravação |
| `recording::record_packet` | Decodifica uma vez, aplica filtro, remove downloads, preserva header e demais bytes; callbacks recebem parser/evento entre mensagens; caller fornece outgoing sequence/frame history |
| `mvd::{probe, gunzip}` | Identifica somente registros completos, tipos dirigidos/máscara e dem_set; gzip usa `miniz_oxide` existente, limite de tamanho/expansão da referência |
| `player::DemoPlayer` | Arquivo QWD/MVD, bytes em memória ou QTV; pause, clock, `next_time`, length, seek e busca por `StatusSearch` |
| `item_clock::ItemClock` | Timers/taken/drop/bp/expire KTX, histórico limitado e ordenação de itens de volta |
| `moments::{MomentFinder, read_obituary}` | Powerups, sequências de frags, pickups, posições e os 74 padrões de mortes da referência |
| `player::demo_moments` | Varre a demo em passos de 0,25 s, respeita cancelamento e reúne eventos/posições para a timeline |

`Parser::parse_one` aplica um comando por vez. Assim `fullserverinfo`, mudanças de mapa e timers são processados antes de ler o próximo comando do mesmo pacote. A API `parse` anterior continua consumindo o pacote inteiro.

O player mantém stats por destinatário no MVD e suprime prints de outros jogadores e cópias repetidas no mesmo instante. Hidden damage, usuários QTV e estatísticas de armas ficam em `DemoPlayer::{damage_done, qtv_users, weapon_stats}`. `parser` expõe estado de mundo; `items` expõe timers. Os prints são normalizados como na referência.

QTV aguarda registros completos, compensa deriva em até 5% (ou 4× com atraso acima de 5 s), espera o buffer escolhido, drena dados finais após EOF e termina no fim da partida. Compaction remove bytes já consumidos acima de 1 MiB. Arquivos MVD carregam/descomprimem em worker: `arriving()` é a consulta sem bloqueio; `advance` e `length` aguardam o carregamento se chamados antes de terminar. MVD em memória compartilha o buffer com a origem de seek, evitando duplicar a demo inteira.

Seek de arquivo/bytes recria o estado e reproduz desde o começo; deve ser executado fora do render thread para demos longas. Não há seek/busca acelerada de QTV ao vivo. `seek_status` reutiliza `client::script::StatusSearch` e avança até o próximo registro sem pular estados menores que 1 ms.

Validação local: 79 testes, fmt/Clippy sem avisos e release. O diferencial tem 138 checks de snapshots QWD/MVD/gzip/QTV, bytes de gravação, filtros, timers, mortes e momentos. Os testes adicionais cobrem truncamentos, falha de escrita, caminhos Unicode, pause/seek, destinatários MVD, hidden damage e QTV TCP incremental local. O CI executa os testes em Windows/Linux e o diferencial C++ no Linux.

```sh
# Dentro de rust/: executável headless, sem janela nem dados Quake
cargo run -p qwnext --release -- --demo /caminho/arquivo.mvd
cargo build -p qwcore --examples --locked
# Na raiz (ajustar build e remover .exe no Linux)
cmake --build build/win --target qwnext-demo-reference --parallel 4
python tools/compat/check_demo.py --reference build/win/qwnext-demo-reference.exe --candidate rust/target/debug/examples/demo.exe
```

Limites explícitos: registros QWD com timestamps não finitos e clock steps inválidos retornam erro; arquivos MVD têm limite de 1 GiB. A duração MVD considera registros completos; o C++ pode contar o header de um último registro cortado. Gzip danificado volta como bytes originais, como no C++; CRC do gzip não é validado por esse helper. O filtro segue `cl_curlybraces 0`, mesma limitação da referência. O erro de arquivo/scan é um `Result`, em vez de um player inválido ou uma timeline parcial silenciosa. Não foram usadas demos comerciais/servidores públicos nem medidos FPS ou latência de jogo.

### Etapa 08: colisão e movimento

`world::collision` e `world::pmove` portam `src/world/pmove.cpp`. Não dependem de janela, rede nem Vulkan.

| API | Contrato |
|---|---|
| `collision::Collision::load(&[u8])` | Lê as cascas de colisão de BSP29, BSP2 e 2PSB. Índices, lumps e laços são conferidos na carga; depois disso nenhuma consulta falha |
| `Collision::{trace, trace_line}` | Caminho da caixa do jogador e de um ponto entre os `Physent`; `Trace::ent` diz quem parou o movimento |
| `Collision::{point_contents, point_contents_of, hull1_solid, ambient, bounds}` | Conteúdo de um ponto, caixa dentro de sólido, som ambiente e caixa de um modelo |
| `pmove::player_move` | Estado + comando + mapa → novo estado. Acima de 50 ms o comando é dividido ao meio, como no C++ |
| `pmove::spectator_move` | Voo livre do espectador |
| `pmove::Movevars` | `From<[f32; 10]>` recebe os dez valores de `svc_serverdata`; os `pm_*` do serverinfo são campos à parte |

`ents[0]` tem de ser o mundo. Um modelo que o mapa não tem não para ninguém. Diferença deliberada: um comando com mais de 1.000 ms, ou cujo tempo não é um número, não move nada (no C++ um tempo infinito se dividiria para sempre; o protocolo manda no máximo 255).

Validação: 8 testes novos e `check_move.py`, que anda ao acaso em mapas de caixas (três formatos, seco, água, slime e lava) e em 150 cópias danificadas, com elevadores, outro jogador e todas as combinações de `pm_*`. Cada passo compara os bits de posição, velocidade e estado. Com mapas locais (dm2, dm3, dm4, dm6, e1m2, e1m5, e4m3, aerowalk e outros), 1.818.895 linhas iguais. Seno e cosseno vêm da biblioteca do sistema: no Windows a referência precisa ser compilada com o MSVC (`cl /std:c++20 /O2 /EHsc /DNDEBUG /Isrc tools/compat/move.cpp src/world/pmove.cpp`); a do MinGW difere no último bit. A posição do espectador é comparada com uma casa decimal, porque `std::hypot` de três números muda entre bibliotecas.

```sh
python tools/compat/check_move.py --reference move.exe --candidate rust/target/release/examples/move.exe --map /caminho/dm3.bsp
```

### Etapa 10: predição, comandos e suavização

Três módulos de `client`, sem socket, relógio nem janela: quem chama diz a hora e entrega os pacotes.

| API | Contrato |
|---|---|
| `commands::Commands` | Porta `setCmd`, `sendMove` e `turnSent` de `live.cpp`. `set` guarda o que o jogador faz; `write_move` escreve `clc_move` com os três últimos comandos e o checksum; `turned` gira o que já saiu quando o servidor nos vira; `pending` entrega à predição o que falta responder |
| `prediction::{Solids, movevars, pmove_state, pmove_cmd}` | O que o servidor disse, na forma que `world::pmove` usa |
| `prediction::predict_own` | Estado do servidor + comandos sem resposta → onde estamos |
| `prediction::SafeStrafe` | A contagem de `sv_safestrafe` do MVDSV |
| `motion::Motion` | Onde cada jogador e entidade aparece em cada quadro: relógio do pacote sem o tremor da rede, compensação de lag, caminho com colisão para os outros, correções que somem aos poucos |
| `motion::{OwnView, Stairs, add_players}` | O nosso olho: predição, elevador, escada e correção |

Por quadro, a ordem é `Motion::frame`, `OwnView::frame`, `Motion::place`. Números do servidor fora do esperado (NaN, índices negativos, sequências que dão a volta) não causam pânico.

Ficam para outras etapas: blocos de `nextdl`, `clc_tmove` e `clc_delta` do mesmo pacote (sessão online, 18 e 21), a alteração de um comando pelo módulo CSQC e `ezpredict` (armas e projéteis previstos), que dependem do host da etapa 15. `SentMove::msec` já leva a duração própria de cada comando.

Validação: 9 testes (`tests/prediction.rs`) e `check_motion.py`, com 24 partidas inventadas: perda e atraso de pacotes, empurrões, teleportes, elevador, pausa, demo MVD e todas as opções de `cl_predict_*`. São 41.514 linhas iguais às do C++ até a quarta casa decimal; a tolerância é de 0,02, porque `exp` muda entre bibliotecas.

```sh
python tools/compat/check_motion.py --reference qwnext-motion-reference --candidate rust/target/release/examples/motion.exe
```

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

### Etapa 09 — Máquina virtual QuakeC

`qwcore::csqc` executa os opcodes 0 a 65 do bytecode v6 de `csprogs.dat`. A referência é `src/csqc/{vm,module,builtins}.cpp`. O interpretador e os builtins puros dispensam janela, rede e estado global do processo.

| API | Contrato |
|---|---|
| `Vm::<H>::new(bytes)` | Confere cabeçalho de 60 bytes, seis seções little-endian, funções, parâmetros, locais e definições. Aceita seções sobrepostas dentro do arquivo. Como no C++, nomes inválidos viram nomes vazios, definições sem nome ou de tipo desconhecido são ignoradas e a primeira definição de cada nome prevalece. |
| `function`, `global`, `field` | Buscas por bytes. Ausência devolve 0 para função e −1 para global ou campo. `globals_with_prefix` segue a ordem dos nomes. `global_type` dá preferência ao vetor sobre seu componente x. |
| `i/f/v/s`, `set_i/set_f/set_v/set_s` | Cada palavra tem 32 bits. Inteiros e floats compartilham os mesmos bits. Vetores ocupam três palavras. `globals()` inclui duas palavras extras zeradas na carga para vetores no último índice. Strings do arquivo usam deslocamentos em bytes e as temporárias usam identificadores negativos. |
| `builtin`, `named_builtin`, `add_pure_builtins` | Registro por número positivo ou por nome não vazio sem NUL para funções declaradas como #0. O callback recebe a VM, o contexto com `host: &mut H` e o número. Pode chamar a VM de novo com o mesmo contexto. `on_state` permite substituir a atualização de `frame`, `think` e `nextthink`. |
| `call(&mut Context::new(&mut host), função, argc)` | Escrever argumentos em `arg(0)` a `arg(7)` antes da chamada e ler o resultado em `RETURN` (palavras 1 a 3). Locais são restaurados no retorno normal. Um `VmError` pode deixar alterações parciais. Descartar a execução que falhou. |
| `spawn`, `remove`, `alive`, `ei/ef/ev` e respectivos setters | A entidade 0 é o mundo. Remoção zera campos e a reutilização segue a ordem de remoção. A API do host lê zero e ignora escritas em campos negativos. O bytecode valida campos, ponteiros, globais, strings e saltos no momento do uso. |
| `Module::new(bytes, host)` | Instala os builtins puros, o vínculo de entidades e as leituras #360–368. Registrar os demais em `module.vm` antes de `start()`. Só durante `CSQC_Init` e `CSQC_WorldLoaded` o módulo habilita escrita por ponteiro no mundo. `run` devolve falso para callback ausente ou falha. A primeira falha da VM fica em `error()`, dispara `on_error` uma vez e desativa o módulo. |

`Module` implementa `proto::svc::GameStream`. O parser informa `FTE_FLOAT_COORDS` por `set_float_coords` antes das leituras, com implementação padrão vazia para os demais consumidores. `entity_of` traduz o número do servidor para o índice local. Uma leitura curta gera `ProtocolError` após o callback sem desativar a VM. Se uma entidade temporária for recusada ou faltar conteúdo, o leitor volta ao início para o parser comum. Ler fora de uma mensagem é erro da VM.

**Limites.** De 28 a 65.536 globais, de 1 a 65.536 palavras por entidade, até 4.096 entidades contando o mundo, oito parâmetros de até três palavras e 64 níveis de bytecode. A API também limita a 64 as reentradas do host, inclusive entre builtins sem quadro QuakeC. A chamada externa compartilha 10 milhões de instruções com as internas. O limite de 64 MiB cobre o conteúdo de strings temporárias, sem incluir metadados, arquivo ou campos de entidades. Após uma chamada externa bem-sucedida, a coleta ocorre acima de 4.096 strings ou do dobro das sobreviventes da última coleta, o que for maior. Qualquer palavra global ou de entidade que coincida com um identificador mantém o texto vivo. Tokenização limitada a 128 itens. O formatador limita largura e precisão a 200 e só inicia outra conversão abaixo de 65.536 bytes de saída.

**Diferenças e escopo.** O builtin #7 usa estado por VM, inicializado como `srand(1)` do CRT do Windows ou da glibc no Linux GNU. Não acompanha outros usos de `rand()` do processo C++. Diagnósticos apresentam bytes inválidos em UTF-8 com substituição. O texto do jogo permanece em bytes. O host de cena, entrada, áudio e demais builtins do cliente fica na etapa 15.

#### ABI do servidor para as etapas 19 e 20

- O alvo local usa MVDSV com `USE_PR2` (`CMakeLists.txt`, `src/server/host.c`). `tools/build-server.sh` instala o KTX como `qwprogs.*` e `tools/server.cfg` seleciona `sv_progtype 1`. O [roteiro de testes](testes.md) usa a biblioteca nativa `qwprogs.so` e exige o `csprogs.dat` da mesma compilação para o formato das mensagens. A biblioteca nativa tem sua própria interface de chamadas ao motor e não entra no carregador v6.
- Para um servidor QuakeC clássico, reaproveitar a execução v6 e conferir o CRC e o layout de globais e campos de sistema exigidos pelo servidor. O cliente ignora o CRC do cabeçalho e procura símbolos por nome. O servidor precisa dos pontos de entrada de mapa, conexão, simulação e física, com sua própria tabela de builtins, em vez dos callbacks `CSQC_*` e leitores de mensagens.
- No CSQC uma entidade é um índice local, o ponteiro é um índice de palavra no vetor de campos, e `self` e `entnum` ligam atualizações de rede. Conferir a representação de referências e deslocamentos de edicts do servidor, reserva dos slots de clientes, vida útil das strings, escrita no mundo durante a carga e agendamento de `STATE`. Os fontes externos do MVDSV não estão neste worktree. Layouts, números de chamadas e limites específicos do servidor ainda não foram validados nem implementados.

#### Evidência local da etapa 09

No Windows, `cargo fmt --all --check`, Clippy do workspace com todos os alvos e avisos como erros e os 88 testes do workspace passaram. Os oito testes da VM incluem o limite de strings, coleta por raízes, recursão, orçamento, locais, reentrada, truncamentos e integração com o parser. O diferencial comparou 252 casos com MinGW, incluindo `tests/csqc/host.dat` com e sem substituto para `setmodel`, cópias danificadas, módulos sintéticos, retornos, globais, campos, textos, consumo de mensagens e erros. O alvo CMake `qwnext-vm-reference` está no fluxo Linux. Linux e KTX de produção não foram executados localmente.

```sh
# Em rust/
cargo build -p qwcore --example vm --locked --offline -j 4
# Na raiz, com MinGW no PATH e build/ existente
g++ -std=c++20 -O2 -Isrc -DNDEBUG tools/compat/vm.cpp src/csqc/vm.cpp src/csqc/module.cpp src/csqc/builtins.cpp -o build/qwnext-vm-reference.exe
python tools/compat/check_vm.py --reference build/qwnext-vm-reference.exe --candidate rust/target/debug/examples/vm.exe
```

### Etapa 11 — Backend Vulkan

Crate `qwgpu`, equivalente à metade de recursos de `src/render/renderer.cpp`. Não sabe o que é um mapa ou um modelo: a cena (13), a interface (14) e os efeitos (16) desenham por ela. O `unsafe` fica aqui (e, em poucas linhas, em `qwplatform`), um bloco por motivo escrito; o renderizador acima não precisa de nenhum.

| Contrato | O que garante |
|---|---|
| `Gpu::new(GpuOptions)` | Vulkan 1.3 com dynamic rendering, synchronization2 e timeline semaphore; escolhe a placa pedida, depois a dedicada, depois a integrada. Sem placa que sirva, o erro lista as que viu |
| `Buffer`, `HostBuffer`, `Image`, `Sampler`, `Bindings`, `Pipeline` | Clones são o mesmo recurso. Podem ser soltos logo depois de gravar o comando que os usa: só são destruídos quando nenhuma gravação começada antes disso está aberta ou na placa |
| `Life` | O que vive junto divide memória. Blocos de 8 a 64 MB; os que um mapa larga esperam 2 s pelo próximo antes de voltar ao driver |
| `Uploads` | Cópias de qualquer thread, com níveis prontos (BC7) ou feitos pela placa. O que foi enviado vale para tudo o que for enviado depois |
| `Commands`, `Drawing` | Transições por uso (`Use`), passes com amostras, cópias e compute. Um desenho sem pipeline, conjuntos, constantes ou vértices que cheguem é recusado antes do driver |
| `Window`, `Frame` | Três quadros à frente, `Pace::{Vsync, TearFree, Free}`, mudança de tamanho, minimizar e desistir de um quadro |

Nenhuma espera é eterna: sem resposta em 10 s a placa é dada como perdida, o erro chega a quem chamou e nada mais é destruído (liberar o que ela ainda lê seria pior). Os shaders e os números dos índices são nossos e são tidos como certos; índices de mapas e modelos são conferidos na carga (etapa 04).

Dependência nova: `ash` 0.38 (MIT/Apache-2.0), só as funções e tipos do Vulkan, sem camada própria. `wgpu` e `vulkano` ficariam no caminho do controle de quadros e memória que o C++ já tem.

Ficam para depois, onde são usados: anti-lag e medição do tempo da placa (13, com a cena que eles medem), sombreamento variável e FSR/DLSS (16). O C++ apresenta a imagem em outra thread; aqui ainda é na de quem chama, para medir antes.

Testes em `tests/gpu.rs`, todos sob as camadas de validação com sincronização, e qualquer mensagem reprova: cena mínima com profundidade e 4 amostras lida de volta em vários tamanhos, compute, níveis, cubos, volumes e BC7, três threads carregando enquanto se desenha, recusas, e janela sem tela (`VK_EXT_headless_surface`) que muda de tamanho e de ritmo. Sem Vulkan avisam e passam; com `QWNEXT_REQUIRE_GPU=1`, como no CI, reprovam. Os shaders compilados ficam ao lado do texto; `tests/shaders/build.sh` os refaz.

### Etapa 12 — Janela, entrada, som e ritmo

A parte que é conta está em `qwcore::client`; a que fala com o sistema, na crate `qwplatform`.

| Contrato | O que garante |
|---|---|
| `mouse::{Mouse, MouseRate, side_of}` | `m_filter`, todas as curvas de `m_accel*`, a taxa real do mouse e `cl_socd` |
| `pacing::{smooth_fps, variable_fps, next_due}` | Limites que combinam com a tela; um quadro atrasado não empurra os seguintes |
| `sound::{Mixer, load_wav, temp_event_sound}` | 64 vozes, sons fixos do mapa, vento e água; `mix` não pede memória |
| `Platform` | Uma por programa, na thread principal. `next_event` nunca espera. Com `unattended`, a janela não toma o foco e ignora teclado e mouse de quem usa o PC; testes usam `push` |
| `Event` | Teclas com o nome do Quake, botões na ordem do Quake, e a hora em que o sistema viu cada um, no relógio de `now()` |
| `Screen` | Tela cheia com modo próprio, monitor, sem moldura, segurar o mouse, cursor nosso, escrita de texto e a superfície para `qwgpu::Window` |
| `Speaker` | Toca um `Arc<Mutex<Mixer>>` na thread de som do SDL. Quem segura o mixer solta logo: o som espera por ele |
| `wait_until`, `hold_system_keys`, `set_priority` | Espera exata até a hora do quadro; teclas Windows seguradas sem perder Alt+Tab; prioridade (só no Windows) |

Dependências novas: `sdl3` 0.24 (MIT, com SDL 3.4 Zlib compilado junto), o mesmo SDL do cliente C++, para que teclado, mouse e som se comportem igual; `winit` mais `cpal` seriam dois pacotes com outro comportamento. O SDL entra no programa nos dois sistemas: nenhuma DLL acompanha, e no Linux ele abre X11, Wayland, PipeWire ou ALSA em tempo de execução. Compilar exige CMake e, no Linux, os cabeçalhos listados em `.github/workflows/rust.yml`. `windows-sys` 0.61 (MIT/Apache-2.0) só para as teclas Windows e a prioridade.

Diferença deliberada: um expoente absurdo em `m_accel_power` faz o C++ devolver infinito ou NaN para a mira; aqui o quadro fica sem aceleração.

Ficam para a aplicação (22): registrar links `qw://` e escolher arquivos numa janela do sistema.

Evidência: `tools/compat/input.cpp` e `check_input.py` comparam 34.608 linhas de mouse, ritmo, WAV e mixer com o C++ (11 delas são os valores absurdos recusados). `tests/device.rs` toca pelo aparelho mudo do SDL nas três taxas e confere pausa e espera. O exemplo `window` abre uma janela de verdade com `qwgpu`; no CI do Linux, `check_window.py` aperta 16 teclas, move o mouse, clica, gira a roda e muda o tamanho. Medido numa RX 6800 XT a 500 quadros por segundo: 3 pedidos de memória dos eventos e do som e 2 do desenho em 1.349 quadros.

### Atualização das etapas 03 a 07 com o C++ 0.1.11

As partes já portadas foram escritas contra `18d5acf`; o C++ seguiu. Entrou o que mudou nelas:

- nomes sem os códigos de cor (`proto::plain_name`), também no navegador de servidores e nas demos;
- QWD com comandos de 40 bytes: `QwdReader` decide no primeiro comando e não precisa voltar no arquivo;
- `Usercmd::msec` (-1 usa o intervalo do envio), `Parser::all_models` e `Parser::read_team_info` (`//tinfo`);
- `world::bsp::Sight`: o que um BSP2 mostra de cada ponto, com árvore e listas conferidas na carga;
- normais de modelos abertos calculadas em torno do meio de cada pose;
- `demo::moments::tally_of`, terceiro pacote de arte e `fs::utf8_path`;
- opções novas da cfg, teclas da transmissão, e números que não são finitos lidos como no C++;
- `if ... =~` com padrões. O motor é próprio (`client/pattern.rs`): trabalha em bytes, com texto de até 512 e padrão de até 128, e o tempo é limitado mesmo com padrões que travam um motor comum. Referências como `\1` não existem: a condição vale falso.

Ficam para as etapas delas: `demo/mvdz`, `net/https` e `net/signin`.

Evidência: as comparações de protocolo, assets, cfg, rede e demos foram ampliadas com esses casos e batem com o C++.

### Etapa 13 — Cena, mapa, modelos e materiais

Três partes, cada uma comparada com o C++:

- **Cena** (`qwcore::client::{scene, particles, effects, camera}`, `qwcore::world::sky`): do estado do protocolo às entidades
  visíveis, luzes, partículas e câmera. `tools/compat/check_scene.py`: 118.331 linhas idênticas até o último dígito.
- **Arte** (`qwcore::client::{arsenal, art, looks, texcache}`, `qwcore::world::textures`): qual arquivo vale para cada modelo
  e textura, skins, cores dos jogadores, caixas, itens simples, texturas BC7 guardadas em disco e a preparação de um mapa
  (`Art::prepare`) em várias threads. `tools/compat/check_art.py`: 44 linhas (resumos dos dados) idênticas.
- **Desenho** (`qwrender`): `Renderer` recebe `World`, `Model` e imagens já na placa, um `Look` (tudo o que as opções mudam) e
  uma `View`. Não conhece arquivos nem cvars. `Assets` é a ponte: `begin` carrega um mapa em threads enquanto os quadros
  seguem, `step` recebe o que ficou pronto, `resolve` transforma a cena em entidades, `animate`/`relight` cuidam dos estilos de
  luz e `wear` troca só os modelos no mesmo mapa.

Contratos:

- Um carregamento abandonado para sozinho; o que ele ainda entregar é descartado pelo número do carregamento.
- O que o mapa seguinte também usa continua na placa, se a arte é a mesma.
- Um modelo que ninguém anunciou é lido em outra thread e fica fora da cena até chegar; a arma na mão mantém o visual anterior.
- Os shaders são os do C++, compilados por `qwrender/shaders/build.sh`; um teste compara o SHA-1 de cada fonte em `src/render`
  e falha quando alguém muda um shader sem recompilar.
- As pastas do próprio jogador (`id1`, `qw`, `qwnext`) podem ter atalhos para fora; a pasta de um mod, cujo nome vem do
  servidor, não pode.

Evidência: `tools/compat/check_view.py` desenha 20 vistas com o `qwnext-view` do C++ e com o exemplo `view` (paredes, céu,
líquidos, água própria, cáusticas, contraste, amostras, modelos, arte remaster e competitiva, cinco momentos de uma partida
gravada). Em 19 menos de 0,001% dos pontos difere; o céu com volume difere em 3,4%, porque o C++ o calcula uma vez a cada 2x2
pontos. Precisa dos PAKs e de uma placa, portanto não roda na CI; lá, `qwrender/tests` desenha uma sala inventada no lavapipe com
as camadas de validação. Com os arquivos do jogo:

```sh
python tools/compat/check_view.py --reference qwnext-view --candidate rust/target/release/examples/view \
  --basedir PASTA --art PASTA_COM_ARTE --demo PARTIDA.mvd
QWNEXT_GAME=PASTA cargo test -p qwrender -- --ignored
```

Refração, partículas na tela, bloom, FXAA e FSR estão na etapa 16; o museu e suas placas ficam para a 18.

### Etapa 14 — Interface e fontes

**Decisão:** o RmlUi 6.3 e o FreeType continuam, atrás de uma fronteira pequena em C. As páginas do menu e da HUD (RML/RCSS)
são as mesmas do cliente C++ e um motor de páginas próprio seria outro projeto. O C++ que resta está em
`rust/crates/qwui/native/ui.cpp` e em `src/ui/charset.cpp` (letras do Quake como fonte, dividido com o cliente C++). O CMake baixa
as duas bibliotecas por versão e SHA-256; em Rust, o único módulo com `unsafe` é `qwui::native`.

- `qwui::Ui`: páginas (`open`, `show`, `close`), dados (`model`, `set`, `get`), mouse, rolagem, classes e estilos por seletor,
  fontes e charsets. Uma por vez no programa, numa só thread.
- `Value` é uma árvore (número, texto, lista, grupo): as telas não registram tipos no C++. Um valor repetido não custa nada.
- `Event` diz o que o jogador fez; `Host` dá arquivos, imagens e traduções.
- `render` devolve um `Overlay` (triângulos) e as imagens novas ou que saíram. Nada ali conhece Vulkan.
- `qwrender::Flats` guarda essas imagens e desenha o `Overlay` sobre o quadro, com os shaders `ui.vert` e `ui.frag` do C++.
- `qwcore::ui::{tint, words}`: cor do menu, tamanho das letras e as marcas de nome e de maiúsculas das traduções.

Evidência: `tools/compat/check_ui.py` desenha as 24 páginas de `ui/` nos dois clientes, em 1920x1080, e todas saem iguais, letras
incluídas. As páginas aparecem sem os dados do jogo, que chegam com a etapa 17, e sem animações, que seguem o relógio. Na CI,
`qwui/tests/pages.rs` faz uma página viver: lista, clique, caixa marcada, tradução, charset, rolagem e fechamento.

```sh
python tools/compat/check_ui.py --reference qwnext-view --candidate rust/target/release/examples/view --basedir PASTA
```

Fica para a etapa 17: modelos 3D dentro das páginas (profundidade no `Overlay`), imagens lidas antes em outra thread e o texto
desenhado sem página (`font.cpp`).

### Etapa 16 — Iluminação, efeitos e pós-processamento

`Renderer::screen(tamanho, Post, bloom)` cria uma `Screen`, dona de todas as imagens intermediárias; `Screen::render` grava o
quadro inteiro e devolve a imagem pronta para o HUD. `Post` corresponde às opções `renderscale` (25 a 200), `r_fsr` (0 a 3),
`vid_framebuffer_fxaa`, `r_bloom_tonemap` e `r_msaa`. `Look` leva o que muda sem recriar nada: bloom, refração, água, contornos.

Ordem de um quadro: mapa e modelos, água (com refração ela lê uma cópia do que já foi desenhado), partículas clássicas,
partículas novas, bloom, e então FSR 2 (quando vale) ou FXAA, FSR 1 e ampliação.

Contratos:

- Um efeito desligado não cria imagem nem pipeline. Mudar tamanho, `Post` ou ligar e desligar o bloom pede outra `Screen`.
- `render` recebe de uma a quatro câmeras; com mais de uma, `SplitLook` diz como a tela se divide. O FSR 2 só vale com uma.
- As partículas novas ficam num anel de 32.768 na memória da placa: só as que nasceram no quadro são escritas, e um lugar só é
  reusado quando nenhum quadro em andamento o lê. Sobrando partículas, as novas são descartadas, nunca as que já aparecem.
- `screenshot` copia a imagem final para memória legível; serve para capturas e para os testes.

**FSR 2.** O código da AMD é o mesmo do cliente C++ (`src/render/fsr2`), compilado por `qwgpu/build.rs` com CMake quando existe o
Vulkan SDK (`VULKAN_SDK`). Sem ele o crate compila igual, e `r_fsr 2` e `3` passam para o FSR 1. `Screen::temporal_active` diz
qual dos dois está valendo. Os pacotes oficiais (etapa 22) precisam ser feitos com o SDK.

**DLSS fica de fora.** No cliente C++ ele só existe num build à parte (`QWNEXT_STREAMLINE`), porque a biblioteca da NVIDIA é
fechada e não entra neste repositório. Aqui `r_fsr 3` vale como 2, o que o C++ também faz onde não há DLSS.

Evidência: `tools/compat/check_view.py` passou a desenhar 42 vistas, e todas ficam dentro do limite. As 22 novas cobrem bloom,
escalas de 50, 67 e 150%, FSR 1, FSR 2 depois de 24 quadros (também virando a câmera), refração, sombras, chamas e cada efeito de
tiro, no estilo clássico e no novo: a maior diferença entre elas é de 0,2% dos pontos. Na CI, `tools/compat/post.cpp` e o exemplo
`post` comparam os tamanhos e a sequência de deslocamentos do FSR 2 (8.624 linhas iguais), e `qwrender/tests/world.rs` desenha
cada combinação com as camadas de validação. Com `QWNEXT_REQUIRE_TEMPORAL=1` o teste falha se o FSR 2 não estiver valendo.

### Etapa 17 — Telas, HUDs, temas e minimapa (em andamento)

Entregue:

- `qwui::screens::Screens`: as cinco páginas (menu, HUD, console, visualizador e editor de HUD) ligadas aos dados, nos cinco temas e nos
  dois idiomas. O cliente recebe os pedidos por `Client::request`; nada é aberto fora do programa.
- Opções: `screens/choices.rs` é a tabela (linhas, seções, ajuda e ações de tecla), `screens/rows.rs` monta cada linha e
  `screens/options.rs` a põe na página, mudando só o que mudou. `Screens::kit` (`Kit`) diz o que o PC e a pasta do jogo têm: resoluções,
  monitores, placas, skins, miras, céus, pacotes de textura, charsets, armas e níveis. Chame `options` até dez vezes por segundo com a
  página aberta e `release` quando o botão do mouse sobe.
- `script_defaults` agora tem as 1.925 variáveis do cliente em C++ (`client/defaults.txt`), e não 83: as outras eram perdidas ao ler uma cfg
  sem `set`. O tema e o HUD iniciais e os rulesets `smackdrive` e `mtfl` também estavam diferentes.
- Uma cfg com as letras próprias do Quake (bytes que não são UTF-8) era lida como vazia. Agora elas viram U+E0xx na memória, como no
  ezQuake, e voltam ao arquivo como eram.

Conferência: `tools/compat/check_screens.py` compara cada linha, botão e comando com o próprio `screens.cpp` (alvo
`qwnext-screens-reference`), com configurações sorteadas, buscas, inglês e português: 792 páginas e 26.386 linhas iguais. Precisa de placa de
vídeo, por isso roda no PC e não no CI. `crates/qwui/tests/screens.rs` abre todas as páginas e clica e arrasta de verdade.

Falta: lista de mapas da Home, páginas da League e do Speed Jump, avisos de versão, atualização e download, página do editor de HUD,
console e fontes com charset, teclado do menu de palavras do tema Clássico, sons do menu, modelos 3D nas páginas e `check_ui.py` em todas.

### Etapa 20 — Regras do KTX e bots

O KTX de verdade (`qwprogs.dll` ou `qwprogs.so`) roda dentro de `qwserver`, com os bots dele, e a partida é a mesma do ezquakesv.

| Entrada | Contrato |
|---|---|
| `Server::<Module>::open(mapa, bsp, biblioteca, Setup)` | Carrega o módulo nativo (`dllEntry` e `vmMain`, interface 16 a 18) e monta o mapa. `Setup` traz os arquivos que o módulo e `exec` podem ler (`Vfs`), os comandos iniciais, a semente do sorteio e o que sobrou do mapa anterior. |
| `Server::close()` | Avisa as regras do fim do mapa e devolve `Kept` (variáveis e `localinfo`) para o próximo `open`. |
| `World::console(texto)` | Enfileira comandos do servidor, executados no quadro seguinte: `set`, `seta`, `echo`, `serverinfo`, `localinfo`, `exec`, `map`, `changelevel`, qualquer variável e os comandos das regras. Um comando desconhecido vira `Event::Command`, e o programa decide. Nada vai ao sistema operacional. |
| `Server::typed(entidade, linha)` | O que um jogador digitou: primeiro os comandos do servidor, depois os das regras, por fim conversa e `kill`. |
| `Cvars` | Variáveis em texto, sem distinguir maiúsculas. As regras só mudam as que existem, porque o KTX usa essa recusa para saber se uma variável existe. |

`native.rs` é o único lugar de `qwserver` com `unsafe`, e cada uso diz o que precisa valer. O módulo é código nativo e pode tudo o que o programa pode: só se abre um que o jogador instalou. Ele guarda o estado em variáveis próprias, então só um fica carregado por vez. Um erro durante uma chamada do módulo não atravessa o C: fica guardado e sai quando ele retorna. A dependência nova, `libloading`, abre a biblioteca nos dois sistemas.

Os bots andam a 77 quadros por segundo, depois da física. Um bot que esbarra em algo é ouvido outra vez (`blocked`) e pode trocar o comando, desde que o comando não tenha sido dividido por passar de 50 ms.

**Partida local.** O exemplo `local` é um servidor completo em 127.0.0.1; o QWNext em C++ entra nele com `--connect`.

```sh
cargo run -p qwserver --example local --locked --offline -j 4 -- C:/qwnext dm6 qwnext-ktx "set k_defmode ffa" "set k_fb_enabled 1"
# na raiz, contra o ezquakesv; sem --map usa um mapa de caixas criado na hora, com os caminhos dos bots
sh tools/build-server.sh build/ktx
python tools/compat/check_ktx.py --reference build/compat/qwnext-server-reference --candidate rust/target/debug/examples/server --ktx build/ktx/server/qwnext-ktx
```

**Evidência.** `check_ktx.py` roda o mesmo KTX no ezquakesv e em `qwserver`, com a mesma semente, e compara depois de cada passo todas as entidades, variáveis globais e sons: dois jogadores que andam, atiram e dão comandos, `ready` e até quatro bots. Diferença nenhuma é tolerada. Em 2 de janeiro de 2027, no Windows, 12 partidas de 1.500 passos em seis mapas oficiais (ffa, 1on1 e 2on2) coincidiram em 945.077 mudanças. O CI repete no Linux com o mapa de caixas. O QWNext 0.1.11 em C++ entrou no exemplo `local`, baixou as listas do KTX, chamou bots, ficou pronto e jogou.

**Limites.** As extensões nativas do ezquakesv (transparência por entidade, `SendEntity`, rastro do railgun) não são oferecidas, e o KTX segue sem elas. A escrita de arquivos é recusada, então o KTX não guarda recordes nem estatísticas. As armas na mão dos outros (vwep) não são enviadas aos clientes. `Vfs` não segue atalhos de pasta que saem do diretório do jogo.

### Etapa 21 — Downloads, arte e atualização

**Arquivos do servidor.** Conserve um `qwcore::client::download::Transfer` entre conexões. `start` devolve o comando `download`. Entregue cada `proto::svc::Download` a `on_message` com o número do pacote fora de banda, se houver, e o valor de `*version`. `Reply::command` dá o comando confiável. Em caso de erro FTE, envie o resultado de `cancel`. A cada pacote, `due(ms)` pede até 30 blocos de 1.024 bytes pelo canal não confiável, em rodízio, com nova tentativa após 1.000 ms. Blocos duplicados, antigos ou fora do intervalo não contam. MVDSV e EZQUAKE recebem `nextdl -1 100 N` no fim. Os demais recebem `stopdownload`.

O limite é de 64 MiB em memória. `complete` só entrega um BSP válido em `maps`, uma skin PCX de 296 × 194 em `skins` ou um MDL válido em `progs` (extensão ao conjunto de nomes do C++). Use `qwweb::save_asset` antes de confirmar o fim. Ele publica por renomeação em `base/jogo` e usa `qw` se o diretório do jogo for inválido ou reservado. O protocolo de jogo não fornece SHA-256.

**Web e arte.** As chamadas são bloqueantes para uso em uma thread de trabalho e devolvem `io::Result`. `Web::default()` usa `ureq` 3.6 com TLS e certificados do sistema e identifica o cliente apenas como `QWNext`. `request` faz GET ou POST JSON sem seguir redirecionamentos, com 10 s e 1 MiB para a resposta. As transferências aceitam até cinco redirecionamentos HTTPS. Somente os testes habilitam HTTP para uma porta específica de 127.0.0.1. Nenhuma busca executa programas externos.

Passe URLs de diretório terminadas em `/`. `Web::art` usa os tamanhos e hashes de `qwcore::fs::ART_PACKS`. `art_status` informa se há algum pacote, os bytes faltantes e o progresso em disco. A opção de reparo confere também o conteúdo instalado. Todos os novos pacotes passam por SHA-256 antes da publicação em `arte-v2`. O retorno do callback de progresso é `Action::Continue`, `Pause` (mantém o parcial) ou `Cancel` (remove o parcial atual). Chamar novamente retoma com `Range`. Uma resposta 206 deve cobrir exatamente o restante, uma 200 recomeça do zero. Três tentativas sem avanço encerram a transferência. A retomada de um parcial preexistente pode exigir espaço para uma cópia adicional, para evitar escrever por um link físico.

**Versões.** `Web::check` lê `update.txt` no Windows e `update-linux.txt` no Linux (64 KiB, 20 s). `parse_release` aceita os campos `version`, `file`, `sha256` em hexadecimal minúsculo, `size` opcional em bytes e `notes` de até 200 bytes. Versão e nome têm até 64 bytes. `newer_version` compara quatro números. `again` também oferece a mesma versão para reparo. `Release::fetch` verifica tamanho e SHA-256 com `sha2` antes da renomeação (1 GiB, 900 s por tentativa). `install` confere de novo o pacote, descarta a pasta externa e exige o executável da plataforma e arquivos em `qwnext/ui`. Lê ZIP simples armazenado ou deflate e tar.gz GNU com `miniz_oxide`, até 1 GiB descompactado. O pacote e o conteúdo descompactado podem coexistir em memória.

**Troca e recuperação.** O chamador precisa de acesso exclusivo à instalação. Fora o próprio programa, os arquivos de destino precisam estar desbloqueados. A preparação grava arquivos novos, cópias anteriores e um diário com checksum em `qwnext/update`, alternando as pastas `a` e `b`. A troca preserva `qwnext/configs`, deixa o executável por último e só termina quando o diário `pending` passa a `previous`. Uma falha tenta desfazer a troca imediatamente. `recover` repete a recuperação interrompida. `rollback` restaura a última versão e remove arquivos que ela não tinha.

O cliente verifica o diário antes de processar os argumentos. `--rollback` inicia a volta à versão anterior. O Windows não substitui um programa em execução, mas deixa renomeá-lo. Por isso o executável em uso vai para `qwnext/update/a` ou `b` com o final `.aside`, e o novo toma o lugar dele. Nenhum processo auxiliar é aberto. Depois da recuperação o programa se encerra e precisa ser aberto de novo.

Os nomes externos usam componentes ASCII de até 255 bytes. São recusados caminhos absolutos, travessia, unidades, fluxos alternativos, dispositivos do Windows, finais com ponto ou espaço, links simbólicos e pontos de nova análise. A verificação por componente pressupõe que outro processo não troque as pastas durante a operação. Os testes simulam interrupção do processo, sem garantia de persistência do diretório em queda de energia.

**Evidência local no Windows.** Formatação, Clippy com avisos proibidos e 141 testes do workspace passaram. Os 15 novos testes cobrem o protocolo, HTTP local, reparo, ZIP e tar.gz sintéticos, contenção, disco cheio simulado, arquivo bloqueado, 11 cortes na instalação e 5 na volta, inclusive a recuperação com o programa em execução. As 775 linhas de `qwnext-web-reference` e do exemplo `web` coincidiram para nomes, versões, hashes e prefixos de manifestos. O CI usa `tools/compat/check_assets.py --label web`. Linux, TLS externo, pacotes completos e integração com o menu ainda não foram exercitados.

### Etapa 15 — Módulo do servidor no cliente (CSQC)

`qwcore::client::csqc` roda na partida o módulo que o servidor oferece (`csprogs.dat`) ou, quando o servidor anuncia EZCSQC, o preditor próprio. O comportamento é o descrito em [`csqc.md`](csqc.md). Nada aqui conhece o renderizador: cena, tela e sons saem em listas.

| Entrada | Contrato |
|---|---|
| `Signon::announce`, `resolve`, `timeout`, `response` | O ciclo de vida: o que anunciar, achar o módulo por tamanho e checksum (cópia local ou um download), iniciar e dizer ao servidor `enablecsqc`, `disablecsqc` ou `ezcsqc_ready`. Falha ou 20 s sem progresso não impedem a entrada. `unload` e a troca de mapa descartam tudo. |
| `Live::with(parser, função)` | Acesso ao módulo em uso, que mora em `Parser::game`. O estado do parser é emprestado ao módulo durante a chamada e volta depois. |
| `packet`, `command`, `resent` | Cada pacote recebido, cada comando antes do envio (o módulo pode mudá-lo) e cada comando que o servidor virou. |
| `frame(Frame, motion, moves) -> &View` | Um quadro: vista, entidades, arma, luzes, rastros e o que desenhar na tela (`Draw`: texto, imagem, letra ou área). |
| `Host::sounds`, `Host::prints` | O que tocar e escrever. Quem chama esvazia as listas. |
| `EzPredictor` | Animação da arma, projéteis e raio próprios, com as regras que o servidor manda em `setup`. |

**O módulo não é confiável.** Laço sem fim, chamada profunda demais, ponteiro ou texto fora do lugar e excesso de memória desligam só o módulo, com o motivo em `Signon::error`; o jogo segue. Um número inválido que o módulo mesmo calculou (divisão por zero) conta como zero ao sair dele, sem desligá-lo, porque módulos reais fazem isso.

**Evidência.** `tools/compat/check_csqc_client.py` compara com o C++, palavra por palavra, todas as variáveis e entidades em volta de cada chamada, a vista, os sons e os efeitos: 31 programas montados pelo script, entre eles cinco sequências do EZCSQC, 1.046 momentos iguais. `--module` aceita módulos reais: no Windows, 39 versões do módulo do KTX guardadas por instalações locais coincidiram também, carregadas, com comandos e quadros. O CI repete os programas montados.

**Falta.** Ligar as listas à tela (17), à janela e ao som de uma partida ao vivo (18). O módulo em demos não roda, como no C++.

### Etapa 19 — Servidor local em Rust

`qwserver` depende de `qwcore` e de `libloading` (etapa 20). Os exemplos executam a simulação e o protocolo em Rust, sem iniciar outro servidor. A integração com o comando `map` do cliente C++ continua como antes. O comportamento é o do ezquakesv, conferido passo a passo contra ele próprio (ver adiante).

| Entrada | Contrato |
|---|---|
| `Server::spawn(map, bsp, progs)` | Nome sem extensão, bytes do BSP e QuakeC v6. Carrega colisão, visibilidade e entidades, chama as funções de criação, executa dois quadros de 100 ms e monta as baselines. O mundo ocupa o índice 0 e os jogadores ocupam 1 a 32. |
| `Server::frame(dt)` | Recebe segundos decorridos em `f64`. Acumula intervalos inferiores a 13 ms e limita a física de cada chamada a 100 ms. Não abre arquivos nem sockets. |
| `Server::enter(entidade, nome)` | Um jogador entra: corpo novo e as funções `SetNewParms`, `ClientConnect` e `PutClientInServer`. |
| `Server::view(entidade, sequência, anterior)` | Os bytes do próximo pacote desse jogador e o quadro que servirá de base para as diferenças. Inclui dano, ângulo imposto, jogadores, objetos e o que foi ouvido. Os números da barra de status que mudaram saem por `take_reliable`. |
| `Server::packet(entidade, comandos)` | Os comandos de um pacote, com uma só chamada de `PlayerPostThink`. Aplica `SafeStrafe`, divide comandos acima de 50 ms e usa `world::pmove::server_move`. O caminho de rede verifica o checksum do mapa no primeiro `prespawn`, o checksum de cada movimento e o tempo disponível para o jogador. |
| `Host::new(server)`, `receive(addr, bytes)`, `frame(dt)` | Processa datagramas completos. Retorna uma resposta opcional para o remetente. Pacotes repetidos são descartados. Uma mensagem inválida de um cliente identificado pode encerrar aquela sessão. Com o host, avance o tempo por `Host::frame`. |
| `Host::poll(socket)` | Consome até 64 datagramas sem bloquear. O exemplo usa `UdpSocket::bind_loopback(0)` e imprime a porta atribuída em 127.0.0.1. |
| `Host::allow_download(caminho, dados)` | O aplicativo publica explicitamente cada arquivo. Aceita até 16 MiB por arquivo, em `maps/`, `sound/`, `progs/` ou `skins/`, com extensão BSP, WAV, MDL, SPR ou PCX. Envia até 768 bytes por bloco. Um pedido não abre arquivos no disco. |

O estado de `World` inclui precaches, estilos de luz, informações do servidor e dos clientes, buffers de entrada e baselines. O chamador consome `events` (impressões, comandos locais e frags, até 256 eventos pendentes) e `next_map`. Comandos vindos de QuakeC não são executados pelo sistema operacional. As regras entram pelo trait `Game`, em `physics::call`: QuakeC (`csqc::Vm`) ou módulo nativo (etapa 20).

O perfil clássico usa protocolo 28, 256 posições por precache (incluindo a vazia), 64 estilos de luz, até 15 buffers de 1.450 bytes na entrada e histórico de 64 quadros. A VM aceita 4.096 entidades. Os snapshots clássicos usam números de entidade de nove bits e até 64 entidades além dos jogadores. A lista de entidades do BSP aceita até 4 MiB. Por cliente há até 16 comandos por pacote, uma fila confiável de 16 KiB, crédito de movimento de até 250 ms e limite de 128 pacotes por segundo com rajada de 64. O host guarda até 1.024 desafios por 60 segundos e encerra sessões após 65 segundos de inatividade.

### Igual ao ezquakesv

`physics.rs` corresponde a `sv_phys.c`, `monsters.rs` a `sv_move.c`, `area.rs` a `sv_world.c` e `snapshot.rs` a `sv_ents.c` e `sv_send.c`. As contas seguem a precisão do original (o que lá é `double` é `f64` aqui), porque um arredondamento diferente muda a posição e, com ela, a partida. Três regras que não são evidentes:

- Uma entidade entra na lista de gatilhos ou na de sólidos pelo que era quando foi ligada, e fica nela mesmo que `solid` mude depois.
- O som alcança quem está a até 1.024 unidades ou numa folha audível. A tabela de quem ouve quem (`Sight::hear`) só existe em mapas em que ela fica abaixo de 1 MiB; nos maiores todos ouvem.
- Um ponto exatamente sobre um plano está atrás dele para o servidor e à frente para o cliente (`Sight::load_map` e `Sight::load`).

`tools/compat/server.c` liga o ezquakesv oficial (`QW-Group/ezquake-source`, commit fixo no `CMakeLists.txt`) e executa um roteiro; `rust/crates/qwserver/examples/server.rs` executa o mesmo. `tools/compat/check_server.py` monta um programa QuakeC em memória, sorteia os roteiros e compara, depois de cada passo, todos os campos e variáveis globais, os sons e os bytes do pacote de cada um dos dois jogadores. Diferença nenhuma é tolerada. Campos de texto e de função ficam de fora, pois o valor deles é um endereço interno.

No primeiro mapa o ezquakesv ainda não tem gravidade nos dois quadros que assentam as entidades; do segundo em diante, sim. `qwserver` se comporta como do segundo em diante, e a referência carrega o mapa duas vezes.

Fora do alcance: extensões de protocolo FTE e MVD, espectadores, antilag e gravação de demos. Um cliente que as peça recebe o protocolo 28 comum.

### Reprodução e evidências

Dentro de `rust/`, o primeiro exemplo usa um mapa de caixas e bytecode criados em memória. O segundo lê dados da instalação local pela VFS e requer `qwprogs.dat`.

```sh
cargo run -p qwserver --example session --locked --offline -j 4
cargo run -p qwserver --example local --locked --offline -j 4 -- C:/qwnext dm6
cargo test -p qwserver --locked --offline -j 4
cargo test -p qwserver --locked --offline -j 4 --test session local_dm6 -- --ignored --nocapture

# na raiz; --map aceita mapas da instalação local, quantos forem
cmake -S . -B build/compat -DQWNEXT_SERVER_REFERENCE=ON   # precisa da biblioteca pcre2
cmake --build build/compat --target qwnext-server-reference
python tools/compat/check_server.py --reference build/compat/qwnext-server-reference --candidate rust/target/debug/examples/server --map dm6.bsp
```

Em 2 de janeiro de 2027, no Windows, 144 partidas de 400 passos no mapa de caixas (três formatos, quatro líquidos) coincidiram com o ezquakesv em 4.127.322 mudanças, e mais 36 partidas de 200 passos, 12 delas em DM2, DM3, DM4, DM6, E1M2 e Start, em 386.484. O CI repete as do mapa de caixas no Linux.

No Windows, os 12 testes regulares passaram. A sessão percorreu desafio, conexão, `new`, `soundlist`, `modellist`, `prespawn`, `spawn` e `begin`. Após um comando de 25 ms, `svc::Parser` recebeu a posição `[2, 0, 24]` e a mesma velocidade de `client::prediction::predict_own`. Há testes de UDP local, pacotes inválidos, inclusão, alteração e remoção por delta, downloads, callbacks, plataforma, queda, voo, quique e movimento em degraus. O teste opcional leu DM6 de `C:/qwnext` e carregou a visibilidade com o programa sintético. A VFS não encontrou `qwprogs.dat`. Nenhum dado comercial acompanha os testes.

As comparações existentes com o C++ coincidiram em 252 casos de VM, 145 de rede, 24 de arquivos e 1.685 pacotes e prefixos de protocolo. Essas comparações cobrem componentes compartilhados.

### Limites atuais

- A visibilidade usa a PVS da folha do observador quando disponível, com visibilidade total na ausência de dados válidos. O som aproxima a PHS por distância e PVS. Os comandos de cliente, cvars e builtins cobrem parte do comportamento do ezquakesv. Não há negociação de extensões FTE nem compensação de latência.
- Gravação MVD, QTV, login e RCON ficam de fora.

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
