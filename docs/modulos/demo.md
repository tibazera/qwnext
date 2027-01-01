# Módulo `demo`: gravação QWD e filtro de comandos

**Port Rust:** `rust/crates/qwcore/src/demo/` implementa gravação, filtros, playback QWD/MVD/QTV, timers e momentos. Ver [contratos e validação Rust](rust.md#etapa-07-demos-e-reprodução-headless).

**Arquivos:** `src/demo/qwd.h`, `qwd.cpp`, `stuff_filter.h`, `stuff_filter.cpp`

**Referência:**
- gravação: `cl_demo.c` do ezQuake (`CL_WriteDemoMessage`, `CL_WriteDemoCmd`);
- separação de comandos: `cmd.c` (`Cbuf_ExecuteEx`).

## 1. Formato QWD
Cada registro começa com `float time` e um byte de tipo:

| Tipo | Byte | Conteúdo |
|---|---|---|
| `dem_cmd` | 0 | `usercmd_t` de 24 bytes (msec, 3 de padding, 3 ângulos `float`, forward/side/up `short`, buttons, impulse) e 3 `float` de viewangles. Total: 36 bytes |
| `dem_read` | 1 | `int32` com o tamanho e o pacote recebido **com** o cabeçalho de 8 bytes do netchan |
| `dem_set` | 2 | `int32` de saída e `int32` de entrada. Existe na API, mas o piloto não grava, e o ezQuake toca a demo sem ele |

O fim é um `dem_read` com sequência -1 e `svc_disconnect "EndOfDemo"`.

## 2. `QwdWriter`
| Método | Uso |
|---|---|
| `QwdWriter(path)` / `ok()` | Abre o arquivo e informa falha |
| `cmd(time, msec)` | Um `usercmd` nulo, que é o que um espectador manda |
| `read(time, data, len)` | Um pacote recebido |
| `set(time, incomingSequence, outgoingSequence)` | Grava `dem_set` com a sequência de saída seguida pela de entrada |
| `finish(time)` | Grava o EndOfDemo e fecha. Quem chama confere `ok()` e falha a sessão se houve erro de escrita |

### Regras de gravação, todas aprendidas nos testes
1. **Começar no pacote do `svc_serverdata`.** O gatilho é o evento do parser, não o primeiro byte do pacote. Pacotes de antes (`cmd pext`, sonda realip) fazem o playback travar. O ezQuake grava assim também.
2. **Gravar só pacotes que o parser aceitou.** Um pacote inválido nunca vai para a demo. Os `dem_cmd` também só começam depois do `serverdata`. As mensagens `svc_download` são **removidas** do pacote gravado, como o ezQuake faz: no ezQuake `csqc`, um download clássico tocado na demo aborta o playback. Os blocos OOB também não entram. Uma gravação que começou sem o BSP local toca até o fim, nos modos chunked e clássico (2238 frames cada).
3. **O piloto não envia `clc_delta` enquanto grava**, então as entidades clássicas chegam em frames completos. Isso é escolha do piloto: o ezQuake pode pedir delta durante a gravação (`cl_input.c`). Com RD, o servidor continua mandando deltas RD, que são persistentes e tocam normalmente.
4. **`usercmd` de 24 bytes.** É o formato do upstream e da branch `csqc`. Builds do ezQuake com `ANTILAG` usam 28 bytes e não são compatíveis (ver o relatório `docs/06`).

## 3. `StuffFilter`: tirar `packet` da demo
**Problema:** o servidor pode mandar `packet <endereço> "<texto>"` num stufftext. Se isso ficasse gravado, quem tocasse a demo enviaria datagramas para esse endereço.

**Comportamento:** o filtro reproduz a separação de comandos do `cbuf_svc` do ezQuake, com `cl_curlybraces 0`:
- O texto se acumula entre mensagens.
- Só sai um comando completo, terminado por `\n` ou por `;` fora de aspas e fora de comentário `//`.
- O comando mantido sai byte a byte, com o separador original.
- O nome do comando é lido como no tokenizador do ezQuake:
  - `\r` é removido da linha inteira;
  - espaços iniciais são ignorados;
  - um `//` inicial indica que não há comando;
  - aspas são retiradas e o resultado vai para minúsculas.
- São removidos os comandos chamados `packet` e os nomes que contêm `$`, porque a macro só é expandida na execução.
- Uma cauda incompleta fica retida até a próxima mensagem, como no `cbuf_svc`.
- **Teto de 8 KiB:** o tamanho do `cbuf_svc`. Ao passar disso, `overflow()` vira verdadeiro e a sessão falha com diagnóstico.

**Onde age:** `app/spectate.cpp` reescreve cada `svc_stufftext` alterado dentro do pacote gravado, usando as faixas de `SvcParser::stuffs`.

**Limite aceito, aprovado pelo Codex:**
- O filtro é só defesa em profundidade.
- Um `alias`, `tempalias` ou `exec` mantido ainda pode chegar a `packet` durante o playback.
- Remover todos eles quebraria a fidelidade dos aliases do KTX.
- **Requisito do player QWNext:** desligar `packet` e qualquer envio de rede disparado por comando durante o playback, no próprio comando.
- O modo `cl_curlybraces 1` ainda não é modelado (`ponytail:` no `stuff_filter.h`).

## 4. Testes
- `testStuffFilter` cobre:
  - separação por `;`;
  - comando partido entre mensagens ("PAC" + "KET");
  - CRLF e `\r` dentro do nome;
  - nome entre aspas;
  - comentário;
  - macro `$cmd`;
  - overflow de 8 KiB.
- **Ao vivo (A5):** a demo gravada toca até o fim no ezQuake `csqc`. Foi testado com entidades clássicas (2247 frames) e com RD numa troca de mapa, dm6→dm4 (2238 frames).

## Reprodução de MVD

O `DemoPlayer` escolhe o formato pela extensão: `.mvd` é lido inteiro na memória e tocado por `advanceMvd`. Cada registro tem um byte com os milissegundos desde o anterior e um byte de tipo (3 bits baixos: `dem_read`, `dem_set`, `dem_multiple` com máscara de 4 bytes, `dem_single`, `dem_stats`, `dem_all`), depois tamanho e mensagem. Um quadro novo começa quando o tempo do registro muda (como o `CL_PeekDemoTime` do ezQuake); o número do quadro vai como sequência de entrada e de saída do parser. Todas as mensagens dirigidas são lidas (quem assiste vê todo mundo), menos `dem_multiple` para ninguém, que é o formato oculto do `MVD_PEXT1_HIDDEN_MESSAGES`.

Num MVD o `dem_stats` diz de quem são as estatísticas: o parser guarda as de todos em `playerStats`, e `DemoPlayer::watch` escolhe as do jogador acompanhado para `stats`. Mensagem na tela, texto e dano enviados só a outros jogadores (`dem_single`, `dem_multiple`) não aparecem, como no ezQuake; sem ninguém acompanhado, aparecem todos.

Com `SvcParser::mvd` ligado: `svc_serverdata` traz um float de tempo no lugar do byte do jogador (o cliente fica no último slot, espectador); `svc_playerinfo` é um delta sobre o último estado do jogador com os bits `DF_` (origem e ângulos por eixo, modelo, skin, efeitos, quadro da arma, morto, gib); `svc_deltapacketentities` sempre parte do quadro anterior; `svc_setangle` tem o número do jogador antes dos ângulos. As extensões que o MVDSV liga em demos sem mudar nada do que é lido (`PEXT2_PRYDONCURSOR`, `MVD_PEXT1_HIGHLAGTELEPORT`, `MVD_PEXT1_HIDDEN_MESSAGES`) são aceitas. A página Demos e o `playdemo` aceitam `.mvd`. Testado com duas MVDs de FFA de um servidor QTV público (dm6 e dm2, MVDSV com FTE 0x1487008). ponytail: sem interpolação entre quadros (o ezQuake suaviza com `MVD_Interpolate`), sem QTV ao vivo e sem `.mvd.gz`.

## Demos comprimidas e ficha do servidor

- Um `.mvd` que é na verdade um arquivo gzip (sites de demos servem assim) é aberto direto: `gunzip` em `player.cpp`, com o inflate do `stb_image`.
- A leitura e o inflate do `.mvd` correm em outra thread (`loading_`); `arriving()` diz se ainda falta. O cliente só chama `advance` depois; quem chamar antes (`qwnext-view`, testes) espera. No quadro em que a demo abre, 81 ms caíram para 9.
- `fullserverinfo` é o único comando de texto da gravação que o player aplica: é dele que o placar tira nome do servidor, modo e `teamplay`.
- **`.mvdz`** (`src/demo/mvdz.{h,cpp}`): a mesma MVD em cerca de um quinto do tamanho, sem perder um byte. Quem codifica é a biblioteca C de [galfthan/mvdz](https://github.com/galfthan/mvdz) (MIT, `docs/LICENSE-mvdz.txt`), fixada num commit no `CMakeLists.txt`; o formato é reconhecido pelo começo do arquivo. Abre em outra thread, como o resto. Um arquivo estragado dá erro, com o motivo.
  - `demo_pack [NOME|all]` (botão "Diminuir as .mvd" na página Demos) troca as `.mvd` da pasta de demos por `.mvdz`; `demo_unpack [NOME|all]` faz o caminho de volta. O arquivo novo é escrito ao lado, lido de novo e comparado; só então o antigo sai. Qualquer problema deixa o antigo como estava. A demo que está tocando é pulada. `.qwd` não entra: o formato só conhece MVD.
  - `demo_mvdz 1` (Ajustes, "Demos baixadas em arquivos pequenos"; desligado por padrão) guarda assim o que vem do hub e da QWLeague.
  - Medido em 01/01/2027, oito demos de 4 a 13 MB: ficaram com 20 a 28% do tamanho; a maior abre em 0,23 s em vez de 0,01 s, fora do quadro; mortes, itens e posições iguais. A ferramenta oficial da rc.7 abre os nossos arquivos.
  - **Antes de trocar o commit fixado:** o formato ainda é candidato (rc.7) e um leitor recusa outra versão. Se a versão nova não abrir arquivos da rc.7, o leitor antigo tem de ficar junto, ou as demos dos jogadores deixam de abrir.
- MVDs com o bit de chat de voz (`VOICECHAT`) são aceitos; a mensagem de voz é pulada.

## Linha do tempo (`moments.{h,cpp}`)

`demoMoments(arquivo, stop)` toca a demo inteira num segundo `DemoPlayer`, em outra thread, e devolve o tempo de cada frag e os **momentos**: quad, pentagrama e anel (com os frags feitos enquanto duraram), sequências de três frags ou mais com até 5 s entre um e outro, e as marcas da gravação. Uma sequência feita com um poder conta só no poder. Mortes saem do texto do servidor (`readObituary`); poderes, das estatísticas de cada jogador, que só o MVD tem. Numa demo de jogador (`.qwd`) aparecem os poderes dele e os frags de todos.

A lista mostra os lances, as mortes com o jogador na câmera (cinza quando matou, vermelho quando morreu) ou todas. **`demo_jump_kill`** vai para 3 s antes da próxima morte feita por quem está na câmera, `back` volta e um número escolhe da lista.

A busca começa quando a página Demos abre com uma demo tocando, ou no primeiro `demo_jump_moment`. Trocar de demo ou fechar o cliente a interrompe. Na página, a altura de cada barra é a quantidade de frags naquele trecho, os traços coloridos são os momentos e a lista leva a cada um. `MomentFinder` é a regra separada do arquivo, coberta por `testMoments`.

## QTV ao vivo (`net/qtv.{h,cpp}`)

Um proxy QTV manda por TCP o MVD que o servidor está gravando. `QtvStream` conecta numa thread própria, pede o jogo e entrega os bytes; o `DemoPlayer` criado com ele toca como toca um `.mvd`, e por isso tela dividida, vida de todos, câmera automática e HUD de transmissão funcionam.

- **Pedido:** `QTV`, `VERSION: 1`, `SOURCE: N`, `USERINFO: \name\...` e uma linha vazia. Sem a linha `QTV_EZQUAKE_EXT` do ezQuake o proxy manda tudo de uma vez, sem perguntas no meio. Resposta: `QTVSV 1`, `BEGIN` e linha vazia, ou `PERROR`, `TERROR`, `AUTH` (`QtvAnswer::read`).
- **Senha:** `qtvplay N@HOST:PORTA SENHA`. A senha nunca é enviada: o proxy manda um texto aleatório e recebe o SHA3-512 dele junto com a senha (ou o MD4, num proxy antigo). Um proxy que só aceite a senha aberta (`PLAIN`) é recusado, e nisso somos mais rígidos que o ezQuake. Sem senha, ou com a errada, o console abre com o comando e o endereço já escritos. Ela fica na memória, por endereço, até fechar o cliente, e não vai para a cfg. `sha3Hex` e `md4` estão em `proto/checksum`. Conferido em 26/12/2026 num MVDSV com `qtv_password`: sem senha, errada e certa (SHA3-512); o MD4 só tem teste unitário.
- **Endereço:** `[N@]HOST[:PORTA]`, porta 28000 se faltar. O servidor diz o dele na resposta ao `status 55` (o 32 pede a linha `qtv`), então a lista não depende de site nenhum.
- **Comandos:** `qtvplay`, `qtvreconnect` (nomes do ezQuake) e `broadcast N@HOST:PORTA`, com a tela de quem assiste.
- **Chat:** `say TEXTO` fala com quem assiste, `say_game TEXTO` também com quem joga; o proxy repassa. `say_team` não vale no QTV. O que chega aparece como `[QTV] nome: texto` (`qtvChat`). `qtvusers` lista quem assiste.
- **Reserva:** `qtv_buffertime` (1 s, de 0.5 a 10; Interface, "QTV delay"). O relógio anda até 5% mais rápido ou devagar para manter essa distância, e a 4x quando passa de 5 s dela, como depois de uma pausa. Se a reserva acaba, a imagem espera ela encher de novo.
- **Limites:** só registros inteiros vão ao player; tipo ou tamanho inválido encerra com mensagem; 8 s sem resposta ou 30 s sem dados também. Saltos, velocidade e vídeo da demo não valem ao vivo.
- **Teste local:** `python tests/live/fake_qtv.py DEMO.mvd PORTA [drop=S] [stall=EM:SEGUNDOS]` e `qwnext --demo qtv:1@127.0.0.1:PORTA --selftest 12`. Conferido em 26/12/2026 com queda, travada de 3 s, porta fechada e nome inexistente, e num duelo real em `1@copenhagen.qwsv.net:28000`.

## O que o jogador na câmera pegou (`mvd_status`)

`tallyOf` (moments.h) conta, até o instante da demo, o que `DemoMoments` já sabe: armaduras, mega, RL e LG, quad, pentagrama e anel, mortes, frags da vida atual e a média das vidas que terminaram. Aparece à esquerda em demos `.mvd` abertas de arquivo; em QTV não, porque o início da partida não é conhecido. Não conta a GL.
