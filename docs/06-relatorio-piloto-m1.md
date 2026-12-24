# Relatório do piloto M1 (qwnext-spectate), 2026-12-17

## Ambiente
- **Servidores:** Linux no WSL (Debian 13), nunca Windows.
  - **ezquakesv:** alvo `EZQUAKE_SERVER_ONLY` da branch `csqc` de qw-ctf/ezquake-source. É o servidor-alvo, porque o MVDSV vai ficar obsoleto.
  - **MVDSV 1.20-dev-ezcsqc:** artefato `qwl-20261116`, usado como segunda referência.
  - Os dois rodam com KTX (`qwprogs.so`, `-progtype 1`) e os mapas GPL dm1–dm6.
- **Cliente de referência para playback:** ezQuake da mesma branch `csqc`, compilado no WSL.

## Resultado por critério
| # | Critério | Status | Evidência |
|---|---|---|---|
| A1 | Signon completo como espectador | **OK** | Ativo em 0,27 s nos dois servidores |
| A2 | Máscaras oferecidas, anunciadas e efetivas no log | **OK** | ezquakesv: oferecido `FTEX=0x6148f4c8`, efetivo `0x1487008`; MVD1 `0x1` |
| A3 | Troca de mapa sem reconectar | **OK** | dm6 → dm4 → dm2, nos dois servidores. A troca só conta quando o novo mapa fica ativo |
| A4 | 30 min sem erro | **OK** | Servidor local vazio: 1800 s, 138.440 pacotes, 22 perdidos. Servidores públicos com partida real, 10 min cada (ver abaixo) |
| A5 | O ezQuake toca o QWD até o fim | **OK** | ezQuake `csqc`, `timedemo`: 3017 frames, sem erro |
| A6 | Fuzzing de 1 h sem crash nem leak | **OK** | CI com ASan/UBSan no código com RD, download e coordenadas longas (commit 73be01f): 3.280.146 execuções em 3601 s, zero crash e zero leak (https://github.com/tibazera/qwnext/actions/runs/50125337717). Antes, 1 h local num binário anterior: cerca de 72 milhões de execuções, também limpo |
| A7 | Recusa clara | **OK** | `FAIL: server refused the connection: requires a spectator password`, exit 1 |

## Teste em servidores públicos (17/12/2026)
Servidores escolhidos no hub.quakeworld.nu, com jogadores e vaga de espectador. O QWNext entrou como espectador por 10 minutos, sem mapas locais além dos paks originais, gravando a demo.

| Servidor | Partida | Resultado |
|---|---|---|
| França, MVDSV HBE 1.2.1 | FFA, 8 jogadores | dm2dmm4 baixado em 1,8 s; troca para e1m2 no meio; 46.068 pacotes, 38 perdidos; RESULT OK. A demo toca até o fim no ezQuake: 91.634 frames, com a troca de mapa |
| Suécia, MVDSV 1.20-dev + KTX 1.48 | FFA, 11 jogadores, até o placar final | pkeg1 baixado em 1,4 s; ping de ~225 ms com 13,7% de perda real (6.308 de 46.103 pacotes esperados); 39.795 recebidos; RESULT OK. A demo toca até o fim: 85.147 frames |

**Observações:**
- Mapas que vêm nos paks originais (e1m2 no `pak1.pak`) não podem ser baixados: o servidor recusa, igual faz com o ezQuake. O basedir precisa ter os paks originais.
- **Os 13,7% não são só perda.** O contador mede sequências puladas, não perda: o servidor numera cada resposta com a sequência do último pacote recebido do cliente. Quando dois pacotes do cliente chegam no mesmo frame do servidor, ou quando o servidor segura uma resposta por limite de banda, aquele número nunca é enviado (MVDSV `sv_user.c:5000-5005`, ezquakesv `sv_user.c:4460-4465`). O ezQuake mostra o mesmo vermelho no netgraph nessa situação. Em localhost, o download clássico pula cerca de 50% das sequências sem perder nenhum pacote. Por isso o contador passou a se chamar `skipped seq`. Com rota de 225 ms, a parte que é perda real não foi separada. O cliente se recuperou sem erro.
- O `play.sh` passou a copiar também o `pak1.pak`, porque as demos de partidas reais usam modelos dele (por exemplo `progs/end2.mdl`).

## Matriz de mapas (`tests/live/maps.sh`)
Cada mapa num ezquakesv local, com o espectador entrando e recebendo frames por 6 s, sem e com replacement deltas.

| Mapas | Sem RD | Com RD |
|---|---|---|
| start, e1m1, e1m3, e1m7, dm1–dm6, e2m2, e3m7, end | 13/13 OK | 13/13 OK |

| farroom (BSP29) e farroom2 (BSP2), sala em x/y 6000–6512 | 2/2 OK | 2/2 OK |

As salas distantes são geradas de `tests/maps/farroom.map` com o `qbsp` do ericw-tools v0.18.1 (`tests/maps/build.sh`). O resumo da sessão mostra a maior coordenada decodificada: **6400.0**, acima do limite clássico de ±4096. Ela chega intacta porque o MVD1 FLOATCOORDS fica ativo. O ezquakesv não ativa o FTE FLOATCOORDS por padrão (FTEX efetivo sem 0x8000), mas o MVD1 cobre as coordenadas de entidades e jogadores.

**Ainda não coberto:** HLBSP. O qbsp 0.18.1 não gera BSP30, e esse formato é raro em QW.

## Extensões além do núcleo
| Extensão | Status | Evidência |
|---|---|---|
| `REPLACEMENTDELTAS` + `TE_BULLET` | **OK** | ezquakesv com `sv_pext_replacementdeltas 1`. O servidor recusa RD sem TE_BULLET (mensagem registrada). dm6→dm4, RESULT OK, 10 entidades por frame. O ezQuake toca a demo RD até o fim (2238 frames) |
| `CHUNKEDDOWNLOADS` e download clássico | **OK** | Basedir sem mapas. dm6 (659 KB) baixado do ezquakesv e do MVDSV: 5 s no modo chunked, 23 s no clássico. Arquivo idêntico ao do servidor, sessão ativa em seguida |
| `MVD1 HIDDEN_MESSAGES` | fora do M1 (Codex aprovou) | Os blocos só existem dentro de MVD/QTV (`dem_multiple(0)`); numa conexão ao vivo o servidor pode oferecer o bit, mas nunca manda o conteúdo. Fica para o futuro player MVD/QTV (D13) |

## Achados que mudam o plano
1. **O `checksum2` do mapa difere entre ezquakesv e MVDSV.** O checksum integral é o mesmo nos dois, e ambos aceitam qualquer um dos dois valores. Por isso o QWNext envia o checksum integral.
   - **Correção de 2026-12-24:** a regra é a mesma nos dois. A diferença vinha da tabela dos mapas GPL (`Com_TranslateMapChecksum`), que os servidores aplicam ao `checksum2`. Enviar o integral recusava o jogador quando o servidor tinha o mapa com outra visibilidade. Agora vai o `checksum2` traduzido, como no ezQuake (`fs.md`, seção 4).
2. **O QWD não é portável entre builds do ezQuake.** Builds com `ANTILAG` (o fork local e o unezQuake) definem `MVD_PEXT1_WEAPONPREDICTION`, que aumenta o `usercmd_t` para 28 bytes; o registro `dem_cmd` passa a ter 40 bytes. O upstream e a branch `csqc` usam 24 bytes. O QWNext grava 24, o formato clássico. Ler os dois formatos fica para o leitor de demos da Fase 9.
3. **Um demo não pode começar pelo handshake.** Se o demo incluir os pacotes de antes do `svc_serverdata` (`cmd pext`, `packet ip`), o playback trava. A gravação começa no pacote do `serverdata`, como o ezQuake faz.
4. **O servidor exige duas etapas antes do `serverdata`:** a resposta a `cmd pext` e a sonda realip (`packet <ip> "ip <slot> <nonce>"`). Sem elas, o signon atrasa cerca de 10 ciclos. O cliente responde à sonda só durante o signon e sempre para o endpoint conectado, nunca para o endereço que o servidor indica.
5. **Mensagens OOB não terminam em NUL** e podem começar com `\n`. O cliente lê esse texto de forma tolerante. Já as strings dentro de mensagens `svc` precisam de terminador.
6. **O playback precisa do conteúdo registrado.** Sem o `nquake.pk3`, falta `progs/v_spike.mdl` e o ezQuake aborta o demo sem mensagem clara.

## Correções da revisão do Codex (aplicadas)
- **`modellistshort`:** recompõe o byte alto da continuação.
- **Delta de entidades:**
  - valida a base antes de usá-la (sequência completa, frame válido);
  - lê os bits extras de forma unificada para `ENTITYDBL` e `ENTITYDBL2`;
  - limita a 64 ou 256 entidades.
- **Netchan:** só comandos inteiros entram no reliable; um comando que nunca cabe é recusado. Há teste de retransmissão com perda.
- **Sessão:**
  - desconexão inesperada vira falha, com o motivo dado pelo servidor;
  - o signon tem prazo de 20 s;
  - o estado por mapa é limpo a cada `serverdata`.
- **VFS:**
  - `gamedir` só aceita um componente seguro;
  - o caminho do modelo é validado;
  - os limites do PAK são checados;
  - a precedência segue o Quake (PAK mais alto, depois arquivos soltos, por diretório).
- **Entrada e fuzzing:**
  - `playerinfo` volta aos valores padrão a cada snapshot e lê o bit alto do modelo;
  - strings `svc` exigem NUL;
  - o fuzzer instrumenta também o `qwcore`.

## Pendente para fechar o M1
- `REPLACEMENTDELTAS` (com `TE_BULLET`), `CHUNKEDDOWNLOADS` e `MVD1 HIDDEN_MESSAGES`.
- Testes de mapas que exigem RD e `FLOATCOORDS`, e de mapas com sons estendidos.
- A4 com partida real.
- CI rodando os testes e o fuzzing.

## Limite aceito: `packet` em demos
O gravador remove `packet` e comandos com macro no nome, seguindo a semântica do `cbuf_svc` (`src/demo/stuff_filter.cpp`). Isso é só defesa em profundidade. Um `alias`, `tempalias` ou `exec` preservado ainda pode chegar a `packet` durante o playback, e remover todos eles quebraria a fidelidade dos aliases do KTX. O ezQuake também grava os stufftexts do servidor sem filtro, e o `CL_Packet_f` dele (`cl_cmd.c:394`) não bloqueia o comando durante o playback.

**Requisito do player QWNext:** durante o playback, `packet` e qualquer envio de rede disparado por comando ficam desativados no próprio comando, não no gravador. Fica sugerido também levar ao ezQuake upstream a mesma guarda em `CL_Packet_f` com `cls.demoplayback`.

## Direção de UI
- Sem menu tradicional.
- Ponto de partida para HUD e demo viewer: o modo broadcast já prototipado pelo usuário, nos commits locais `uq-demo-viewer`, branch `feature/demo-viewer`: `f8b651035` (broadcast + HUD), `d5db3b091` (split lado a lado) e `664e8efdc` (`broadcast_viewer` para QTV e observe).
