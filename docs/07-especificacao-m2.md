# M2: Espectador gráfico e visualizador de demos (especificação)

Status: **rascunho para revisão**.

Base: [especificação do M1](05-especificacao-m1.md), [relatório do piloto](06-relatorio-piloto-m1.md), [módulos do cliente](modulos/README.md) e [estudo de renderização](estudos/m2-renderizacao.md).

## 1. Objetivo

O primeiro cliente gráfico do QWNext abre uma sessão ao vivo como espectador ou reproduz um QWD gravado pelo M1. Nos dois caminhos, desenha o mapa BSP, as entidades e os jogadores a partir do estado decodificado pelo núcleo do M1. A interface segue a [decisão D13](decisoes-pendentes.md), com menus, botões, HUD e layouts novos, de padrão moderno.

## 2. Critérios de aceite (todos obrigatórios)

| # | Critério | Como medir |
|---|---|---|
| A1 | Entra como espectador e apresenta o mapa ativo em uma janela | Em `dm6`, conferir o signon no log, o nome do mapa na interface e a geometria visível a partir de uma câmera dentro do mapa |
| A2 | Desenha o BSP com texturas e profundidade, além de entidades visíveis e modelos dos jogadores | Com câmera fixa e uma cena de teste com posições conhecidas, verificar regiões de imagem para superfície texturizada, oclusão por parede, entidade e jogador. Em dois instantes do mesmo QWD, conferir a mudança de posição do jogador |
| A3 | Reproduz um QWD do M1 do começo ao fim, com pausa e retomada | Usar um QWD clássico com jogadores e jogo em andamento. Conferir a ordem dos estados, a pausa do tempo da demo, a retomada e a indicação de fim. Rodar com a rede indisponível e verificar que o playback inteiro funciona com os arquivos locais |
| A4 | Troca de mapa na mesma conexão e no mesmo arquivo de demo | Forçar `dm6` → `dm4` no servidor e reproduzir o QWD gravado na sessão. Conferir que mapa, câmera e entidades passam para a nova cena sem exibir objetos da anterior e que o primeiro quadro válido do novo mapa aparece |
| A5 | Oferece os fluxos mínimos da D13 com menus, botões, HUD e layouts novos | Em revisão visual e funcional com a janela aberta, conectar por endereço, abrir um QWD local, pausar, retomar e sair da sessão. Conferir que o HUD identifica o mapa e a origem (ao vivo ou demo) e mostra o estado da sessão e o tempo de reprodução quando aplicável |
| A6 | Reproduz quadros de teste fora da tela, sem janela nem servidor | Usar arquivos locais, resolução, câmera e tempo fixos. Capturar quadros do mesmo caminho de renderização da janela e verificar as regiões de A2. Uma divergência acima da tolerância combinada gera falha e preserva a captura para diagnóstico |
| A7 | Trata entradas inválidas e preserva o espectador headless do M1 | Testar BSP ausente ou truncado, modelo ausente e QWD truncado. Conferir mensagem com o arquivo e o motivo, sem travar, e conseguir abrir uma sessão válida em seguida. Rodar a suíte existente do M1 e o teste de conexão e gravação com `qwnext-spectate` |

## 3. Escopo do M2

- **Sessão ao vivo:** conexão direta como espectador com o signon e as extensões do M1. Reutilizar o VFS e o caminho de download já existente. Uma câmera de espectador e uma vista por vez.
- **Demo:** acrescentar leitura sequencial do QWD clássico produzido pelo M1, com os tempos do arquivo, pausa e retomada. O M1 entrega o gravador. A reprodução usa o decodificador `svc` existente e o conteúdo local.
- **Cena:** começar por BSP29, com superfícies opacas texturizadas, lightmaps estáticos e teste de profundidade. Desenhar submodelos BSP e modelos alias MDL usados nas cenas de aceite, com posição, orientação e quadro vindos do estado. Cobrir jogadores e entidades estáticas e atualizadas pela rede ou demo.
- **Interface:** tela para conectar ou abrir demo, controles de reprodução e HUD mínimo. O modo broadcast do usuário em `uq-demo-viewer` (`feature/demo-viewer`) fica como referência para estudo posterior. A composição inicial do HUD entra na revisão do M2.

## 4. Matriz de testes

| Fonte | Cena | Espera |
|---|---|---|
| `ezquakesv` + KTX, no Linux via WSL | `dm6` → `dm4`, com jogador ativo | A1, A2, A4 e A5 |
| MVDSV de referência + KTX, no Linux via WSL | `dm6` em configuração conhecida do piloto | A1 e regressão ao vivo do A7 |
| QWD clássico gravado pelo M1 | Partida com jogadores e troca de mapa | A2–A5, sem servidor |
| Cena local e quadros do QWD em tempos fixos | Superfícies com texturas, oclusão, entidade e jogador | A2 e A6, fora da tela |
| Arquivos de teste inválidos e suíte do M1 | Conteúdo ausente, truncado ou seguido de entrada válida | A7 |

Todo servidor de teste roda em **Linux via WSL**, inclusive quando o cliente gráfico roda no Windows. A janela, os controles e a leitura do HUD passam por revisão manual. A geometria, a profundidade, a atualização de entidades e o carregamento de conteúdo entram nos testes automatizados sempre que possível.

## 5. Arquitetura mínima

```
net/ + sessão do M1   pacotes e relógio ao vivo       ┐
demo/ + leitor QWD    registros e relógio da demo    ├─> proto/ → estado do mundo
                                                     ┘
fs/                   bytes dos mapas e modelos     → carregadores → cena
estado do mundo       snapshots + câmera            → cena → renderização → janela ou textura
ui/                   seleção da fonte, controles e HUD
```

- **Fronteira (T19).** `proto/` decodifica `svc` e aplica o estado. A sessão ao vivo e o leitor QWD cuidam do próprio enquadramento e relógio. Extrair do aplicativo do M1 só o necessário para compartilhar a sessão com o cliente gráfico.
- **Cena.** O carregador recebe bytes de `fs/`. A preparação da cena resolve os modelos do snapshot e entrega câmera e objetos ao renderizador. A cada `serverdata`, limpar o estado por mapa e só apresentar a nova cena quando seus recursos estiverem prontos.
- **Renderização.** Um caminho forward simples, em uma thread, com saída para janela ou textura de teste. A atualização do estado segue a fonte e a apresentação lê o estado disponível. SDL3 para janela e entrada, conforme D3. A API usada pelo protótipo fica em decisão.
- **Playback.** A demo alimenta a mesma decodificação de estado. Envios disparados por comandos do QWD ficam bloqueados no ponto de execução, conforme o requisito do relatório do M1.

## 6. Fora do M2

- Cliente jogável, predição, `pmove`, áudio e VM QC (CSQC/SSQC).
- MVD, QTV, multiview, busca na linha do tempo, reprodução reversa e variantes de QWD além da produzida pelo M1.
- Navegador de servidores, editor de HUD, importação de `hud_*` e menu tradicional do Quake.
- HDR, iluminação dinâmica, efeitos avançados, múltiplos backends gráficos mantidos e metas de latência competitiva.

## 7. Roteiro do M2

1. Aprovar o recorte e prototipar a mesma cena texturizada na janela e fora da tela para decidir a API, os shaders e a execução dos testes gráficos (A6).
2. Carregar um BSP29 via `fs/` e validar textura, lightmap e profundidade com câmera e quadros fixos (A2, A6).
3. Compartilhar a sessão do M1, preparar entidades e jogadores a partir dos snapshots e mostrar o primeiro quadro ao vivo, incluindo a troca de mapa (A1, A2, A4).
4. Ler o QWD clássico, controlar o relógio e validar pausa, retomada, fim e troca de mapa em playback (A3, A4).
5. Ligar os fluxos da interface ao cliente e revisar o HUD na janela (A5).
6. Rodar a matriz, testar conteúdo inválido e repetir a regressão do M1 (A6, A7).

## 8. Riscos

| Risco | Como reduzir |
|---|---|
| O teste fora da tela vira um segundo renderizador ou depende do desktop | Compartilhar a preparação e o desenho da cena. Variar só o destino do quadro e validar a execução sem janela no primeiro protótipo |
| Diferenças de driver tornam a comparação de imagem instável | Fixar câmera, tempo, resolução e recursos. Verificar regiões com tolerância e preservar a captura em caso de falha |
| A troca de mapa mistura snapshots e recursos de dois mapas | Limpar a cena junto com o estado por mapa e testar a transição ao vivo e no QWD |
| O mapa ou modelo existe no servidor, mas falta no ambiente de playback | Fixar a lista de recursos e a origem das amostras. Usar conteúdo disponível localmente e informar o caminho que falta |
| Um QWD de outra variante é interpretado como clássico, ou comandos gravados disparam efeitos de rede | Validar enquadramento e limites do leitor. Cobrir arquivo truncado e bloquear envios na execução do playback |
| A busca por fidelidade visual ou por um HUD completo atrasa o primeiro quadro | Fechar o recorte de conteúdo e revisar o HUD mínimo com os fluxos de A5 |

## 9. Decisões pendentes

| # | Decisão | Recomendação para revisão |
|---|---|---|
| M2-D1 | API de renderização do M2 | **Decidida: Vulkan 1.3 direto** (D3 mantida). SDL_GPU comparado e descartado; detalhes e referência ao nextquake em `docs/estudos/m2-d1-prototipo-api.md`. |
| M2-D2 | Linguagem e compilação dos shaders (D4) | **Decidida: GLSL + glslangValidator**, SPIR-V embutido no binário no build (já implementado). O Slang gerou SPIR-V idêntico e continua como opção. A D4 da v1 registra o GLSL como padrão do M2. |
| M2-D3 | Framework e desenho inicial da interface (D5 e aplicação da D13) | **Decidida: RmlUi** com backend Vulkan próprio para menus, controles de reprodução e HUD; tudo isso entra no critério de saída do M2 (A5). Até o RmlUi entrar, o HUD provisório é um desenhador de quads próprio. Dear ImGui só em ferramentas de desenvolvimento. |
| M2-D4 | Controle de câmera e escolha do ponto de vista | **Decidida:** uma câmera por vez, no olho do jogador acompanhado (origem + 22 e ângulos do usercmd `PF_COMMAND`), ao vivo e na demo. Câmera livre quando: o jogador acompanhado some do lote mais novo de `playerinfo` (sai, morre fora do PVS ou deixa de ser enviado), não há ângulos (`PF_COMMAND` ausente: mantém os últimos e marca no HUD) ou o mapa troca (volta ao primeiro jogador atual do novo mapa; sem nenhum, câmera livre no `info_player_start`). Aceite: casos de demo (feito) e ao vivo, conferindo olho e ângulos contra o estado recebido. |
| M2-D5 | Recorte dos formatos e efeitos visuais | **Decidida:** o aceite inclui o mundo BSP29 e BSP2, **submodelos BSP** (portas e plataformas, exigidos pelo escopo, ainda não implementados), lightmaps estáticos com lightstyles e entidades e jogadores MDL sem interpolação nem cores do jogador. Coordenadas estendidas com RD entram no aceite, porque a matriz D11 aprovada exige um mapa de coords estendidas e um que precise de RD. Céu e água simples, sem região de pixel. Sem partículas nem luzes dinâmicas. A matriz D11 fica como aprovada. |
| M2-D6 | Plataformas do cliente, executor gráfico e tolerância das capturas | **Decidida:** janela nativa no Windows (comprovada) e capturas fora da tela no Linux com lavapipe no CI. O ambiente de captura fica fixo: versões de Mesa, loader e camadas de validação registradas no relatório. Métrica por pixel: a maior diferença entre os canais RGB, no máximo 2. Limite: 99,5% dos pixels **dentro de cada região exigida pela A2**. Capturas que falham ficam guardadas como artefato. As referências só são regeneradas por comando explícito. |
| M2-D7 | Amostras de QWD e recursos para a matriz | **Decidida:** no CI, só dados GPL ou sintéticos. O BSP sintético do smoke cresce para cobrir BSP2, superfícies texturizadas, oclusão e um MDL de entidade e outro de jogador. Localmente: mapas id (pak0/pak1) e um QWD do M1 com jogadores e troca de mapa (`pub1b.qwd`), com checksums dos arquivos e dos recursos, versões e configurações dos servidores do piloto registrados no relatório. |
