# Menu QWNext · direção de transmissão

O menu trata o mundo 3D como a imagem principal. A navegação ocupa uma faixa fina no topo. Na abertura, a ação **Jogar / Assistir** domina a coluna esquerda e uma moldura aberta à direita deixa a cena aparecer. As páginas de consulta ampliam a superfície de trabalho. O [PR MenuQC do ezQuake](https://github.com/QW-Group/ezquake-source/pull/1332) é a referência de partida para a ambição do menu.

## Paleta e tipografia

| Uso | Cor |
| --- | --- |
| Fundo da barra e campos | `#081117` |
| Painéis sobre o jogo | `#0e1b23ed` |
| Divisórias e bordas | `#384d59` |
| Texto principal e secundário | `#eef6fb` e `#acbeca` |
| Ação principal, seleção e conexão rápida | `#c8fa60` |
| Atenção e conexão intermediária | `#ffd07b` |
| Conexão lenta e destaque de saída | `#ff9a8c` e `#e38e80` |

Oxanium em negrito na marca, nos títulos e nos números de leitura rápida. DejaVu Sans nos nomes e nos controles. Os arquivos já são registrados em `src/ui/rml.cpp`. O contraste vem das superfícies azul-carvão de alta opacidade sob o texto, dos contornos finos e da ação principal em lima.

## Telas e movimento

| Tela | Composição e estados |
| --- | --- |
| Início | Jogar / Assistir leva à lista de servidores. Demos e Ajustes ficam logo abaixo. Acesso direto mantém a conexão por endereço e a abertura por caminho. Voltar à sessão aparece quando existe uma origem. A barra superior mantém Sair acessível. |
| Servidores | Tabela de cinco colunas com servidor, mapa, modo, jogadores atuais/máximo e ping. O rótulo **Em partida** acompanha o nome e deixa o modo visível. As barras exibem três níveis em conjunto com o valor em ms. Atualizar, filtros e mensagem de consulta ficam acima da tabela. |
| Demos | Lista rolável com nome da gravação, metadados e ação Reproduzir na própria linha. O estado vazio indica onde colocar gravações. |
| Ajustes | Identidade e cores dos jogadores em uma coluna, vídeo e interface na outra. Tela cheia, HUD e V-sync usam chaves com texto de estado. Campo de visão e resolução 3D usam trilhos preenchidos e botões de passo. |
| Console e HUD | Continuam nos documentos atuais. A ordem entre menu e console segue o controle de `Screens`. |

`#map-preview` delimita a futura prévia do mapa com quatro cantos e uma legenda. Seu interior é transparente e mostra o quadro que o cliente já desenha, quando há uma cena. A área lateral é reduzida em janelas menores e a moldura some até 640 dp. Os ajustes passam para uma coluna até 850 dp. As listas rolam dentro de seus painéis. A faixa de mensagens fica acima da barra inferior do HUD.

Sobreposição, foco e pressionamento usam mudanças de cor e borda. As transições duram 140 ms. Chaves animam o deslocamento do indicador por margem e medidores interpolam a largura. Os cabeçalhos de página têm uma entrada de opacidade de 220 ms. Para um modo de movimento reduzido futuro, o cliente pode aplicar uma classe ao documento e definir `animation: none` e `transition: none` nesses elementos.

## Contrato com o cliente

| Área | Dados e eventos existentes |
| --- | --- |
| Documento | Modelo `menu`. `page` aceita `home`, `servers`, `demos` e `settings`. A navegação atribui o valor pelo binding. `session` preenche `#session`. `status` preenche um único `#status`. |
| Acesso direto | `input` em `#field`, `can_resume` em `#resume`; `action('open')`, `action('resume')` e `action('quit')`. A digitação e Enter em Início continuam passando pelo cliente. |
| Servidores | `browse`, `filter` e `servers[]` com `addr`, `name`, `map`, `mode`, `players`, `ping` e `live`. Atualização por `action('refresh')`, filtros por `action('filter', valor)` e conexão por `action('pick', s.addr)`. O modo jogador/espectador vem da preferência `spectator` vigente no cliente. |
| Demos | `demos[]` com `path`, `name` e `info`; `action('pick', d.path)` reproduz a gravação escolhida. |
| Ajustes | `name`, `fullscreen`, `show_hud`, `vsync`, `fov`, `scale`, `teamcolor` e `enemycolor`. Cada botão chama `action` com seu próprio ID. A edição do nome continua pelo teclado e pela validação do cliente. Os trilhos seguem os intervalos de 60–130° e 25–100%. |

IDs do menu procurados por `Screens::buttonCentre` e preservados: `open`, `resume`, `quit`, `refresh`, `fullscreen`, `hud`, `vsync`, `fov-down`, `fov-up`, `scale-down`, `scale-up`, `teamcolor` e `enemycolor`. Os demais IDs do menu original também continuam presentes: `topbar`, `logo`, `session`, `page`, `field`, `status`, `cards`, `demos`, `name`, `f-all`, `f-players`, `f-1on1`, `f-2on2`, `f-4on4` e `f-ffa`. A primeira célula de cada linha de servidor contém o elemento `card` e cada gravação usa `demo`, usados por `Screens::firstCentre`. A ação de conexão está na linha inteira. O ID `log` continua pertencendo ao console atual.

O RmlUi 6.3 converte o prefixo numérico de `Card::ping` (por exemplo, `42 ms`) ao compará-lo com os limiares. Até 50 ms acendem três barras, de 51 a 100 ms acendem duas e acima de 100 ms acende uma. A classificação depende do formato atual do cliente. Se o formato mudar, exponha um inteiro `ping_ms` e use-o nas três expressões. Nomes, modos e mensagens `session`, `status`, `browse` e `d.info` vêm da fonte correspondente. Mensagens em inglês que o cliente ainda gera precisam ser localizadas na origem.

## Como integrar

1. Para avaliar sem substituir o menu do repositório, monte uma cópia temporária de `ui/`. Copie `ui/concept/menu.rml` e `ui/concept/menu.rcss` juntos para `rml/` nessa cópia, preservando as pastas `fonts/` e `rcss/` e os documentos de console e HUD. Inicie `qwnext --ui <cópia-temporária> --basedir <pasta-do-Quake>`.
2. Para adoção, leve os dois arquivos ao caminho de produção `ui/rml/`, com `menu.rml` e `menu.rcss` lado a lado, e inclua ambos no pacote de distribuição. Assim `Screens::create` continua carregando `<uiDir>/rml/menu.rml` e o link relativo resolve a folha.
3. Exercite a conexão manual, o clique na linha inteira, os filtros, a abertura de demo, o retorno à sessão, os controles de ajuste e o console sobreposto. Use `--selftest-page settings|demos|servers|console <captura.ppm>` com uma página por execução. Em servidores, o teste integrado exige resposta de pelo menos um servidor. Verifique também a leitura com a interface aberta sobre mapas claros e escuros.
4. Quando houver navegação completa pelo teclado, encaminhe Tab e as teclas de ativação ao RmlUi e preserve o tratamento atual de Enter, Backspace e digitação nas páginas que os consomem. O estilo de foco já está definido. Os controles de ajuste usam cliques nos botões existentes. Arrastar o trilho exigiria eventos e uma ação que receba o valor absoluto.
5. Para integrar a prévia, obtenha posição e tamanho de `#map-preview` após o layout e a cada redimensionamento. Use esse retângulo para a composição da câmera do mapa sob o documento. Em janelas compactas, suspenda a prévia quando a moldura estiver oculta.

## Compatibilidade RCSS

O mock usa variáveis e media queries do RmlUi 6.3, layout flex com margens, tabela com valores de `display` explícitos e bindings RML existentes. A transição linear usa o nome `linear-in-out` do parser do RmlUi. O gradiente reto `horizontal-gradient` é um decorador feito com cor por vértice e funciona com o backend atual. `linear-gradient` com shader, `box-shadow` e `transform` existem no RCSS 6.3, mas o backend de overlay em `src/ui/rml.cpp` não implementa as interfaces de shader, composição em camadas e matrizes necessárias para esses efeitos. Por isso a profundidade vem da transparência e das bordas, e a animação usa propriedades que o overlay desenha diretamente.

[Código do RCSS no RmlUi 6.3](https://github.com/mikke89/RmlUi/blob/6.3/Source/Core/StyleSheetSpecification.cpp) · [Notas da versão 6.3](https://github.com/mikke89/RmlUi/releases/tag/6.3) · [Gradientes retos no RmlUi](https://mikke89.github.io/RmlUiDoc/pages/rcss/decorators/gradient.html)
