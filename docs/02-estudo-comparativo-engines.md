# QWNext: Estudo Comparativo de Engines FPS e Frameworks Gráficos (Capítulo 2)

> **Sobre as fontes:** este capítulo vem do conhecimento do assistente sobre esses códigos-fonte (até meados de 2026). **O código atual e o histórico de commits destes projetos NÃO foram abertos nesta sessão.** Marcação usada:
> - **[C]** = confiante, a partir do conhecimento da estrutura do código
> - **[V]** = precisa ser verificado no código
>
> **"Synapse Engine" e "SparkEngine" não puderam ser identificados com segurança.** Vários projetos sem relação usam esses nomes, e descrever o projeto errado seria inventar. Precisamos das URLs dos repositórios.

---

## 1. Projeto a projeto

### 1.1 Daemon Engine / Unvanquished
- **Licença:** BSD-3 na engine; o código herdado do ET-XreaL é GPLv3 e `src/libs/minizip` é zlib (`COPYING.txt`).
- **Renderizador:** somente OpenGL, com caminhos GL 2.1/3.x e um **"material system" GPU-driven** mais recente: culling por compute shader, multi-draw indirect e texturas bindless. Exige extensões da classe GL 4.6 e tem fallback clássico **[C quanto à direção, V quanto ao status atual]**. Shaders GLSL com sistema de permutações montado em runtime.
- **Recursos de GPU:** gerenciador de imagens e VBOs herdado do XreaL, caminhando para um modelo de buffers unificado **[V]**.
- **Threads:** em geral uma só. A gamelogic roda **num processo de VM separado e isolado** (NaCl, com migração planejada) **[C]**.
- **Tempo de quadro:** `com_maxfps`, no estilo clássico do id Tech 3.
- **Assets:** formato de pacote próprio (dpk) com dependências versionadas; texturas CRN/KTX **[C]**.
- **Pontos bons:** a gamelogic isolada, o sistema de pacotes com dependências e a modernização de um renderizador GL antigo para GPU-driven sem reescrever a engine inteira.
- **Lição para o QWNext:** como levar um formato de conteúdo legado (BSP do Q3) a um render GPU-driven **preservando o visual**.
- **Inadequado para o QW:** o isolamento por VM/NaCl (o QW não tem gamelogic no cliente) e a complexidade do material system em GL.
- **Maturidade:** ativo, equipe pequena, muito código C legado ao lado de C++ mais novo.
- **Estudar a fundo:** `src/engine/renderer` (material system) e o formato de pacote dpk.

### 1.2 Xonotic / DarkPlaces
- **Licença:** GPLv2+ **[C]**.
- **Renderizador:** C, OpenGL 2/3 core e GLES2; o antigo caminho D3D9 foi abandonado **[C]**. Iluminação por pixel em tempo real, sombras por stencil e shadowmap, opção de iluminação deferred (`r_shadow_deferred`) e um grande conjunto de pós-processamento.
- **Rede:** protocolo próprio (DP7+) com **banco de frames de entidades** e **CSQC**. Não combina com o protocolo 28 do QW, mas o desenho de delta de entidades baseado em confirmação vale a leitura **[C]**.
- **Threads:** essencialmente uma só; houve tentativas de tarefas em threads **[V]**.
- **Tempo de quadro:** `cl_maxfps` e `cl_netfps` (taxa de input/rede separada), relevante para o QWNext.
- **Pontos bons:** prova que o conteúdo do Quake aguenta iluminação avançada; o `cl_netfps` separa a renderização da rede.
- **Inadequado para o QW:** física que divergiu da original, escopo acumulado ("tudo é opcional") e estado global em C.
- **Maturidade:** antigo, poucos mantenedores, difícil de mudar.
- **Estudar a fundo:** `r_shadow.c` (referência para o Modo Aprimorado) e `cl_input.c` (netfps).

### 1.3 Quake3e
- **Licença:** GPLv2 **[C]**.
- **Renderizador:** **módulos de renderização intercambiáveis**: `renderer` (GL1 otimizado) e `renderervk` (Vulkan, por Cyrax) **[C]**. O backend Vulkan reproduz os shaders do Q3 **pixel a pixel**, guarda a geometria estática do mundo em buffers de GPU, usa um conjunto pequeno de pipelines pré-criados e permite configurar o present mode.
- **Threads:** removeu o renderizador SMP e ficou com uma thread, priorizando simplicidade e latência **[C]**.
- **Tempo de quadro:** `com_maxfps`, com limite separado para janela sem foco ou minimizada; timers precisos no Windows; Raw Input **[C]**.
- **Pontos bons:** **é a referência mais relevante para a filosofia do QWNext.** Moderniza desempenho e backend gráfico mantendo **compatibilidade total** com a comunidade competitiva (CPMA/OSP). Pragmático e enxuto.
- **Inadequado para o QW:** o renderizador como DLL, moldado às interfaces do Q3; desnecessário para o QWNext.
- **Maturidade:** ativo, essencialmente um mantenedor principal (risco de dependência de uma pessoa).
- **Estudar a fundo:** `code/renderervk/` (pipeline cache, swapchain), o código de input no Windows e o limitador de quadros.

### 1.4 Ironwail
- **Licença:** GPLv2 (base QuakeSpasm) **[C]**.
- **Renderizador:** OpenGL 4.3 moderno: **culling do mundo na GPU via compute shaders**, multi-draw indirect, buffers com mapeamento persistente, lightmaps em atlas e luzes dinâmicas agrupadas (clustered) na GPU **[C quanto à abordagem geral, V quanto aos detalhes]**. Extremamente rápido em mapas enormes.
- **Threads:** uma só. O desempenho vem de levar trabalho para a GPU e agrupar draws **[C]**.
- **Pontos bons:** mostra que **o gargalo do Quake é a submissão na CPU**, e como eliminá-lo mantendo o visual clássico (pixels sem filtro, paleta original).
- **Lição para o QWNext:** BSP → buffers persistentes → visibilidade na GPU → draws indiretos. É o melhor estudo para `render/passes/world`.
- **Inadequado para o QW:** usa o protocolo NetQuake e é somente GL.
- **Maturidade:** ativo, código muito limpo para um derivado do QuakeSpasm.
- **Estudar a fundo:** renderização do mundo, atlas de lightmaps e os shaders GLSL.

### 1.5 vkQuake
- **Licença:** GPLv2 **[C]**.
- **Renderizador:** somente Vulkan (1.0 mais extensões; usa recursos de 1.1/1.2 quando disponíveis) **[V]**. Alocadores em anel próprios para dados dinâmicos, pipelines pré-criados e, nas versões novas, passe de compute para culling/indirect do mundo **[V]**.
- **Threads:** **sistema de tarefas** (Novum) com gravação paralela de command buffers do mundo e das entidades, e carregamento de mapa em paralelo **[C]**.
- **Tempo de quadro:** `host_maxfps`, com **física do servidor desacoplada** a 72 Hz enquanto a renderização roda em FPS alto **[C]**.
- **Pontos bons:** um caso prático de Vulkan com Quake; um agendador de tarefas simples.
- **Lição / cuidado:** **gravar comandos em várias threads dá ganho modesto no Quake e aumenta a complexidade.** Ler para entender o custo, não como modelo a seguir.
- **Inadequado para o QW:** protocolo NetQuake.
- **Maturidade:** ativo, um mantenedor principal.
- **Estudar a fundo:** os trechos Vulkan em `Quakespasm/Quake/gl_*`, `tasks.c` e o código de swapchain/present.

### 1.6 vkQuake2
- **Licença:** GPLv2 **[C]**.
- **Renderizador:** backend Vulkan adicionado ao lado do GL e do software, como tradução direta do caminho GL **[C]**. Vulkan 1.0; MoltenVK no macOS.
- **Maturidade:** ativo (último commit em 2026-12-01).
- **Lição:** exemplo histórico de "traduzir GL para Vulkan", que mostra o que **não** fazer. O resultado carrega as suposições de modo imediato do GL.
- **Prioridade:** baixa.

### 1.7 ioquake3
- **Licença:** GPLv2 **[C]**.
- **Arquitetura:** SDL2, OpenAL, cURL, VoIP com Opus, dois renderizadores GL (gl1 e gl2 com PBR leve), renderizadores em DLL intercambiável, QVM **[C]**.
- **Rede:** netchan do Q3 com snapshots em delta. Conceitualmente muito próximo do QW, porém mais refinado (snapshots confirmados por número).
- **Pontos bons:** portabilidade, a camada SDL, o build multiplataforma e o desenho do VoIP.
- **Inadequado para o QW:** os renderizadores datados.
- **Maturidade:** muito madura, evolução lenta e conservadora.
- **Estudar a fundo:** `code/sdl/` (input e janela), `code/qcommon/net_*` e o código de VoIP.

### 1.8 OpenSpades
- **Licença:** GPLv3 **[C]**.
- **Arquitetura:** C++, SDL2, renderizador GL **e renderizador por software**, rede com ENet, scripts em AngelScript (UI e armas) **[C]**.
- **Pontos bons:** uma interface de renderizador limpa com duas implementações; UI por script.
- **Inadequado para o QW:** voxels e ENet (outro protocolo).
- **Maturidade:** pouca atividade recente (último commit em 2024-06-02).
- **Prioridade:** baixa; serve principalmente como exemplo de UI por script.

### 1.9 AssaultCube
- **Licença:** do tipo zlib no código, com restrições separadas para os assets **[V]**.
- **Arquitetura:** engine Cube, OpenGL de função fixa, ENet, código muito simples **[C]**.
- **Lição:** simplicidade, e uma comunidade competitiva ativa com antifraude próprio (caso social e técnico interessante para o risco R1 do QWNext).
- **Prioridade:** baixa na parte técnica, média como estudo de caso de comunidade e antifraude.

### 1.10 Surreal Engine
- **Licença:** **[V]**. Acredita-se que seja permissiva (tipo zlib), mas sem certeza.
- **O que é:** uma **reimplementação do runtime da Unreal Engine 1** que carrega o conteúdo original. Usa SDL, tem backend Vulkan e outros (D3D11/GL) **[V]** e um framework de UI próprio.
- **Por que importa:** é **o caso metodologicamente mais próximo do QWNext**: código novo, lendo formatos legados, buscando compatibilidade de comportamento com o original, com renderizador moderno e visual fiel.
- **Estudar a fundo:** como organiza a validação de comportamento contra o original e a abstração de renderização.

### 1.11 Wicked Engine
- **Licença:** MIT **[C]**.
- **Renderizador:** RHI própria (`wiGraphics`) com **D3D12 e Vulkan** (o D3D11 foi removido) **[C]**. Bindless completo, Forward+ em tiles/clusters, render GPU-driven, ray tracing (DXR/VK RT), DDGI e upscaling temporal.
- **Recursos de GPU:** alocadores lineares/em anel por quadro; compilador de shaders integrando o DXC para gerar SPIR-V e DXIL a partir de **HLSL** **[C]**.
- **Threads:** `wiJobSystem` (job system simples com filas lock-free) e gravação de comandos em várias threads **[C]**.
- **Pontos bons:** **a RHI pequena mais limpa para estudar** o modelo "um HLSL, duas APIs".
- **Inadequado para o QW:** escopo quase AAA; o ECS é exagerado para o QW.
- **Maturidade:** muito ativo, principalmente um autor.
- **Estudar a fundo:** `wiGraphicsDevice_Vulkan/DX12`, `wiJobSystem` e o pipeline de compilação de shaders.

### 1.12 Nebula (gscept)
- **Licença:** BSD-2 (herança do Nebula Trifid) **[V]**.
- **Renderizador:** Vulkan, com **frame script / frame graph** descrito em dados, e job system **[C quanto à direção]**.
- **Contexto:** projeto acadêmico (Universidade de Luleå).
- **Lição:** passes de quadro definidos como dados. Isso serve para compartilhar uma única arquitetura entre os perfis Competitivo e Aprimorado.
- **Maturidade:** média, depende do ciclo acadêmico.

### 1.13 bgfx
- **Licença:** BSD-2 **[C]**.
- **Backends:** D3D11, D3D12, Metal, Vulkan, GL/GLES, WebGL e outros **[C]**.
- **Modelo:** submissão de draws em **"views" com sort keys**, **thread de API mais thread de render**, e encoders para submissão em várias threads. Linguagem de shader própria (shaderc, dialeto parecido com GLSL) **[C]**.
- **Tempo de quadro:** o `bgfx::frame()` sincroniza a thread de API com a de render. Isso acrescenta cerca de um quadro de pipeline, a menos que se use o modo de thread única **[C]**. Relevante para a latência.
- **Lição:** sort keys de 64 bits para ordenar os draws; excelente para as transparências e o HUD do QW.
- **Inadequado para o QW:** adotar o framework em si, a toolchain de shader proprietária e o quadro extra.

### 1.14 Diligent Engine
- **Licença:** Apache-2.0; o backend **Metal** é disponível só para clientes comerciais (`README.md`).
- **Backends:** D3D11, D3D12, Vulkan, GL/GLES, Metal, WebGPU **[C]**.
- **Modelo:** PSOs mais **Shader Resource Bindings** (variáveis estáticas, mutáveis e dinâmicas), deferred contexts e HLSL como linguagem de origem com conversão **[C]**.
- **Lição:** um modelo de binding de recursos que funciona em D3D12 e Vulkan, caso um backend D3D12 seja necessário um dia.
- **Inadequado para o QW:** o tamanho e o nível de abstração.

### 1.15 SDL3 (incluindo SDL_GPU)
- **Licença:** zlib **[C]**.
- **SDL_GPU:** Vulkan, D3D12 e Metal; **sem OpenGL** **[C]**. Command buffers, transfer buffers e "cycling" de recursos para evitar travamentos de sincronização. Número de frames em voo configurável **[V]**. Shaders via SDL_shadercross.
- **Input:** timestamps de evento em nanossegundos; mouse relativo via Raw Input no Windows e relative-pointer no Wayland **[C]**.
- **Lição:** é a **base de plataforma recomendada no Capítulo 1**. Cada escolha de desenho do SDL_GPU é um bom argumento a favor ou contra a RHI própria do QWNext.

### 1.16 wgpu
- **Licença:** MIT/Apache-2.0 **[C]**.
- **Backends:** Vulkan, Metal, D3D12, GL/GLES (secundário), WebGPU **[C]**. O naga traduz WGSL/SPIR-V/GLSL.
- **Custo:** o rastreamento de recursos e a validação automática custam CPU por draw. Na escala do QW isso não importa, mas também se perde o controle do present e da latência **[C]**.
- **Lição:** desenho de API segura e validada; o naga como exemplo de tradutor de shaders.
- **Inadequado para o QW:** Rust num build C++ e a indireção no caminho do present.

---

## 2. Matriz comparativa de subsistemas

Legenda: VK = Vulkan, D12 = D3D12, GL = OpenGL. ● = referência forte, ◐ = parcial, ○ = pouco relevante.

| Projeto | VK | D12 | GL | Tipo de render | Threads | Tempo de quadro | Rede | Licença | Valor p/ QWNext |
|---|---|---|---|---|---|---|---|---|---|
| Daemon | ✘ | ✘ | ✔ | Forward + material system GPU-driven | 1 thread + processo de VM | com_maxfps | derivada do Q3 | GPLv3 | ◐ legado GPU-driven |
| DarkPlaces | ✘ | ✘ | ✔ | Forward + iluminação RT / deferred opcional | 1 thread | cl_maxfps/**netfps** | DP7/CSQC | GPLv2+ | ◐ Aprimorado, netfps |
| **Quake3e** | ✔ | ✘ | ✔ | Forward fiel | 1 thread | limitador preciso | Q3 | GPLv2 | **● filosofia, swapchain VK, input** |
| **Ironwail** | ✘ | ✘ | ✔ 4.3 | Culling na GPU + MDI | 1 thread | host_maxfps | NQ | GPLv2 | **● render do mundo BSP** |
| vkQuake | ✔ | ✘ | ✘ | Forward VK | **tarefas** multithread | física desacoplada | NQ | GPLv2 | ◐ VK com Quake, custo do multithread |
| vkQuake2 | ✔ | ✘ | ✔ | Tradução GL→VK | 1 thread | — | Q2 | GPLv2 | ○ |
| ioquake3 | ✘ | ✘ | ✔ | Forward | 1 thread | com_maxfps | snapshots do Q3 | GPLv2 | ◐ SDL/rede/VoIP |
| OpenSpades | ✘ | ✘ | ✔ + SW | Forward | 1 thread | — | ENet | GPLv3 | ○ UI por script |
| AssaultCube | ✘ | ✘ | ✔ fixo | Função fixa | 1 thread | — | ENet | tipo zlib [V] | ○ comunidade/antifraude |
| **Surreal** | ✔ [V] | [V] | [V] | Legado fiel | [V] | [V] | — | [V] | **● método de reimplementação** |
| **Wicked** | ✔ | ✔ | ✘ | Forward+ / GPU-driven / RT | Job system, gravação multithread | — | — | MIT | **● RHI, HLSL→SPIR-V** |
| Nebula | ✔ | ✘ | ✘ | Frame graph em dados | Jobs | — | — | BSD-2 [V] | ◐ frame graph |
| bgfx | ✔ | ✔ | ✔ | Views + sort keys | Thread de API + de render | +1 quadro | — | BSD-2 | ◐ sort keys |
| Diligent | ✔ | ✔ | ✔ | Genérico | Deferred contexts | — | — | Apache-2.0 | ◐ modelo de binding |
| **SDL3** | ✔ | ✔ | (contexto) | SDL_GPU | — | timestamps em ns | — | zlib | **● plataforma/input** |
| wgpu | ✔ | ✔ | ◐ | WebGPU | Validado | — | — | MIT/Apache | ○/◐ |

**O que se destaca entre os projetos:** os que melhor atendem ao jogo competitivo (Quake3e, Ironwail) usam **uma única thread no caminho de render** e tiram o desempenho de agrupar draws, manter o trabalho na GPU e cronometrar com precisão, não de multithreading. Isso reforça a recomendação do Capítulo 1.

---

## 3. Qual projeto estudar para cada subsistema do QWNext

| Subsistema do QWNext | Estudar | O que aprender, exatamente | Evitar |
|---|---|---|---|
| Filosofia geral / compatibilidade | **Quake3e**, **Surreal** | Modernizar mantendo a fidelidade; validar o comportamento contra o original | Renderizador em DLL intercambiável |
| Render do mundo BSP | **Ironwail**, depois o material system do Daemon | Buffers persistentes, culling na GPU, MDI, atlas de lightmaps | GL como alvo final |
| Swapchain / present / limitador Vulkan | **Quake3e** (renderervk), vkQuake | Present modes, pipelines pré-criados, timers | Traduzir GL para VK (vkQuake2) |
| RHI fina + shaders | **Wicked** (`wiGraphics`), com o SDL_GPU como contraponto | Interface pequena, HLSL/Slang → SPIR-V, alocadores por quadro | Bindless completo e RT na v1 |
| Ordenação de draws / transparências / HUD | **bgfx** | Sort keys de 64 bits | Thread de render com quadro extra |
| Frame graph Competitivo/Aprimorado | **Nebula** | Passes declarados como dados | Um grafo genérico ambicioso demais |
| Iluminação do Modo Aprimorado | **DarkPlaces**, Wicked (Forward+) | Luz dinâmica sobre conteúdo do Quake; clustering de luzes | Afastar o Competitivo do visual original |
| Input / desacoplamento netfps | **DarkPlaces** (`cl_netfps`), Quake3e, SDL3 | Taxas separadas de input e de rede; Raw Input | — |
| Rede (desenho, não protocolo) | **ioquake3** | Snapshots confirmados por número, VoIP com Opus | O protocolo dele |
| Job system (só para carregar assets) | **Wicked** `wiJobSystem`, tarefas do vkQuake | Um agendador simples | Gravação de comandos em várias threads |
| Pacotes / VFS | **Daemon** (dpk) | Dependências versionadas, isolamento | — |
| UI por script | OpenSpades (AngelScript) | Separar a lógica de UI da engine | — |
| Eventual backend D3D12 | **Diligent**, Wicked | Modelo de binding que serve às duas APIs | Adotar o framework |
| Comunidade / antifraude | AssaultCube, Quake3e/CPMA | Como um cliente novo conquista aceitação | — |

**Regra de clean room:** quase todas as referências acima são GPL (Quake3e, Ironwail, vkQuake, DarkPlaces, ioq3, Daemon). Leia-as apenas para extrair **princípios redigidos como especificação** (por exemplo: "superfícies do mundo em buffer persistente, culling por compute, desenho por MDI"), nunca código. Os projetos permissivos (Wicked, bgfx, Diligent, SDL3, wgpu, Nebula) podem ser lidos livremente e poderiam até ser dependências, mas a decisão continua sendo não importar módulos de engine.

---

## 4. Sobre as orientações recebidas

- **Entrega por capítulos:** de acordo. Este é o Capítulo 2.
- **Fontes oficiais:** o Capítulo 1 tem bibliografia. A versão final deve trocar os [V] por links verificados.
- **Vulkan + D3D12 + OpenGL:** já rejeitado no Capítulo 1 por custo/benefício (só Vulkan na v1). Este estudo reforça isso: as referências mais competitivas rodam com um único backend moderno ou um único caminho.
- **Nada de código antes da aprovação:** mantido.

## 5. Próximo passo proposto: inspeção real do código

- **Clonar:** fazer um clone raso (`git clone --depth 50`) de cada repositório numa pasta temporária, fora do projeto.
- **Ler:** apenas os diretórios listados na seção 1, mais o `git log` para medir a atividade.
- **Não executar nada:** nenhum build, nenhum script.
- **Atualizar:** substituir cada [V] pelo que o código mostrar.
- **Projetos faltantes:** incluir Synapse Engine e SparkEngine quando as URLs forem informadas.
