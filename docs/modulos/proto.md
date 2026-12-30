# Módulo `proto`: protocolo QuakeWorld 28 e extensões

**Arquivos:** `src/proto/msg.h`, `protocol.h`, `svc.h`, `svc.cpp`, `checksum.h`, `checksum.cpp`, `chktbl.h`

**Referência de comportamento:** ezQuake, branch `csqc` de qw-ctf/ezquake-source.
- Decodificação: `cl_parse.c`, `cl_ents.c`, `cl_tent.c`.
- Constantes: `qwprot/src/protocol.h`.

Cada decodificador segue o ezQuake campo por campo. Quando o comportamento muda, a fonte de verdade é o ezQuake, não este documento.

## 1. `msg.h`: leitura e escrita de bytes

| Tipo | Uso |
|---|---|
| `MsgReader` | Lê uma mensagem em little-endian. Qualquer leitura além do fim lança `BadRead`: o leitor nunca devolve zeros silenciosos como o `MSG_Read*` do Quake |
| `MsgWriter` | Monta mensagens (`u8`, `s16`, `s32`, `f32`, `str`, `raw`) |

Leitura:
- `coord()` lê um `short`/8. Com `coordSize == 4` (FTE_PEXT_FLOATCOORDS), lê `float`. `floatCoord()` é sempre `float` (MVD_PEXT1_FLOATCOORDS, só em entidades e jogadores).
- `angle()` lê um byte×360/256. Com `angleSize == 2`, lê `short`×360/65536. `angle16()` é sempre `short`.
- `str()` exige terminador NUL e lança `BadRead("string without terminator")` sem ele. O texto OOB de recusa e print não passa por aqui, porque não tem NUL garantido; ele é lido por `oobText` (ver [app-spectate.md](app-spectate.md)). O challenge OOB usa `str()`, dentro de um `try`.
- `seek()` reposiciona o cursor, com verificação de limite.

**Invariante:** quem chama `SvcParser::parse` não precisa conferir tamanho; o leitor garante isso.

## 2. `protocol.h`: constantes e extensões

- `kProtocolVersion = 28`.
- Identificadores de extensão: `kProtoFTE` ("FTEX"), `kProtoFTE2` ("FTE2"), `kProtoMVD1` ("MVD1").
- `kUpdateBackup = 64` e `kUpdateMask`: o anel de frames.
- `enum Svc` e `enum Clc`: os opcodes. Os valores FTE são os da branch `csqc`.

### Extensões que o cliente decodifica (`kSupported`)
Só esses bits são anunciados. O servidor nunca pode ativar mais do que isso (seção 3.1).

| Grupo | Bit | Constante | Efeito na decodificação |
|---|---|---|---|
| FTEX | 0x8 | `kFteTrans` | Byte de transparência no delta de entidade e em `playerinfo` (`PF_EXTRA_PFS`) |
| FTEX | 0x200 | `kFteHlbsp` | Nenhum no fio. Só evita a recusa por mapas HL |
| FTEX | 0x400 | `kFteTeBullet` | Temp entities 14, 15, 17–21. São decodificadas sempre, como no ezQuake. O ezquakesv exige esse bit junto com RD |
| FTEX | 0x1000 | `kFteModelDbl` | Modelo > 255 (`U_FTE_MODELDBL`, bit alto do skin em `playerinfo`, `modellistshort`) |
| FTEX | 0x2000 / 0x4000 | `kFteEntityDbl` / `kFteEntityDbl2` | Números de entidade > 511 em `packetentities` |
| FTEX | 0x8000 | `kFteFloatCoords` | Coordenadas `float` e ângulos de 16 bits nos campos que usam os tamanhos padrão de `MsgReader` |
| FTEX | 0x80000 | `kFteColourMod` | Três bytes de colourmod no delta |
| FTEX | 0x400000 | `kFteSpawnStatic2` | `svc_fte_spawnbaseline2` (66) e `svc_fte_spawnstatic2` (21) |
| FTEX | 0x1000000 | `kFte256PacketEntities` | O limite de entidades por frame sobe de 64 para 256 |
| FTE2 | 0x8 | `kFte2ReplacementDeltas` | Entidades por replacement deltas (seção 5) e as mensagens que vêm junto |
| FTEX | 0x20000000 | `kFteChunkedDownloads` | Formato chunked de `svc_download` e blocos OOB (seção 6). Desligável com `--no-chunked` para testar o modo clássico |
| MVD1 | 0x1 | `kMvdFloatCoords` | Coordenadas `float` nos deltas de entidades, nas baselines e estáticas que usam deltas ou RD, e em `playerinfo`. `svc_spawnbaseline` conserva os tamanhos padrão, definidos pelo FTEX |
| MVD1 | 0x2 | `kMvdLagTeleport` | `svc_setangle` traz antes o motivo (1 teleporte, 2 renascimento), em `turnKind` |

Ainda fora: `FTE_PEXT_CSQC`, desligado no M1 por decisão aprovada, e `MVD1 HIDDEN_MESSAGES`. Os blocos ocultos só existem dentro de MVD/QTV (`dem_multiple(0)`); numa conexão ao vivo o servidor pode oferecer o bit, mas nunca manda o conteúdo. Entram com o player MVD/QTV.

`kClientZExt` reúne todos os bits Z_EXT conhecidos (511) e vai em `*z_ext` no userinfo.

## 3. `svc.h` / `svc.cpp`: `SvcParser`

```cpp
SvcParser p(events);      // callbacks: stufftext, print, serverdata, soundlistDone, modellistDone, disconnect, download
p.announced = negotiated; // o que anunciamos (antes do primeiro serverdata)
p.parse(reader, incomingSequence, outgoingSequence); // uma mensagem do servidor, sem o cabeçalho do netchan
```

Em entrada inválida, `parse` lança `BadRead` ou `ProtocolError`. Quem chama trata a exceção como falha da sessão. **Atenção:** as mensagens são aplicadas uma a uma. As que vieram antes do erro no mesmo pacote já alteraram o estado e já dispararam callbacks. Por isso a sessão encerra em qualquer erro, e a gravação só escreve pacotes que passaram inteiros. Há uma exceção: um frame RD é montado à parte e só é publicado se chegar completo.

### 3.1 `svc_serverdata`: o ponto de reinício
- Lê os pares de extensão até o número do protocolo. Qualquer valor diferente de 28 lança erro.
- **Validação de segurança:** uma extensão efetiva fora de `announced` lança `ProtocolError`.
- Reinicia o estado usado no próximo mapa:
  - listas de modelos e sons;
  - baselines e baselines RD;
  - jogadores, estados e stats;
  - `serverinfo`;
  - anel de frames e `validSequence`;
  - entidades RD e `playerModel`.
- Também esvazia a lista de entidades estáticas (`statics`). Os contadores de opcodes e *flushes* são cumulativos na sessão.
- Dispara `ev.serverdata`.

### 3.2 Listas: `svc_modellist`, `svc_soundlist`, `svc_fte_modellistshort`, `svc_fte_soundlistshort`
- Cursor de 1 byte, ou de 2 nas variantes `short`. Depois vêm as strings até a vazia e, por fim, o byte de continuação.
- **Continuação:** o próximo índice pedido é `(n & 0xff00) + byte`. O byte só carrega o byte baixo.
- O cursor inicial precisa ser < 4096 mesmo com lista vazia, como no ezQuake.
- Listas acima de 255 exigem MODELDBL (modelos), SOUNDDBL (sons) ou RD. Sem isso, a mensagem é rejeitada. O teto absoluto é 4096.
- `progs/player.mdl` grava o próprio índice em `playerModel`: é o modelo padrão de `playerinfo` sem `PF_MODEL`.

### 3.3 Entidades clássicas: `svc_packetentities` e `svc_deltapacketentities`
Segue `CL_ParsePacketEntities` do ezQuake.
- O frame novo vai para `frames[incomingSequence & mask]`.
- Um delta precisa de uma base válida. A base é `Frame::deltaSequence`, gravado pelo `clc_move` que pediu o delta. Ela é rejeitada, com *flush* (a mensagem é consumida e o frame invalidado), quando:
  - `oldpacket <= 0`;
  - os 6 bits baixos do byte `from` não batem com os de `oldpacket`;
  - a sequência de saída está 63 pacotes ou mais à frente da base ou do frame recebido (`kUpdateBackup - 1`);
  - `!base.valid` ou `base.sequence != oldpacket`.
- O número da entidade usa 9 bits. `U_MOREBITS` com ENTITYDBL/ENTITYDBL2 acrescenta bits altos, inclusive em `U_REMOVE`, que precisa consumir esses bits.
- O limite de entidades (64, ou 256 com 256PACKETENTITIES) é verificado na **inserção**, depois das remoções, e outra vez no fim.

### 3.4 `svc_playerinfo`
- O estado do jogador volta ao padrão a cada snapshot.
- Com TRANS, `PF_EXTRA_PFS` indica um byte de flags extras, e `PF_TRANS_Z` indica o byte de alpha. Sem TRANS, os bits altos são remapeados como no ezQuake.
- Sem `PF_MODEL`, o modelo é `playerModel`. Com `PF_MODEL`, o bit 7 do skin soma 256 ao modelo. O código não confere MODELDBL aqui, igual ao ezQuake.

### 3.5 Outras mensagens
Todas são decodificadas e consumidas, mesmo quando o espectador não usa o conteúdo:
- prints, stufftext e centerprint;
- stats, frags, ping, PL e entertime;
- userinfo, setinfo e serverinfo;
- lightstyle, sound, stopsound e staticsound;
- intermission, finale, nails, chokecount, maxspeed, entgravity e setpause; `maxspeed` e `entgravity` entram em `movevars`, usado pela predição, e `setpause` e `intermission` param o movimento (ver [client.md](client.md));
- as mensagens FTE de efeito: precache, effect/effect2, trail e point particles (ezQuake as aceita sem negociação).

Entidades estáticas: `svc_spawnstatic` e `spawnstatic2`, nos dois formatos, viram `EntityState` em `SvcParser::statics`, na ordem de chegada. São as tochas, as chamas e as paredes falsas (`func_illusionary`, um submodelo `*N`): o servidor as manda uma vez, no `prespawn`, e elas valem até o próximo `serverdata`. Antes eram só contadas, e nenhuma aparecia na tela.

Limites iguais aos do ezQuake `csqc`: no máximo 4096 entidades estáticas (`svc_spawnstatic` e `spawnstatic2`, nos dois formatos) e índice de som < 4096 em `spawnstaticsound2` e `soundextended`. Aceitar mais do que o ezQuake aceita produziria demos que ele não toca.

`svc_download` (41) é decodificado em `parseDownload` e entregue pelo evento `download`; o formato está na seção 6. Um opcode desconhecido lança `ProtocolError` com o deslocamento.

`stuffs` guarda a faixa de bytes e o texto de cada `svc_stufftext` do último pacote. `downloads` guarda as faixas de `svc_download`. O gravador usa as duas listas para reescrever comandos e remover downloads (ver [demo.md](demo.md)).

### 3.6 Temp entities (`parseTempEntity`)
Cobre o conjunto do `CL_ParseTEnt` do ezQuake.

| Tipos | Payload |
|---|---|
| Quake 0–13 (menos 2, 5, 6, 9 e 12), FTE 14, 15, 20, 21, DarkPlaces 57–59, 70, 72, 75, 78 | Posição |
| 2 e 12 (gunshot, blood) | Byte de contagem, depois posição |
| 5, 6, 9 e 18 (lightning, beam) | Referência de entidade (com RD, 15 ou 23 bits) e duas posições |
| 17 (railtrail) | Duas posições |
| 19 (explosion2) | Posição e dois bytes |
| DarkPlaces 50–56, 73, 74, 76, 77, 79 | Formatos próprios: ver comentários no código |

Um tipo desconhecido lança erro, como o `Host_Error` do ezQuake.

### 3.7 Som estendido (`svc_fte_soundextended`, 55)
- Começa com um byte de flags. Com RD, `FTESND_MOREFLAGS` adiciona um inteiro de comprimento prefixado com as flags altas.
- Campos opcionais: volume, atenuação, pitch, offset de tempo e velocidade.
- Depois vêm a entidade (com `NQSND_LARGEENTITY`, separada do canal), o som (byte, ou short com `NQSND_LARGESOUND`) e a posição.
- Flags fora do conjunto permitido são rejeitadas.

## 4. `checksum.*`: integridade

| Função | Uso | Referência |
|---|---|---|
| `crcBlock` | CRC-16/CCITT, valor inicial 0xffff. O valor de verificação "123456789" é 0x29B1 | `CRC_Block` |
| `blockSequenceCrcByte` | Byte de checksum do `clc_move`. Usa os 60 primeiros bytes e a tabela `chktbl` (índice `seq % 1020`) | `COM_BlockSequenceCRCByte` |
| `blockChecksum` | MD4 dobrado em 32 bits (XOR das 4 palavras) | `Com_BlockChecksum` |

`chktbl.h` foi gerada a partir do `common.c` do MVDSV: 512 bytes reais, completados com zeros até 1024.

## 5. Replacement deltas (RD)

O RD é o formato persistente de entidades do FTE. Também transporta os jogadores, que então não chegam por `playerinfo`.

**Quando aparece:**
- O ezquakesv 3.7 (dezembro de 2026) já vem com `sv_pext_replacementdeltas 1`. Versões mais antigas oferecem RD só com `sv_pext_replacementdeltas 1` ou num mapa com mais de 2048 edicts (`SV_EntityCapacityRequiresRD`).
- O servidor recusa RD sem TE_BULLET.

**Estado:**
- `rdEntities`: o frame publicado, com o tamanho do maior número de entidade visto (não os 32768 possíveis: a cópia por pacote e as varreduras por quadro custavam caro).
- `rdBaselines`.
- `rdValid`: o marcador *reset-world* chegou.
- `rdTime`.
- `kRdMaxEdicts = 32768`, igual a `CL_MAX_EDICTS` no ezQuake.

### `svc_fte_updateentities` (86): `parseRdEntities`
Espelha `CL_RD_ParseEntities`.
1. Lê `float time`, que precisa ser finito.
2. Copia o frame publicado para um candidato.
3. Repete até o `short 0`:
   - **Formato da palavra:** `word` traz 14 bits de número, `0x4000` marca o byte alto que vem a seguir e `0x8000` marca remoção.
   - **Número 0 com remoção, antes de qualquer outro:** é o marcador *reset-world*. Esvazia o candidato e torna o estado válido.
   - **Ordem:** os números precisam ser crescentes e não nulos.
   - **Remoção:** esvazia o slot.
   - **Atualização:** `parseRdState(old = candidato[n], base = baseline[n])`.
4. Só publica se o estado for válido; antes do primeiro *reset-world*, espera. Ao publicar, `validSequence = incomingSequence`.

**Jogadores (`CL_RD_ToPlayer`):** as entidades 1 a 32 são os jogadores, nós inclusive. A cada frame publicado viram `playerStates`, no mesmo formato de `playerinfo` (flags `PMC_*`, no chão, sólido, morto), e o resto do cliente não vê diferença. Quem não está no frame fica com `sequence = 0`. Sem isso, num servidor com RD (o ezquakesv 3.7, usado no Qlash) o jogador entrava e não andava nem via ninguém.

Uma falha em qualquer ponto lança exceção e **mantém o frame anterior**. Isso é testado.

### `parseRdState`: um registro de entidade
Espelha `CL_RD_ReadState`.
- Bits em 1 a 4 bytes (`UF_EXTEND1..3`). `UF_BONEDATA`, `UF_UNUSED1` e `UF_EXTEND4` são rejeitados.
- **Ponto de partida:**
  - Com `UF_RESET` e baseline existente, parte da baseline.
  - Sem `UF_RESET` e com estado anterior, parte do estado anterior.
  - Fora desses dois casos, parte do estado nulo.
- **Campos guardados:**
  - frame (16 bits com `UF_16BIT`) e origem (coord, ou `float` com MVD floatcoords);
  - ângulos (16 bits quando há `UF_PREDINFO`) e efeitos (8, 16 ou 32 bits);
  - de `UF_PREDINFO`: último comando, `pmovetype`, velocidade (x 8), msec e quadro da arma; comando, velocidade e msec valem só para o registro em que vieram;
  - `solid` e `alpha`; para jogadores, `view` (o ângulo da visão: o pitch vem dividido por -3);
  - modelo, skin, colormap e `modelindex2`.
- **Campos lidos e descartados:** flags, scale, drawflags (com abslight), tag, light, trail (com o efeito emit), colormod, glow, fatness e gravitydir.
- **Validação:** modelo < 4096 e origem finita.

### Mensagens que mudam com RD
- `spawnbaseline2` passa a ser referência de entidade mais estado RD. `spawnstatic2` passa a ser estado RD sem referência.
- `muzzleflash`, `trailparticles` e os beams usam referência de entidade RD: 15 bits, ou com `0x8000` 15 bits altos mais um byte.
- `modellistshort`, `soundlistshort` e `soundextended` ficam permitidos sem MODELDBL/SOUNDDBL.

## 6. Downloads (`svc_download`, `parseDownload`)
O formato depende de `FTE_PEXT_CHUNKEDDOWNLOADS` (0x20000000), agora anunciado. O parser só decodifica; o estado da transferência e o arquivo ficam em `fs/download` (ver [fs.md](fs.md)).

| Modo | Corpo |
|---|---|
| Clássico | `short size`, `byte percent`, `size` bytes de dados. `size == -1` significa arquivo inexistente. Percent acima de 100, ou size abaixo de -1, é rejeitado |
| Chunked, anúncio | `long chunk` negativo, `long total` e o nome. `total` -1 indica não encontrado, -2 negado e -3 cancelado |
| Chunked, bloco | `long chunk` e 1024 bytes, com o último completado com zeros |

No modo chunked, os blocos também chegam por OOB: `ff ff ff ff 'n' "\chunk" <long número> svc_download <corpo>`. A sessão confere o número e depois chama `parseDownload`, que é público por causa disso.

## 7. Testes deste módulo
Os testes estão em `tests/test_main.cpp`:
- CRC (0x29B1) e MD4("abc");
- ida e volta de `MsgReader`/`MsgWriter`;
- decodificação básica de `svc`;
- coordenadas FLOATCOORDS de FTEX e MVD1 em baselines, entidades e jogadores, com comparação exata além de 4096;
- RD: frame completo, delta, remoção, frame fora de ordem rejeitado com o estado preservado.

O fuzzer (`tests/fuzz_svc.cpp`) alimenta um único parser com pacotes encadeados, para que os deltas encontrem bases válidas.

## 8. Como estender
1. Ache o caso no `cl_parse.c` do ezQuake e copie a ordem exata dos campos.
2. Se depender de extensão, verifique o bit em `ext` e lance `ProtocolError` sem ele, como o `Host_Error` do ezQuake.
3. Inclua o bit em `kSupported` só quando o fio estiver completo.
4. Escreva um teste unitário com mensagem montada por `MsgWriter`, rode o fuzzer e faça um teste ao vivo.
5. Atualize este documento.

## `qwchar.h`: texto do QW para a UI
`qwReadable` converte bytes do charset do QW em ASCII: o bit alto (texto "vermelho") cai, e os especiais abaixo de 0x20 viram a tabela legível usual (`[` `]` em 0x10/0x11, dígitos dourados 0x12-0x1b, `.` `<` `=` `>`); quebras de linha cruas (0x0a/0x0d) somem antes do mapeamento, então os glifos 0x8a/0x8d continuam (0x8d vira `>`). Nome do jogador no HUD e nome/mapa dos servidores passam por aqui. Antes, os bytes crus não eram UTF-8 e o RmlUi desenhava lixo (o nome "/ grue"). Teste: `testQwReadable`.
