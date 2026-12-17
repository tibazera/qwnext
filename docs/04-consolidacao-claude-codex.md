# Consolidação da revisão cruzada (Claude + Codex), 2026-12-17

Fontes: `03-verificacao-codigo.md` (Claude, capítulo 2) e a revisão do Codex (teses e capítulo 1, análise estática do ezQuake `52fab4df`, do MVDSV `8dfc4d3` e das 16 engines clonadas).

## Correções factuais aceitas (aplicar nos docs)
- **Daemon:** BSD-3; só o código herdado do ET-XreaL é GPLv3.
- **vkQuake2:** projeto ativo. **DarkPlaces:** tem task queue. **Diligent:** backend Metal é comercial hoje.
- **Cap. 1, l.86/102:** o modo espectador já vem no `connect` clássico (userinfo `spectator`). `JOIN_OBSERVE` serve para alternar entre jogador e espectador dentro da sessão.
- **Cap. 1, l.108:** separar `REPLACEMENTDELTAS` de `PREDINFO`. O MVDSV pode **exigir** RD em mapas grandes.
- **Cap. 1, l.110:** CSQC existe no MVDSV (mods PR2) e no ezQuake (`cl_pext_csqc`, desligado por padrão). No unezQuake, depende de `MVD1_EZCSQC`.
- **Cap. 1, l.103–106:** o ✔ em `FATNESS` não se sustenta. `ACCURATETIMINGS` depende do build.
- **77 Hz** é o padrão de `maxfps` do MVDSV, não um contrato do protocolo.
- **miniaudio:** não tem backend PipeWire nativo (usa PulseAudio/ALSA via pipewire-pulse).

## Teses que mudam
| Tese | Antes | Agora |
|---|---|---|
| T18 | "PEXT básico" | Lista explícita: `FLOATCOORDS`, `REPLACEMENTDELTAS`, `CHUNKEDDOWNLOADS`, `TE_BULLET`, `SOUNDDBL`, `CSQC`, com dependências. **CSQC e SSQC totalmente ativados e nativos desde a v1** (decisão do usuário, 2026-12-17). |
| T19 | Um parser para tudo | Compartilhar só o decodificador de mensagens e a aplicação de estado. Enquadramento e relógio ficam separados por fonte (UDP, QWD, MVD, QTV). |
| T30 | Renderer em uma thread | Começar com uma thread, mas a decisão final vem de medição. O vkQuake tem os dois caminhos, então dá para medir. |
| T12/T13 | 77 Hz fixo | Separar a cadência de comando da de render e definir qual amostra de mouse entra em cada `usercmd`. |
| T4/T15 | Vulkan + `present_wait` | Declarar os recursos mínimos. FIFO de fallback. `present_wait` é opcional. |

## Onde Claude e Codex divergem: nenhum ponto material
Claude concorda com as 30 avaliações do Codex. Única nuance: em T30, o vkQuake mostra que o caminho paralelo existe, não que compensa para mapas QW (são leves). Por isso a tese fica como "medir", não "paralelizar".

## Decisão do usuário: CSQC e SSQC
- O QWNext roda **CSQC no cliente e SSQC no servidor/local**, ligados por padrão, com VM QC nativa (não opcional nem plugin).
- Contratos a suportar: o CSQC do FTE (`PEXT_CSQC`), o caminho PR2 do MVDSV e o `MVD1_EZCSQC` do unezQuake. Definir qual é a referência de comportamento quando os três divergirem.
- Consequência: VM QC, builtins e sandbox (limites de memória e tempo, sem acesso a arquivos fora do VFS) entram na Fase 0. T26 ("sem script na v1") deixa de valer para QC.

## Decisões propostas (aguardando o usuário)
1. **Roteiro reordenado:** o M1 passa a ser um espectador headless que conecta, faz o signon, troca de mapa, aguenta 30 min e grava um QWD que o ezQuake reproduz. A parte gráfica vem depois.
2. **Matriz de lançamento fixa:** versões fixadas de MVDSV, KTX, ezQuake e FTE. Três mapas de teste: clássico, com coordenadas estendidas e um que exija RD.
3. **Física com duas fontes de verdade:** demos (interoperabilidade) e rastros instrumentados do MVDSV (passo a passo).
4. **Gráfico mínimo:** forward simples em Vulkan. SDL3 para janela e input. Clustering, HDR e SDKs de fabricante só depois das medições.
5. **Licença:** GPLv2-ou-posterior, com registro de proveniência desde a Fase 0.
6. **Ligas:** abrir conversa cedo sobre `f_*` e a identidade do cliente.
