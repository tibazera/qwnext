# M1: Espectador Headless (especificação)

Status: aprovada para implementação (decisão D10, 2026-12-17).
As constantes citadas foram conferidas em `mvdsvnew/src/qwprot/src/protocol.h` (fork local) e nas referências do upstream listadas no doc 04.

## 1. Objetivo
Um executável de linha de comando, sem renderização e sem áudio, que comprova que o QWNext fala o protocolo QW de verdade:

```
qwnext-spectate <host:porta> [--duration 1800] [--record saida.qwd] [--name qwnext-m1]
```

## 2. Critérios de aceite (todos obrigatórios)
| # | Critério | Como medir |
|---|---|---|
| A1 | Faz o signon completo como espectador (`spectator 1` no userinfo) | Log com cada etapa: `new` → `serverdata` → `soundlist`/`modellist` (com continuação) → `prespawn` → `spawn` → `begin` |
| A2 | Negocia `FTEX`, `FTE2` e `MVD1` e registra as máscaras **oferecidas** e as **efetivas** | Comparar a máscara efetiva com o log do servidor |
| A3 | Sobrevive a uma **troca de mapa** sem reconectar | O KTX troca de mapa no fim da partida, ou forçar com `map` no console do servidor |
| A4 | Fica **30 min** conectado com zero mensagem desconhecida, zero erro de parse e zero timeout | Contadores no log final |
| A5 | Grava um **QWD** que o ezQuake reproduz do começo ao fim, sem erro | `ezquake -playdemo` em modo automático; conferir o fim da demo |
| A6 | O parser passa por **fuzzing** (libFuzzer) por 1 h sem crash nem leak, rodando sob ASan e UBSan | No CI |
| A7 | Recusa com mensagem clara quando o servidor exige o que não suportamos | Ex.: o MVDSV recusa clientes sem `FLOATCOORDS` em mapas que usam coordenadas estendidas (`sv_user.c:337`) |

## 3. Extensões do M1
- **Protocolo base:** 28.
- **`FTEX`:**
  - `CHUNKEDDOWNLOADS`, `FLOATCOORDS`, `256PACKETENTITIES`, `MODELDBL`, `ENTITYDBL`, `ENTITYDBL2`, `SPAWNSTATIC2`, `TRANS`, `COLOURMOD`, `HLBSP` (este só para não ser recusado).
  - **Não** anunciar `CSQC` no M1: a VM QC chega depois (D9). Anunciar sem implementar quebraria a sessão.
- **`FTE2`:** `REPLACEMENTDELTAS` quando o servidor oferecer. **Atenção:** o `mvdsvnew` local não implementa RD; o upstream implementa. A matriz cobre os dois.
- **`MVD1`:** `FLOATCOORDS`. `HIDDEN_MESSAGES` saiu do M1 (decisão revisada pelo Codex): os blocos ocultos só existem em MVD/QTV e entram com o player MVD/QTV. Os bits de predição de arma, EZCSQC e sprays ficam fora do M1.
- **`*z_ext` (userinfo):** `PM_TYPE`, `PM_TYPE_NEW`, `VIEWHEIGHT`, `SERVERTIME`, `PITCHLIMITS`, `JOIN_OBSERVE`, `PF_ONGROUND`, `VWEP`, `PF_SOLID` (igual a `CLIENT_EXTENSIONS`).

**Regra:** só anunciar bits cujo formato de mensagem o parser já trata. Opcode de tamanho desconhecido = erro fatal com dump, nunca pular.

## 4. Matriz de testes
| Servidor | Mapa | Espera |
|---|---|---|
| `mvdsvnew` local + `ktxultimate` | dm6 (clássico) | A1–A5 |
| `mvdsvnew` local + `ktxultimate` | mapa com coordenadas estendidas | A1–A5, com `FLOATCOORDS` efetivo |
| MVDSV upstream (versão fixada) + KTX upstream | mapa que exige RD | A1–A5, com RD efetivo |
| MVDSV upstream, com `FLOATCOORDS` desligado no cliente | mapa com coordenadas estendidas | A7 |

Bots não bastam para o A4: rodar pelo menos uma sessão contra um servidor com partida real. Servidores públicos listados no hub.quakeworld.nu servem, entrando como espectador numa vaga aberta; não é preciso pedir autorização.

## 5. Arquitetura mínima
Uma thread, um loop. Sem RHI, sem SDL.

```
net/udp        socket não bloqueante, IPv4
net/netchan    sequência, bit de confiável, qport, retransmissão
proto/msg      leitura e escrita de bits/bytes, coords 2 ou 4 bytes conforme o perfil
proto/svc      um decodificador por opcode, aplicado sobre o estado
proto/session  máquina de estados do signon, perfil de extensões efetivo
state/world    entidades (deltas), jogadores, stats, serverinfo, lightstyles
demo/qwd       gravador de QWD (a partir das mensagens brutas recebidas)
app/spectate   CLI, log e contadores
```

- **Fronteira (T19):** o `svc` decodifica e aplica o estado. O enquadramento é do netchan (ao vivo) ou do leitor de demo (depois). O `svc` não sabe a origem.
- **Linguagem e build:** C++20, CMake, sem dependências externas além de libFuzzer no CI.

## 6. Fora do M1
- Render.
- Som.
- Predição e pmove: espectador não precisa.
- CSQC/SSQC (chega com a VM QC).
- MVD e QTV.
- Master server.
- IPv6.
- Downloads além do necessário para o signon. Se faltar um arquivo, baixar com `CHUNKEDDOWNLOADS` só para validar o caminho, sem usar o conteúdo.

## 7. Roteiro do M1
1. `msg` e `netchan`, com testes unitários contra pacotes capturados (pcap do ezQuake conectando no `mvdsvnew`).
2. Signon até `begin` no dm6 (A1, A2).
3. Decodificadores de entidades e jogadores, mais `FLOATCOORDS` (A4 no dm6, depois no mapa estendido).
4. Gravador QWD (A5).
5. Troca de mapa (A3), recusa clara (A7).
6. Fuzzing (A6) e RD contra o upstream.

## 8. Mudança no roteiro do capítulo 1
A Fase 4 (Protocolo) passa a vir **logo depois da Fase 1** (Núcleo), antes das Fases 2 e 3. O M1 encerra a Fase 4 só no modo espectador. O modo jogável segue na Fase 5.
