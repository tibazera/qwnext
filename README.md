# QWNext

Cliente QuakeWorld moderno, independente e escrito do zero, focado em **compatibilidade**, **desempenho competitivo** e **baixa latência**.

> **Status: cliente gráfico em desenvolvimento.** Já toca demos QWD e MVD, assiste e joga em servidores QuakeWorld, com renderizador Vulkan 1.3, som, menu e HUD próprios. Ainda não substitui o ezQuake numa partida séria: o que falta e a ordem estão no [roteiro](docs/08-roteiro-superar-ezquake-fte.md).

## Filosofia

1. **Compatibilidade primeiro.**
2. **Desempenho competitivo em segundo.**
3. **Gráficos modernos em terceiro.**
4. **Experiência do usuário em todas as etapas.**

Os gráficos nunca podem comprometer a jogabilidade competitiva.

## Documentação

| Capítulo | Documento |
|---|---|
| 0 | [Teses para revisão cruzada (Claude × Codex)](docs/00-teses-para-revisao-cruzada.md) |
| 1 | [Estudo técnico e de arquitetura](docs/01-estudo-arquitetura.md) |
| 2 | [Estudo comparativo de engines e projetos FPS](docs/02-estudo-comparativo-engines.md) |
| 3 | [Verificação no código (capítulo 2)](docs/03-verificacao-codigo.md) |
| 4 | [Consolidação Claude + Codex](docs/04-consolidacao-claude-codex.md) |
| 5 | [Especificação do M1: espectador headless](docs/05-especificacao-m1.md) |
| 6 | [Relatório do piloto M1](docs/06-relatorio-piloto-m1.md) |
| 7 | [Módulos do cliente (documentação detalhada)](docs/modulos/README.md) |
| 8 | [Roteiro: ficar e continuar à frente do ezQuake e do FTE](docs/08-roteiro-superar-ezquake-fte.md) |
| — | [Decisões pendentes](docs/decisoes-pendentes.md) |

## Contribuir

Colaboradores são bem-vindos, e todo *pull request* é revisado antes de entrar: [CONTRIBUTING.md](CONTRIBUTING.md).

## Licença

O código do QWNext é software livre sob a [GNU GPL versão 2](LICENSE) ou, se você preferir, qualquer versão posterior. Quem distribuir o programa ou uma versão modificada precisa manter os créditos, entregar o código-fonte e usar a mesma licença.

- **Partes de outros projetos:** o movimento do jogador (`src/world/pmove.*`) é um port do MVDSV e do ZQuake, e `src/proto/chktbl.h` vem do QuakeWorld, da id Software; ambos sob GPLv2 ou posterior. As partículas clássicas (`src/client/particles.*`) seguem as do QuakeWorld.
- **Fontes tipográficas:** cada uma tem a própria licença, em `ui/fonts`.
- **Arte nova** (texturas e modelos do conjunto refeito): não está neste repositório e não é coberta por esta licença. Todos os direitos reservados.
- **Dados do Quake** (`pak0.pak`, `pak1.pak`): não acompanham o projeto. Você precisa ter o jogo. Quake é marca da id Software; este projeto não tem ligação com ela.

**In English:** QWNext is free software under the GNU GPL, version 2 or (at your option) any later version. Contributions are welcome and every pull request is reviewed first. The remade art is not in this repository and is not covered by this licence. You need your own copy of Quake to play.

## Aviso sobre as fontes

Os capítulos 1 e 2 foram escritos a partir do conhecimento do assistente (até meados de 2026), **sem verificação ao vivo** da documentação nem do código-fonte. Os itens marcados com **[V]** precisam ser verificados antes de qualquer decisão definitiva.
