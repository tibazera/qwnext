# Migração Rust — fila de etapas

Reescrever o QWNext preservando recursos, formatos, comandos, aparência e movimento. Branch de integração: `rust`. Base inicial: `3a6c016` (0.1.6 preparada). O C/C++ é a referência durante a migração. Merge da PR1 e publicação da 0.1.6 continuam pendentes e devem ser reconciliados.

## Como trabalhar

**Qualquer pessoa pode pegar qualquer etapa disponível. Terminou uma, pode pegar outra imediatamente. Não há áreas fixas por pessoa.**

1. Atualize sua cópia de `origin/rust` e consulte a tabela no GitHub.
2. Escolha uma etapa `Livre` cujas dependências estejam `Concluídas`.
3. Reserve antes de implementar: altere somente a linha da etapa neste arquivo, preenchendo responsável, status `Em andamento` e branch de trabalho. Faça commit e push dessa reserva em `rust`.
4. A reserva só vale quando estiver publicada em `origin/rust`. Se o push for rejeitado, atualize a branch e confira a linha novamente. Se outra pessoa reservou primeiro, escolha outra etapa. Nunca force o push para reservar.
5. Crie a branch de implementação a partir da reserva publicada, por exemplo `rust-etapa-03-tiago` (com hífen: o Git não aceita `rust/...` ao lado de um branch chamado `rust`). O responsável faz a etapa inteira. Ninguém altera seu escopo ou seus arquivos sem combinar com ele.
6. Entregue código, documentação, testes relevantes e evidências com commit e push direto em `rust`, sem PR nem aprovação obrigatória. Integre sua branch de trabalho após atualizar `origin/rust`, resolvendo conflitos sem sobrescrever trabalho alheio. Marque a etapa `Concluída` e registre o commit da entrega; informe checks ainda pendentes.
7. Depois do push da entrega, atualize sua cópia e reserve a próxima disponível. Não precisa aguardar outra pessoa nem uma reunião.

Uma pessoa mantém uma etapa ativa por vez. Se ficar impedida, registre `Bloqueada`, motivo e o que falta; a reserva continua sendo dela. Para outra pessoa assumir, registre explicitamente a transferência. Para liberar uma etapa parcialmente feita, publique o trabalho e as pendências antes de marcar `Livre`.

**Markdown mostra a reserva; não bloqueia arquivos automaticamente.** A proteção contra duas reservas simultâneas é publicar commits sem force push e conferir conflitos/rejeições antes de implementar. Todos devem seguir este procedimento. Em `rust`, reservas e entregas são publicadas diretamente por quem tem acesso de escrita.

## Quadro de execução

`Livre` = pode reservar após cumprir dependências. `Em andamento` = exclusiva do responsável. `Bloqueada` = continua reservada. `Concluída` = entregue e publicada em `rust`.

| Nº | Etapa | Depende de | Status | Responsável | Branch / PR |
|---|---|---|---|---|---|
| 01 | Fundação Cargo e CI Windows/Linux | — | Concluída | @felipemarkkes | [PR #6](https://github.com/tibazera/qwnext/pull/6) |
| 02 | Inventário de recursos e corpus de referência | — | Concluída | @tibazera | `2a83d88` — [inventário](rust-inventario.md); corpus local e CI passaram |
| 03 | Leitura binária e protocolo | 01, 02 | Concluída | @tibazera | `a6786de` — [contratos e validação](modulos/rust.md); 26 testes, build Windows/Linux e 1.685 pacotes/prefixos C++ × Rust |
| 04 | Arquivos e formatos de assets | 01, 02 | Concluída | @tibazera | `rust-etapa-04-tiago` — 44 testes, clippy/fmt/release e 24 checks diferenciais C++ × Rust |
| 05 | Configurações, console e importação | 01, 02 | Concluída | @tibazera | `rust-etapa-05-tiago` — 53 testes, clippy/fmt/release e 18 checks diferenciais C++ × Rust |
| 06 | UDP, netchan, browser e QTV | 03 | Concluída | @tibazera | `7c60c4d` — 65 testes, CI Windows/Linux, TCP/UDP loopback e 145 checks C++ × Rust |
| 07 | Demos QWD/MVD e reprodução headless | 03, 04 | Concluída | @tibazera | `18d5acf` — 79 testes, CI Windows/Linux e 138 checks C++ × Rust |
| 08 | Colisão e movimento | 03, 04 | Concluída | @tibazera | 8 testes, 1.818.895 linhas C++ × Rust iguais bit a bit em 175 mapas |
| 09 | VM QuakeC e validação | 03, 04 | Concluída | @tibazera (com Codex) | Integrada em `rust`; 252 comparações iguais ao C++ |
| 10 | Predição, usercmd e reconciliação | 06, 08 | Concluída | @tibazera | Implementação direta em `rust`; 41.514 linhas iguais ao C++ |
| 11 | Backend Vulkan e recursos GPU | 01, 02 | Concluída | @tibazera | Integrada em `rust` (`ae1b421`); [CI Windows/Linux](https://github.com/tibazera/qwnext/actions/runs/53260011605) |
| 12 | Janela, input, áudio e frame pacing | 01, 02 | Concluída | @tibazera | Integrada em `rust`; [CI Windows/Linux](https://github.com/tibazera/qwnext/actions/runs/53261519142) |
| 13 | Cena, mundo, modelos e materiais | 04, 11 | Concluída | @tibazera (com Codex) | Integrada em `rust`; 20 vistas comparadas com o C++ por `check_view.py`; CI do desenho: [CI Windows/Linux](https://github.com/tibazera/qwnext/actions/runs/53263513385) |
| 14 | Backend de interface e fontes | 05, 11, 12 | Concluída | @tibazera | Direto em `rust`; 24 páginas iguais às do C++ em 1920x1080 por `check_ui.py`; [CI Windows/Linux](https://github.com/tibazera/qwnext/actions/runs/53265204615) |
| 15 | CSQC: builtins e integração do cliente | 09, 13 | Concluída | @tibazera (com Codex) | Integrada em `rust`; 1.358 quadros iguais aos do C++ com os módulos reais do KTX (`check_csqc_client.py`); [CI Windows/Linux](https://github.com/tibazera/qwnext/actions/runs/53314930187) |
| 16 | Iluminação, efeitos e pós-processamento | 13 | Em andamento | @tibazera (com Codex) | `rust-etapa-16` |
| 17 | Telas, HUDs, temas e minimapa (o que falta está em `docs/modulos/rust.md`) | 07, 14 | Em andamento | @tibazera (com Codex) | `rust-etapa-17` |
| 18 | Recursos de jogo, transmissão e Speed Jump | 07, 10, 17 | Livre | — | — |
| 19 | Servidor: host, rede, snapshots e VM | 06, 08, 09 | Concluída | @tibazera (com Codex) | Física, monstros, visão, sons e pacotes iguais aos do ezquakesv, conferidos passo a passo contra ele (`check_server.py`); [CI Windows/Linux](https://github.com/tibazera/qwnext/actions/runs/53268347247) |
| 20 | Jogo local, regras KTX e bots | 19 | Concluída | @tibazera | Direto em `rust`; o KTX de verdade, com bots, igual ao ezquakesv passo a passo (`check_ktx.py`); [CI Windows/Linux](https://github.com/tibazera/qwnext/actions/runs/53314356164) |
| 21 | Downloads, arte e atualização | 04, 06 | Concluída | @tibazera (com Codex) | Integrada em `rust`; pacote publicado 0.1.11 instalado pelo teste; a tela do menu fica para a 17 |
| 22 | Pacotes e instaladores Windows/Linux | 12, 21 | Livre | — | — |
| 23 | Paridade completa e preparação de release | 07, 10, 15, 16, 18, 20, 22 | Livre | — | — |

As etapas 01 e 02 já podem ser reservadas por pessoas diferentes. Depois delas surgem várias frentes independentes. A ordem numérica orienta; dependências e disponibilidade determinam o que pode começar. Nenhuma etapa está previamente reservada neste documento.

## Escopo e conclusão de cada etapa

### 01 — Fundação

Criar workspace em `rust/`, toolchain fixada e CI de build/test/fmt/clippy em Windows/Linux. Preservar CI C/C++. Definir convenções de erros e módulos, sem criar abstrações antecipadas. Concluir com build mínimo reproduzível nos dois sistemas.

### 02 — Inventário e referência

Inventariar todos os recursos atuais, configs, extensões, formatos e dependências nativas. Criar matriz com recurso, referência C/C++, cenário, resultado esperado e evidência. Mapear `tests/`, criar harness inicial e fixtures redistribuíveis. Não incluir PAKs comerciais. Concluir com comparação reproduzível de pelo menos um cenário e inventário rastreável.

### 03 — Binário e protocolo

Portar `src/proto/`, preservando endian, limites e extensões. Publicar tipos de mensagens, usercmd, erros e exemplos como contrato dos consumidores. Usar checksums de compatibilidade estabelecidos e validar correção funcional. Concluir comparando mensagens válidas e rejeitando entradas truncadas/malformadas sem abortar o processo.

### 04 — Arquivos e assets

Portar VFS e parsers de `src/fs/` e `src/world/`: arquivos soltos, PAK/PK3, BSP, modelos e imagens exigidos pela matriz. Publicar tipos de assets validados. Preservar prioridades e limites. Concluir com corpus válido/inválido e comparação com C/C++.

### 05 — Configs e console

Portar settings, console, scripts e importação ezQuake. Preservar nomes, valores, binds, salvar/carregar/desfazer/resetar e semântica de `cl_chasecam`. Concluir demonstrando que configurações anteriores continuam utilizáveis.

### 06 — Rede

Portar `src/net/`: UDP, netchan, reliable, sequências, qport, browser, rotas e QTV. Publicar eventos de sessão. Concluir com handshake, conexão e cenários de perda/reordenação, timeouts e desconexão segura.

### 07 — Demos

Portar `src/demo/`: gravação, leitura, playback, busca, relógios/eventos e filtros. Concluir reproduzindo QWD/MVD e comparando estados/eventos com a referência headless.

### 08 — Colisão e movimento

Portar colisão e `src/world/pmove.cpp`. Preservar constantes, precisão e ordem das operações. Publicar passo de simulação: estado + usercmd + duração + mundo → estado + eventos. Concluir comparando por passo posição, velocidade e flags em pulos, rampas, escadas, água e elevadores. Simulação não depende de janela ou Vulkan.

### 09 — VM

Portar `src/csqc/`: bytecode, globals, strings, entidades, saltos e limites de execução/memória. Publicar API validada de chamadas/builtins. Concluir com equivalência de módulos válidos e rejeição controlada de módulos inválidos. Inventariar diferenças de ABI para servidor antes de compartilhar a implementação.

### 10 — Predição

Portar histórico de comandos, replay, interpolação, reconciliação e predição de armas de `live.cpp`/`ezpredict.cpp`. Concluir preservando re-jumps rápidos, teleporte, respawn, comportamento sob latência e correções do servidor. Não alterar o módulo 08 sem coordenar com seu responsável.

### 11 — Backend Vulkan

Implementar dispositivo, swapchain, recursos, descriptors, pipelines, sincronização, upload e descarte. Publicar API de handles e comandos de render antes de concluir. Concluir com cena mínima, resize e lifetime GPU validado. Concentrar `unsafe` nas fronteiras e documentar invariantes.

### 12 — Plataforma

Implementar janela, eventos de input com timestamps, áudio e frame pacing. Concluir comparando controles e áudio nos dois sistemas, sem bloqueios/alocações desnecessárias no loop. Publicar interfaces para UI e aplicação.

### 13 — Cena

Portar cena, mundo, modelos, skins, materiais, céu e geometria. Reutilizar shaders quando apropriado. Concluir com cenas representativas e comparação visual. Consumir a API da etapa 11 sem reestruturar o backend unilateralmente.

### 14 — Backend UI

Avaliar integração transitória ou substituição de RmlUi com prova real de menu/HUD. Implementar fontes, layout, eventos e render de UI. Publicar estado/eventos independentes de detalhes Vulkan. Registrar C/C++ remanescente. Concluir com tela representativa funcional e aparência comparável.

### 15 — CSQC no cliente

Implementar builtins, host, entidades e integração com cena. Concluir com módulos representativos e isolamento de falhas de conteúdo remoto.

### 16 — Efeitos

Portar iluminação, partículas, outlines, bloom, temporal/upscaling, multiview e captura. Inventariar FSR/DLSS e decidir explicitamente sobre bindings/substituições. Concluir com matriz gráfica validada, capturas e medições CPU/GPU no mesmo hardware.

### 17 — Telas e HUD

Portar telas, temas, QWLeague, HUDs, minimapa, navegação de servidores/demos e configurações. Concluir com fluxos de teclado/mouse e layouts comparáveis à referência.

### 18 — Recursos de jogo

Portar teamplay, chat, transmissão/diretor, Speed Jump e demais recursos do inventário ainda não cobertos. Concluir preservando arquivos de runs, eventos e comandos. Integrar aplicação online funcional.

### 19 — Servidor

Substituir o host e o servidor em C: handshake, ciclo de servidor, entidades, snapshots, integração da VM e física. Concluir demonstrando sessões locais e compatibilidade de protocolo. Um servidor C ainda em execução não conta como reescrita concluída desta área.

### 20 — Regras e bots

Inventariar e preservar KTX, regras, bots, comandos, início/fim de partidas e integração do menu. Distinguir bytecode e código nativo. Concluir comparando partidas locais e eventos com a referência.

### 21 — Downloads e atualização

Preservar downloads, pausa/retomada, art packs, validação de caminhos/hashes e recuperação de atualização. Concluir com testes de contenção Windows/Linux e cenários de falha, incluindo diferenças de filesystem.

### 22 — Distribuição

Integrar instaladores/pacotes Windows/Linux, instalação a partir dos PAKs do usuário e atualização em instalação descartável. Concluir com artefatos da mesma revisão e configs/dados preservados.

### 23 — Paridade e release

Fechar todos os itens do inventário, comparar movimento/rede e imagens, medir memória e frame times em condições iguais. Listar dependências nativas e exceções `unsafe`. Publicar release somente após evidência de paridade e revisão das diferenças aceitas. Ganho de FPS não é presumido. Drivers/OS continuam fora das garantias de Rust.

**Comparativo e ranking C++ × Rust solicitado:** executar ambas as versões no mesmo hardware/OS/driver, mesmas demos/mapas/assets, resolução, presets e carga. Registrar revisões, compiladores e flags de builds otimizados equivalentes. Aquecer antes da medição, alternar a ordem C++/Rust e repetir execuções para mostrar dispersão. Comparar FPS, frame times p50/p95/p99 e travamentos, latência de input (medida com método declarado), memória de pico, carregamento, estabilidade e compatibilidade. Separar cenários CPU/GPU e partidas online/local, demos e multiview. Publicar dados brutos, comandos e relatório reproduzível. Ranquear por critério; se houver nota geral, definir pesos antes das medições e divulgar empates/incerteza. Uma regressão de compatibilidade ou movimento não pode ser escondida pela média de FPS. Nenhum vencedor é presumido.

## Regras de integração

- Em `rust`, quem tem acesso de escrita pode fazer merge sem aprovação de outra pessoa, incluindo Felipe. Respeitar as reservas exclusivas e verificar os checks da entrega antes do merge. A `main` continua com aprovação obrigatória e revisão de CODEOWNER; esta liberdade vale somente para `rust`.
- Cada entrega inclui contrato público, comportamento de erro, documentação e testes relevantes; não basta compilar.
- Não remover validação ou tratamento de erro durante a tradução.
- Novas dependências precisam de justificativa; evitar async/ECS/threads por padrão.
- Um consumidor usa a API publicada pela etapa anterior. Mudança necessária na API deve ser coordenada e registrada.
- Se surgir trabalho grande ausente, acrescentar uma etapa com escopo e dependências antes de reservar. Não expandir silenciosamente uma etapa sobre a de outra pessoa.
- Este Markdown é o quadro oficial. Atualizá-lo no mesmo fluxo de reserva e entrega permite acompanhar tudo pelo GitHub.
