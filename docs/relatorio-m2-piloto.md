# Relatório do piloto M2 (cliente gráfico)

Data: 2026-12-18. Especificação: `docs/07-especificacao-m2.md`. Documentação dos módulos: `docs/modulos/`.

O piloto entrega:

- o binário `qwnext`, com janela SDL3 e Vulkan 1.3;
- o renderizador de BSP29 e BSP2, com lightmaps, lightstyles animados, submodelos e modelos MDL;
- reprodução de QWD e modo espectador ao vivo, com download de mapa e troca de mapa;
- HUD e menu modernos, sem o menu clássico (D13);
- testes offscreen com validação Vulkan.

O código roda em Linux (WSL, com lavapipe) e no Windows nativo (MinGW, com GPU AMD).

## Critérios de aceite

| Critério | Estado | Evidência |
|---|---|---|
| A1: espectador ao vivo em janela | Cumprido | `qwnext --connect`. No servidor local ezquakesv/KTX (WSL), em Linux e Windows, e no servidor público brasileiro do hub (`45.234.93.70:27500`, mapa custom `bravado` baixado), no Windows. Selftest com validação: 7149 quadros, 0 mensagens. |
| A2: imagem correta do mundo | Cumprido | Capturas de dm2, e1m2 e dm3 conferidas visualmente: texturas, lightmaps com overbright, fullbrights, itens, jogadores e portas/plataformas (submodelos). |
| A3: reprodução de QWD do início ao fim, com indicação de fim | Cumprido | `qwnext --demo m1.qwd` até o fim: o HUD mostra `fim` e o resumo diz `(end)`. O pub1b (599 s, 2 mapas) foi reproduzido com pausa, troca de jogador e redimensionamento da janela. |
| A4: troca de mapa dm6→dm4, ao vivo e gravada | Cumprido | Ao vivo: selftest com troca dm6→dm4, nos dois sistemas. Gravada: `tests/live/m2mapchg.sh` (`M2 MAPCHANGE: PASS`). |
| A5: interface (conectar, abrir QWD, pausar, sair; HUD) | Cumprido, com ressalva | Menu com campo de endereço ou `.qwd` e botões Abrir / conectar, Voltar e Sair. Esc, Space e Tab. HUD com estado, origem, jogador, mapa e tempo. A ressalva: a interface roda no overlay próprio, não no RmlUi (veja "Desvios"). |
| A6: regiões com tolerância | Cumprido | `tests/render/golden.sh`: BSP29 contra BSP2 em quadro inteiro e no centro, com diferença ≤ 2 em ≥ 99,5% dos pixels, e determinismo byte a byte. Roda na CI. |
| A7: entradas inválidas | Cumprido | `tests/render/invalid.sh`: 6 casos, cada um com mensagem clara e saída controlada. Pelo menu, um QWD ou mapa inválido vira aviso na tela em vez de fechar o programa. A suíte do M1 e o `qwnext-spectate` continuam passando (`mapchg`, `dlcancel`, `rec`). |

## Ambiente fixado (D6)

- **Linux:** Debian 13 no WSL2, g++ 14.2.0, Mesa 25.0.7 (lavapipe, LLVM 19.1.7), xvfb para a janela.
- **Windows:** Windows 11, MinGW-w64 g++ 16.1.0 (MSYS2), Vulkan SDK 1.4.350 com o SDL3 que vem nele, AMD Radeon RX 6800 XT. O executável é estático: depende só de DLLs do sistema, `SDL3.dll` e `vulkan-1.dll`.
- **Dados locais** (os primeiros 16 hex do sha256; não vão para a CI, que usa só dados sintéticos e GPL):
  - `pub1b.qwd`: `608ddd7c14ff74d9`
  - `m1.qwd`: `8cb9ec33de0c02ef`
  - `id1/pak0.pak`: `35a9c55e5e5a284a`
  - `id1/pak1.pak`: `94e355836ec42bc4`

## Desvios da especificação

1. **RmlUi (M2-D3).** O download da biblioteca foi bloqueado nesta sessão. A interface foi feita sobre o overlay 2D do renderizador, que segue o modelo do `RenderInterface` do RmlUi 6.x: triângulos, cor pré-multiplicada, textura por draw e scissor. Trazer o RmlUi depois exige um backend que traduza as chamadas para `Overlay` e reescrever o menu e o HUD em RML/RCSS. Não é preciso mexer no renderizador. **Decisão pendente do usuário:** liberar o download do RmlUi 6.3, ou aceitar o overlay próprio como base do M3.
2. **Basedir com caracteres fora do ASCII no Windows.** Caminhos de demo já são UTF-8, mas o basedir e os paks ainda usam caminhos estreitos (`ponytail:` em `src/demo/qwd.h`).

## Pendências conhecidas (fora do aceite)

- Sprites (`.spr`), partículas, efeitos de luz dinâmica e céu animado. Hoje o céu e a água são texturas estáticas.
- Liberar modelos por origem ao trocar de origem várias vezes. O limite atual é o pool de 256 skins.
- O player de QWD ainda não bloqueia `packet` na reprodução.
- O HUD de broadcast do `uq-demo-viewer` (D13) será a referência do próximo HUD.

## Commits do piloto (2026-12-17/18)

Da decisão de API até aqui: `3d1a1c2` … `16313eb` (cliente com janela), `41e79e8` (ao vivo na janela), `2c38b23` (A7), `e60f245` (overlay, HUD e menu), `9282be8` (lightstyles), `6cfdde8` (ao vivo no Windows), `cd32794` (A6), `2c22b9b` (correções da revisão) e `05744ed` (A4 gravado).
