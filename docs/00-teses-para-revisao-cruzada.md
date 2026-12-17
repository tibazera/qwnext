# Teses principais para revisão cruzada (Claude × Codex)

Esta é a lista das afirmações e recomendações centrais dos capítulos 1 e 2, numeradas para facilitar a comparação item a item. Para cada uma, registre: **concorda / discorda / ressalva**, com a justificativa e, se possível, uma fonte.

## Estratégia
- T1. O maior risco do projeto é a aceitação pela comunidade (ligas, KTX/MVDSV, `f_*`), não o protocolo.
- T2. Licença recomendada: GPLv2-ou-posterior. A alternativa é um clean room documentado.
- T3. O primeiro marco deve ser um **espectador headless** (conecta, faz signon, assiste e grava QWD), sem renderização.

## Gráficos
- T4. Somente Vulkan 1.3 na v1. Nada de D3D12 nem OpenGL até haver problema de driver medido.
- T5. RHI própria e fina, moldada ao QW (≈ 20 conceitos). O SDL_GPU é a alternativa, e os dois devem ser prototipados para comparação.
- T6. Renderização forward (Competitivo) e clustered forward (Aprimorado), num único frame graph.
- T7. Deferred, mesh shaders, work graphs, VRS, DirectStorage e gravação multithread de comandos são desnecessários para o QW.
- T8. DLSS/FSR/XeSS: no máximo plugin do Modo Aprimorado. O frame generation fica proibido no Competitivo.
- T9. Reflex e Anti-Lag 2 têm valor marginal (o QW raramente é limitado pela GPU), mas são úteis para medir latência.
- T10. Shaders em Slang (ou HLSL + DXC) → SPIR-V, compilados offline.
- T11. Invariante: o Modo Aprimorado muda só a aparência, nunca posições ou geometria de jogo.

## Latência e loop
- T12. Quatro relógios independentes: input (kHz), física/comando (~77 Hz), render (sem limite) e monitor.
- T13. Os ângulos de visão são lidos do mouse imediatamente antes de cada render, e a posição vem da física interpolada.
- T14. Threads: input, rede (só E/S), principal (simulação + render, uma thread) e áudio. Sem afinidade de CPU por padrão.
- T15. Present: IMMEDIATE, ou FIFO + VRR com limite abaixo do refresh; no máximo 2 frames em voo; `present_wait`.
- T16. Latência input-to-photon só é divulgada com medição externa (LDAT, fotodiodo, câmera rápida).

## Rede e jogabilidade
- T17. Nenhum protocolo novo. Extensões (PEXT, PEXT2, Z_EXT, MVD) são negociadas e condicionadas por conexão.
- T18. Obrigatórios na v1: protocolo 28, Z_EXT, downloads em blocos, lista fechada de PEXT (FLOATCOORDS, REPLACEMENTDELTAS, CHUNKEDDOWNLOADS, TE_BULLET, SOUNDDBL, CSQC), QWD/MVD e respostas `f_*`. CSQC e SSQC nativos e ativos.
- T19. Demo, QTV e jogo ao vivo compartilham o decodificador de mensagens e a aplicação de estado; enquadramento e relógio são separados por fonte (UDP, QWD, MVD, QTV).
- T20. O pmove é validado por rastros dourados gravados de um MVDSV local e por testes diferenciais com bots.

## Plataforma e ferramentas
- T21. C++20 (C++23 seletivo), CMake + Ninja, Clang primário, MSVC e GCC no CI.
- T22. SDL3 como base; backend nativo de Raw Input no Windows, mantido se as medições mostrarem ganho a 8 kHz.
- T23. Áudio com miniaudio e mixer próprio; OpenAL Soft só como opção de HRTF.
- T24. UI com RmlUi (menus) + Dear ImGui (console e ferramentas) + HUD próprio. Qt e CEF rejeitados.
- T25. Fuzzing (libFuzzer) em todos os parsers; stufftext filtrado; downloads isolados.
- T26. Plugins nativos não; no máximo script isolado (Lua/Wasm). Exceção: a VM QC (CSQC/SSQC) é nativa e entra na Fase 0, com sandbox.

## Referências (Capítulo 2)
- T27. Quake3e é a referência de filosofia (moderno e fiel ao competitivo).
- T28. Ironwail é a referência de render do mundo BSP (culling na GPU, MDI, buffers persistentes).
- T29. Wicked Engine é a referência de RHI pequena com HLSL → SPIR-V.
- T30. As engines mais competitivas usam uma única thread no caminho de render; multithreading não é a fonte de desempenho no Quake. Revisado: começar com uma thread e decidir por medição (o vkQuake tem os dois caminhos).

## Pontos que o próprio Claude marcou como incertos
- Todos os itens [V] dos capítulos 1 e 2.
- O suporte exato a extensões na matriz de compatibilidade (células "?" e "parcial").
- As versões atuais de DLSS, FSR, XeSS, Agility SDK e SDL3.
- As licenças de Surreal Engine, Nebula e AssaultCube.
- A identidade de "Synapse Engine" e "SparkEngine".
