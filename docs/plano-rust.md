# Reescrita do QWNext em Rust

## Objetivo e referência

Reescrever o cliente e o servidor local preservando os recursos atuais, formatos, comandos, configurações, protocolos, aparência e sensação de movimento. Segurança de memória é o objetivo técnico; ganhos de FPS ou latência precisam ser medidos.

- Branch de integração: `rust` (Git não aceita `/rust` como nome de branch).
- Base inicial: `3a6c016`, versão preparada 0.1.6, da branch `feature/configs-menu-minimap`.
- A base C/C++ permanece como referência executável durante a migração.
- O release 0.1.6 e o merge da PR1 são trabalho separado ainda pendente; reconciliar correções posteriores antes de declarar paridade.
- Responsáveis: **Fellipe** e **Nós (Tiago + Codex)**.
- Este documento planeja a implementação; ainda não existe uma implementação Rust validada.

## Organização do trabalho

As primeiras entregas ficam com Fellipe. As áreas difíceis são divididas entre os dois responsáveis. Cada pessoa trabalha numa branch curta derivada de `rust`, por exemplo `rust/fellipe-protocolo` e `rust/tiago-predicao`; integrar por PR em `rust`.

Antes de iniciar uma dupla de tarefas, combinar tipos de entrada/saída, erros, ownership, exemplos e limites. O dono do módulo publica o contrato; o consumidor revisa antes da implementação. Alterações no contrato exigem alinhamento dos dois. Não editar os mesmos arquivos em paralelo.

Não criar todas as crates antecipadamente. Começar com um workspace em `rust/` e extrair módulos/crates apenas quando a fronteira estiver definida. Os nomes de diretórios abaixo são propostas de ownership, não uma arquitetura já aprovada por implementação.

## Sequência e distribuição

| Etapa | Fellipe | Nós | Dependência / integração |
|---|---|---|---|
| 0 — Fundação | Workspace Cargo, toolchain fixada, build Windows/Linux, fmt/clippy/test em CI | Inventário de recursos e corpus de paridade a partir do cliente C/C++ | Fellipe inicia; nós preparamos as referências em paralelo |
| 1 — Entrada de dados | Leitores binários, protocolo e formatos de arquivos | Harness de comparação e casos de configurações/demos | Contrato de mensagens e assets antes das etapas seguintes |
| 2 — Sessão | UDP, netchan, QTV, browser, demos | Console, configurações/importação e estado do cliente | Tipos do protocolo da etapa 1 |
| 3 — Física e predição | BSP de colisão, hull traces, movimento e passos de simulação | Histórico de comandos, replay, reconciliação, interpolação e predição de armas | Estado de jogador e usercmd compartilhados; comparar por passo |
| 4 — VM e servidor | Interpretador QuakeC, memória da VM e validações | Builtins de CSQC, host do cliente, entidades e integração com cena | Contrato VM/builtins; VM segura antes de executar conteúdo remoto |
| 5 — Renderer | Dispositivo Vulkan, recursos GPU, sincronização, upload e apresentação | Cena, materiais, iluminação, efeitos, pós-processamento e integração do HUD | API de render e ciclo de vida definidos juntos |
| 6 — Interface | Backend de interface, fontes, texturas, layout/eventos | Telas, configurações, HUD, QWLeague, minimapa e transmissão | Escolher estratégia de RmlUi e manter aparência/comportamento |
| 7 — Servidor local | Host de servidor, rede, snapshots e execução da VM do servidor | Regras/integração KTX, bots, início/fim de partidas e fluxo de jogo local | Inventariar MVDSV/KTX antes de prometer substituição completa |
| 8 — Produto | Downloads, atualização e pacotes Linux | Input, áudio, pacing, pacotes Windows e integração final | Revisão cruzada dos limites de plataforma e segurança |
| 9 — Paridade | Revisão e correção das áreas feitas por nós | Revisão e correção das áreas feitas por Fellipe | Ambos aprovam matriz de recursos e comparação de desempenho |

As etapas indicam dependências, não obrigam aguardar a conclusão de uma área inteira: iniciar consumidores com fixtures após estabilizar o contrato. Não migrar todos os subsistemas simultaneamente.

## Escopo detalhado por área

### A. Fundação e inventário

**Fellipe:** arquivos Cargo, código inicial em `rust/`, toolchain e workflow Rust próprio. Preservar o workflow C/C++ de referência. Usar Rust seguro por padrão, erros explícitos e dependências justificadas. Não impor async, ECS ou multithreading sem necessidade medida.

**Nós:** matriz de recursos versionada com status `não iniciado / em implementação / validado`, identificando o comportamento C/C++, caso de teste e responsável. Cobrir jogo online/local, QTV, QWD/MVD, Speed Jump, multiview, captura, menus, arte, atualizador, configurações e extensões de protocolo. Mapear testes existentes em `tests/`.

**Concluído quando:** workspace compila em Windows/Linux e existe um primeiro teste de comparação reproduzível. Não redistribuir PAKs nem fixtures comerciais.

### B. Formatos, arquivos, protocolo e rede

**Fellipe — ownership proposto:** `rust/core/{binary,protocol,assets,net,demo}`. Referências: `src/proto/`, `src/fs/`, `src/net/`, `src/demo/`, parsers em `src/world/`. Preservar endian, extensões, sequências e reliable, timeouts, QTV, gravação/reprodução e busca de demos. Arquivos devem ter limites explícitos e leitura validada. Checksums de compatibilidade devem usar implementações estabelecidas e testes funcionais.

**Nós — ownership proposto:** `rust/compat/` e fixtures permitidas; executáveis/harness para comparar mensagens, estados e eventos com C/C++. Não alterar o parser de Fellipe para acomodar o harness.

**Contrato:** mensagens tipadas, estados de conexão, eventos de demo e assets validados. Erros de dados inválidos não podem abortar o processo.

**Concluído quando:** conexão e reprodução headless funcionam, dados truncados/malformados são rejeitados e os mesmos inputs produzem estados equivalentes. Downloads e contenção de caminhos exigem testes Windows/Linux, inclusive diferenças de filesystem.

### C. Física, colisão e predição — divisão da área crítica

**Fellipe — `rust/simulation/{collision,movement}`:** portar `src/world/pmove.cpp` e dados de colisão. Preservar constantes, precisão, ordem das operações, escadas, rampas, água, elevadores e regras de pulo.

**Nós — `rust/client/{prediction,commands,weapons}`:** portar integração de `src/client/live.cpp`, `ezpredict.cpp` e histórico de usercmd. Preservar coleta de input, re-jumps rápidos, replay, teleporte, respawn e correção de posição.

**Contrato:** função de passo com estado anterior, usercmd, duração, colisão e regras explícitas; saída com estado e eventos. Simulação não conhece janela, áudio ou Vulkan.

**Concluído quando:** comparar posição, velocidade, flags e eventos a cada passo contra C/C++; diferenças precisam de explicação e aceite. Exercitar perda de pacotes e latência. Não trocar cálculos por bibliotecas matemáticas que alterem resultados sem comparação.

### D. CSQC e VM

**Fellipe — `rust/vm/`:** loader/interpretador, globals, strings, entidades, saltos, orçamento de execução e limites de memória/profundidade. Referência `src/csqc/`.

**Nós — `rust/client/csqc/`:** builtins, `csqc_host`, entidades de cena e acesso permitido ao cliente. Separar falhas do módulo remoto de falhas do cliente.

**Contrato:** valores e identificadores validados, chamadas e erros tipados; nenhuma referência crua à memória do host.

**Concluído quando:** módulos compatíveis executam com os mesmos resultados e módulos inválidos não escapam dos limites. Compartilhar a VM com servidor só após confirmar as diferenças de bytecode/ABI exigidas por MVDSV/KTX.

### E. Renderer Vulkan — divisão da área crítica

**Fellipe — `rust/render/backend/`:** instância/dispositivo, swapchain, buffers/imagens, descriptors, pipelines, sincronização, upload e descarte. Referências `src/render/renderer.*` e integração de plataforma.

**Nós — `rust/render/features/`:** geometria de mundo/modelos, materiais, céu, luz, partículas, outlines, bloom, temporal/upscaling, multiview e captura. Preservar shaders existentes quando possível.

**Contrato:** handles próprios, descrição de cena, comandos e fronteiras de sincronização; lifetime GPU explícito. `unsafe` apenas em fronteiras auditáveis, com justificativas de validade.

**Concluído quando:** matriz de recursos gráficos validada por capturas equivalentes, Vulkan validation sem erros relevantes e tempos CPU/GPU medidos no mesmo hardware. FSR/DLSS precisam de decisão específica sobre bindings e dependências nativas; não presumir que portar o chamador elimina C/C++.

### F. Interface e recursos do cliente

**Fellipe — `rust/ui/backend/`:** escolher integração transitória ou substituição do RmlUi; fontes, entrada, layout, render de UI e recursos. Não escolher biblioteca nova sem uma prova com menu e HUD representativos.

**Nós — `rust/ui/screens/` e `rust/client/features/`:** telas, configs salvas/importação, temas, HUDs, minimapa, transmissão/diretor, teamplay, chat, Speed Jump e navegação de demos. Referências `src/ui/`, `ui/` e `src/client/`.

**Contrato:** estado da UI e eventos sem dependência de detalhes Vulkan; backend não implementa regras das telas.

**Concluído quando:** fluxos da matriz funcionam com teclado/mouse, layouts e temas são comparáveis e configurações anteriores continuam legíveis. Não substituir os formatos de config ou de runs sem migração explícita.

### G. Servidor local e regras — divisão da área crítica

**Fellipe — `rust/server/{host,network,snapshots}`:** substituir o host C e os serviços MVDSV necessários, handshake, ciclo de servidor, snapshots e integração da VM.

**Nós — `rust/server/{game,local}`:** inventariar e preservar recursos KTX, bots, regras de partida, comandos e integração do menu/local. Determinar o que é bytecode, biblioteca nativa ou processo antes da implementação.

**Contrato:** eventos/comandos entre cliente e servidor e API de entidades/regras; evitar dois modelos incompatíveis de física.

**Concluído quando:** partidas locais e bots da matriz funcionam, clientes de referência conectam quando aplicável e regras/eventos batem com MVDSV/KTX. Esta etapa não está concluída enquanto um servidor C ainda executar dentro do processo.

### H. Plataforma, áudio, input, atualização e distribuição

**Fellipe — `rust/platform/{download,update,linux}`:** downloads/art packs, atualizador e empacotamento Linux. Preservar validação de caminhos, hashes, recuperação de falhas e instalação dos PAKs do usuário.

**Nós — `rust/platform/{input,audio,window,windows}`:** janela, input, pacing, áudio e instalador Windows. Preservar configurações e comportamento do updater.

**Contrato:** eventos de input com timestamps, saída de áudio, serviços de arquivos/rede e comandos de atualização. Integrar no loop principal com alocações e bloqueios controlados.

**Concluído quando:** build e pacotes reproduzíveis Windows/Linux, atualização testada em instalação descartável, dados/configs preservados e frame pacing medido. Não publicar release Rust como substituta antes da etapa 9.

## O que significa terminar

- Cada recurso inventariado tem evidência de paridade ou uma diferença aprovada pelos dois responsáveis.
- Input, pulo, predição e rede preservam o comportamento competitivo.
- Formatos existentes de configs, demos, runs e assets continuam utilizáveis.
- Testes diferenciais, integração, fuzz de entradas e validação gráfica cobrem as fronteiras relevantes.
- Desempenho e memória são comparados em cenários iguais, incluindo percentis de frame time; não basta FPS médio.
- Dependências nativas remanescentes são listadas. Rust no chamador não garante segurança do código nativo chamado.
- Meta final: código próprio em Rust seguro; exceções `unsafe` e integrações nativas mínimas, documentadas e revisadas. Uma exigência de zero C/C++ precisa incluir substituição de MVDSV, RmlUi e bibliotecas relevantes.
- Recursos GPU, sistema operacional e drivers permanecem fora das garantias de memória do Rust.

## Primeiras tarefas concretas

1. **Fellipe:** entregar fundação Cargo/CI e leitor binário com casos válidos/truncados, sem migrar gameplay.
2. **Nós:** entregar matriz de recursos e harness inicial de comparação da base C/C++.
3. **Ambos:** revisar contratos de protocolo e simulação antes de abrir as respectivas implementações.
4. **Fellipe:** iniciar protocolo/arquivos; **nós:** iniciar console/configurações e corpus de predição após a fundação.

Não há estimativa confiável de prazo antes dessas entregas e da avaliação de MVDSV/KTX, RmlUi e renderer. A contagem inicial de cerca de 64 mil linhas em `src/` inclui terceiros e não representa o esforço total.
