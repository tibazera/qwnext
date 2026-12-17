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
| M2-D1 | API de renderização do M2 | Começar o protótipo com Vulkan 1.3 direto atrás de uma interface fina, alinhado à D3 da v1. Comparar com SDL_GPU usando Vulkan na mesma cena. Decidir após medir o esforço de integração e comprovar janela, captura fora da tela e diagnóstico de falhas. |
| M2-D2 | Linguagem e compilação dos shaders (D4) | Prototipar Slang para SPIR-V. Comparar com HLSL + DXC se a integração com a API ou o build pesar no M2. |
| M2-D3 | Framework e desenho inicial da interface (D5 e aplicação da D13) | Avaliar RmlUi para menus e controles, com Dear ImGui reservado às ferramentas se necessário. Aprovar o layout do HUD mínimo com A5 e estudar a referência broadcast em etapa posterior. |
| M2-D4 | Controle de câmera e escolha do ponto de vista | Começar com uma câmera por vez. Validar uma vista de espectador ao vivo com os dados que o servidor entrega e escolher como posicionar a câmera com os dados disponíveis nos QWDs do M1. |
| M2-D5 | Recorte dos formatos e efeitos visuais | Partir de BSP29, MDL e superfícies opacas com lightmaps estáticos. Decidir se BSP2, o caso de coordenadas estendidas com RD e efeitos como água e céu entram no aceite do M2. A matriz de lançamento segue a D11. |
| M2-D6 | Plataformas do cliente, executor gráfico e tolerância das capturas | Propor validação inicial da janela no Windows e testar renderização fora da tela no Linux com um driver de software, se a API escolhida permitir. Fixar o ambiente, as regiões e as tolerâncias a partir das primeiras capturas. |
| M2-D7 | Amostras de QWD e recursos para a matriz | Fixar versões e checksums de uma demo clássica com jogadores e troca de mapa, dos mapas, dos modelos e dos servidores do piloto. Preferir recursos com redistribuição permitida para a automação. |
