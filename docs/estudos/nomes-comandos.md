# Estudo: nomes de comandos e variáveis

Pedido do usuário (2026-12-18, `docs/decisoes-pendentes.md`, item 3): antes de fixar a API de comandos e variáveis, comparar os nomes dos clientes existentes e escolher os melhores. Fonte desta versão: o código do ezQuake (`ezquake-source/src`, cópia local). O FTE não tem cópia local; entra numa revisão quando houver.

## Regra adotada

1. **Nome próprio curto, em inglês e sem prefixo histórico** para o que o QWNext expõe: `vsync`, `fov`, `renderscale`, `hud`, `fullscreen`. Prefixos como `vid_`, `r_`, `gl_`, `scr_` e `cl_` vêm da organização interna do Quake (qual módulo criou a variável). Eles não ajudam quem joga e misturam nomes de renderers que o QWNext não tem.
2. **O nome do ezQuake é aceito como apelido** no console quando existe equivalente direto. Assim um `config.cfg` antigo ou o hábito do jogador funcionam, e o importador do cfg (item 4) começa a partir desta tabela.
3. **Nome do QW mantido como está** onde ele já é curto e universal: `name`, `teamcolor`, `enemycolor`, `fov`, `sensitivity`, `noskins`, `teamskin`, `enemyskin`, `connect`, `playdemo`, `disconnect`, `quit`.
4. **Comando liga/desliga:** sem argumento alterna, `0` ou `1` define. Assim funciona tanto o uso no console quanto a linha `vid_vsync 1` de um cfg.

## Tabela (estado atual)

| QWNext | ezQuake | Semântica no ezQuake | Situação |
|---|---|---|---|
| `vsync [0\|1]` | `vid_vsync` | 0/1 (`r_swapInterval`) | apelido aceito |
| `fullscreen [0\|1]` | `vid_fullscreen` | 0/1, latched (vale no `vid_restart`) | apelido aceito; no QWNext vale na hora |
| `renderscale 25-100` | `vid_framebuffer_scale` | fator 0.25 a 2 | apelido aceito: fator × 100, limitado a 25..100 |
| `fov 60-140` | `fov` | 10 a 140 | mesmo nome; mínimo maior de propósito |
| `teamcolor`, `enemycolor` | iguais | `off`, `N` (ambas) ou `TOPO BAIXO`, 0..16 | iguais; QWNext limita a 0..13, as cores válidas da paleta de jogador |
| `hud [0\|1]` | `scr_newhud`, `cl_hud` | escolhem entre HUDs antigos | sem apelido: o HUD do QWNext é outro (D13) |
| `name` | `name` | userinfo | igual |
| `noskins [0\|1]` | `noskins` | 0, 1 (sem skins) ou 2 (sem download) | igual; `1` também não baixa skins; o 2 não existe (vira 0 na importação) |
| `teamskin`, `enemyskin` | iguais | nome da skin | iguais; só nomes seguros |

## Próximos nomes (quando o recurso existir)

`sensitivity`, `m_pitch` → `invertmouse`? (decidir quando houver entrada de jogador), `volume`, `cl_maxfps` → `maxfps`, `crosshair`, `scr_conalpha` → `conalpha`. A regra 1 vale para os nomes novos; o nome do ezQuake entra como apelido.

## Registro de comandos

Hoje os comandos são uma tabela fixa em `client.cpp` (com a lista do Tab ao lado). O registro de comandos e variáveis entra quando houver mais de uns 20 nomes ou quando o importador de cfg precisar listar o que foi aplicado. ponytail: tabela fixa até lá.
