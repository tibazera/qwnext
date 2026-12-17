# QWNext: Estudo Técnico e de Arquitetura (Capítulo 1)

> **Sobre as fontes:** este estudo foi escrito a partir do conhecimento do assistente (até meados de 2026), sem navegação ao vivo. Versões, termos de SDKs e listas de hardware mudam a cada poucos meses. A seção 0 lista o que precisa ser verificado. Nenhum benchmark foi inventado: onde um número exigiria medição, o texto explica como medir. Itens marcados com **[V]** precisam de verificação.

---

## 0. Afirmações a verificar antes de decidir

| Afirmação | O que se acredita | Confiança |
|---|---|---|
| Versão mais recente do Vulkan | 1.4 (dez/2024). A 1.3 é a base mais ampla | Alta |
| SDL3 estável | 3.2.x ou posterior (primeira estável em jan/2025), já inclui o SDL_GPU | Alta |
| D3D12 | Linha Agility SDK 1.6xx; Shader Model 6.8 estável, 6.9 mais recente; Work Graphs 1.0 lançado em 2024 | Média |
| DLSS | DLSS 4 (modelos transformer, Multi Frame Generation na RTX 50), com atualizações 4.x posteriores | Média |
| AMD | FSR 4 (ML, RDNA4). "Redstone" traz Frame Gen por ML, Ray Regeneration e Radiance Caching no FidelityFX SDK 2.x. SDK do Anti-Lag 2; extensão `VK_AMD_anti_lag` | Média |
| Intel | XeSS 2 (SR, FG, XeLL). FG e XeLL são principalmente D3D12 | Média |
| Reflex no Vulkan | `VK_NV_low_latency2` | Alta |
| Slang | Hospedado pela Khronos desde o fim de 2024 | Alta |
| Timer no Windows 11 | O `timeBeginPeriod` por processo é ignorado com a janela oculta ou minimizada | Alta |

---

## 1. Resumo executivo

1. **O protocolo não é a parte difícil. A aceitação pela comunidade é.** O QW competitivo depende de mecanismos sociais de confiança: verificações de ruleset do KTX/MVDSV (`f_modified`, `f_ruleset`, `f_version`), os costumes de autenticação do ezQuake e os administradores de torneios. Um cliente novo, mesmo tecnicamente compatível, pode ser barrado das ligas se não for reconhecido. Converse com os mantenedores de MVDSV/KTX e com os administradores das ligas na Fase 0, não na Fase 9.
2. **O QuakeWorld é limitado por CPU, latência e cadência de quadros, não por GPU.** Uma GPU moderna renderiza mapas de QW a milhares de FPS. Por isso DLSS, FSR, XeSS, frame generation, mesh shaders, work graphs, DXR e DirectStorage não acrescentam quase nada ao Modo Competitivo. O frame generation chega a piorar, porque aumenta a latência por definição.
3. **Use um único backend gráfico: Vulkan 1.3**, atrás de uma RHI fina feita para o QW. Não crie backends D3D12 ou OpenGL até que problemas medidos de driver justifiquem. Uma equipe pequena não consegue manter três backends com a mesma qualidade.
4. **Separe as frequências.** A taxa de input, física e comando de rede (cerca de 77 Hz por convenção da comunidade, dentro dos limites do servidor), a taxa de renderização e a taxa de atualização do monitor são relógios diferentes. O `cl_independentPhysics` do ezQuake provou que esse modelo funciona.
5. **Stack:** C++20 (C++23 de forma seletiva), CMake + Ninja, Clang/clang-cl como compilador principal com MSVC e GCC no CI, SDL3 para plataforma, input e janelas, Vulkan + VMA, Slang (ou HLSL via DXC) compilado para SPIR-V, miniaudio com mixer próprio, RmlUi para a interface do produto, Dear ImGui para o console e as ferramentas de desenvolvimento, Tracy e RenderDoc.
6. **Licenciamento:** todas as implementações de referência (código do Quake/QW da id, ezQuake, FTEQW, MVDSV, KTX) são GPL. Se o QWNext não for GPL, precisa de um processo *clean room* documentado. Se for GPLv2+, quase todo esse risco jurídico desaparece. **A decisão da licença é a decisão de Fase 0 com mais consequências.**

---

## 2. O ecossistema QuakeWorld

### 2.1 Projetos

| Projeto | Papel | Licença | Relevância |
|---|---|---|---|
| QuakeWorld da id (1996–97, liberado sob GPL em 1999) | O protocolo 28 original | GPLv2 | Comportamento de base |
| **ezQuake** | Principal cliente competitivo | GPLv2 | A referência de comportamento: cvars, configs, HUD, física independente, multiview |
| **FTEQW** | Engine grande e multiprotocolo | GPLv2 | Principal origem das extensões PEXT/PEXT2, CSQC, chat de voz |
| **MVDSV** | Principal servidor competitivo | GPLv2 | É a ele que o QWNext vai se conectar na prática |
| **KTX** | Mod competitivo (QC) sobre o MVDSV | GPLv2 | Rulesets, verificações `f_*`, modos de partida |
| QWPRO | Mod antigo, sobretudo histórico | — | Prioridade baixa |
| QTV (qtvprox / qtv do FTE) | Retransmissão de MVD via TCP | GPL | Espectadores, torneios |
| Fodquake, Qizmo etc. | Clientes e proxies históricos | — | Comportamentos de borda (suposições de `msec` da época do Qizmo) |

### 2.2 O essencial do protocolo (versão 28)

- **Pacotes sem conexão (connectionless):** cabeçalho de 4 bytes `0xFFFFFFFF` seguido de texto ASCII. O fluxo é:
  1. O cliente envia `getchallenge`.
  2. O servidor responde `c<challenge>`. Servidores FTE/MVDSV podem acrescentar anúncios de extensões (`FTEX`/`FTE2`/extensões MVD) depois do challenge.
  3. O cliente envia `connect 28 <qport> <challenge> "<userinfo>" [linhas de extensão]`.
  4. O servidor aceita com `j`.

  Outros comandos sem conexão: `status`, `ping` / `k` (ack), `rcon` e consultas ao master server.
- **Netchan:**
  - Sequência de saída de 32 bits, com o bit mais alto marcando "contém mensagem confiável".
  - Sequência de confirmação de 32 bits, com o bit mais alto como alternador de ack do confiável.
  - O cliente também envia um **qport** de 16 bits, para que a conexão sobreviva a mudanças de porta no NAT.
  - Existe um único canal confiável, retransmitido até ser confirmado pelo alternador par/ímpar, e uma carga não confiável em todo pacote.
  - O tamanho do pacote é limitado por MAX_MSGLEN (1450 no clássico; extensões aumentam) e a vazão pelo `rate` do userinfo.
- **Cliente → servidor:** o `clc_move` carrega:
  - um byte de checksum (CRC do bloco de movimento e da sequência; herança antifraude que precisa ser reproduzida);
  - a perda de pacotes;
  - **três usercmds** (o atual e dois de reserva, codificados em delta). Cada usercmd tem `msec` (byte), ângulos, movimento, botões e impulse.

  **O campo `msec` é o passo de tempo da física.** O tempo de quadro do cliente afeta diretamente o movimento calculado no servidor.
- **Servidor → cliente:**
  - `svc_playerinfo` por jogador: origem, flags, frame do modelo, comando (para os outros jogadores) e velocidade (para você).
  - `svc_packetentities` / `svc_deltapacketentities`: delta contra um frame de um anel de 64 entradas (UPDATE_BACKUP = 64).
  - `svc_serverdata`, e `svc_modellist` / `svc_soundlist` com continuação.
  - `svc_stufftext`: o servidor executa comandos de console no cliente, uma superfície de ataque.
  - Outros: `svc_setinfo`, `svc_updateuserinfo`, `svc_download`, `svc_nails`, `svc_chokecount`, `svc_entgravity`/`svc_maxspeed`.
- **Sequência de entrada (signon):** serverdata → pedidos de `soundlist`/`modellist` com índices → downloads → `prespawn` (com checksum do mapa) → `spawn` → `begin`.
- **Predição:** o cliente roda **o mesmo código de movimento do jogador (pmove)** que o servidor, aplicando os usercmds ainda não confirmados sobre o último estado vindo do servidor. Os outros jogadores e os projéteis são previstos por extrapolação com delta de tempo. Se isso estiver errado, o QW "parece quebrado". **É o item de compatibilidade mais importante.**

### 2.3 Mecanismos de extensão

| Mecanismo | Negociação | Exemplos | Quem usa |
|---|---|---|---|
| **FTE PEXT** (`FTEX`) | Máscara de bits na resposta do challenge e no connect | TRANS, ACCURATETIMINGS, SOUNDDBL, FATNESS, HLBSP, ENTITYDBL/2, FLOATCOORDS, MODELDBL, SPAWNSTATIC2, CHUNKEDDOWNLOADS, 256PACKETENTITIES, COLOURMOD, CSQC… | FTE por completo; MVDSV e ezQuake em parte |
| **FTE PEXT2** (`FTE2`) | Segunda máscara | VOICECHAT, REPLACEMENTDELTAS, MAXPLAYERS, PREDINFO, PRYDONCURSOR | FTE; parcial nos demais |
| **Extensões MVD do MVDSV/ezQuake** | Máscara própria | Coordenadas em float, teleporte com lag alto, troca de arma no servidor etc. | MVDSV + ezQuake |
| **Z_EXT** | Bits em `*z_ext` no serverinfo/userinfo | PM_TYPE(_NEW), VIEWHEIGHT, SERVERTIME, PITCHLIMITS, JOIN_OBSERVE, VWEP | MVDSV/ezQuake. O espectador entra pelo `connect` clássico (`spectator` no userinfo); JOIN_OBSERVE serve para alternar jogador/espectador dentro da sessão. Importante para os tipos corretos de pmove |
| **Convenções de userinfo/serverinfo** | Strings chave-valor | `*client`, `*z_ext`, `rate`, `msg`, `noaim`, `*ver`, `maxfps` | Todos |
| **Gatilhos `f_*` no chat** | Texto no chat → o cliente responde | `f_version`, `f_modified`, `f_server`, `f_ruleset`, `f_skins`, `f_flashbang` | Cultura do KTX e das ligas. **Esperado socialmente** |

**Regra:** anuncie somente as extensões totalmente implementadas, mas interprete tudo o que o servidor anunciar. Mantenha um conjunto de capacidades por conexão e condicione cada caminho do parser a ele. Nunca presuma que um servidor tem uma extensão.

### 2.4 Matriz de compatibilidade

Vanilla = servidor QW original da id. Complexidade: B (baixa), M (média), A (alta).
Importância: **O** = obrigatório na v1, **D** = deveria ter, **P** = poderia ter, **N** = não necessário.

| Recurso | Vanilla | ezQuake | FTEQW | MVDSV | KTX* | Complex. | QWNext |
|---|---|---|---|---|---|---|---|
| Handshake/netchan do protocolo 28 | ✔ | ✔ | ✔ | ✔ | n/a | M | **O** |
| Entidades em delta / playerinfo | ✔ | ✔ | ✔ | ✔ | n/a | M | **O** |
| Predição pmove (exata) | ✔ | ✔ | ✔ | ✔ | depende | A | **O** |
| Z_EXT (PM_TYPE, SERVERTIME, JOIN_OBSERVE, VWEP) | ✘ | ✔ | parcial | ✔ | usa | M | **O** |
| Downloads em blocos (PEXT) | ✘ | ✔ | ✔ | ✔ | — | M | **O** |
| Float coords (ACCURATETIMINGS depende do build) | ✘ | ✔ | ✔ | ✔ | — | B–M | **D** |
| ENTITYDBL / MODELDBL / 256PACKETENTITIES | ✘ | parcial–✔ | ✔ | ✔ | — | M | **D** |
| TRANS / COLOURMOD (por build); FATNESS não confirmado | ✘ | parcial | ✔ | ✔ | — | B | P |
| Troca de arma no servidor (ext. MVD) | ✘ | ✔ | ? | ✔ | ✔ | M | **D** (competitivo) |
| PEXT2 REPLACEMENTDELTAS | ✘ | ✔ | ✔ | ✔ (pode exigir por mapa) | — | A | **O** |
| PEXT2 PREDINFO | ✘ | não confirmado | ✔ | não confirmado | — | M | P |
| VOICECHAT (Opus/Speex) | ✘ | parcial | ✔ | ✔? | — | M | P |
| CSQC / SSQC | ✘ | ✔ (`cl_pext_csqc`, desligado por padrão) | ✔ | ✔ (mods PR2) | ✘ | Muito A | **O** (nativo e ativo; decisão do usuário, 2026-12-17) |
| Gravar e tocar QWD | ✔ | ✔ | ✔ | — | — | B | **O** |
| Tocar MVD | ✘ | ✔ | ✔ | grava | — | M | **O** |
| Multiview (MVD) | — | ✔ | parcial | — | — | M | D |
| Cliente QTV | ✘ | ✔ | ✔ | ✔ (via proxy) | — | M | **D** |
| Respostas `f_*` de ruleset | — | ✔ | parcial | — | ✔ | B (técnica) / A (confiança) | **O** |
| Consulta ao master server | ✔ | ✔ | ✔ | ✔ | — | B | **O** |

\*O KTX é QC do lado do servidor; "usa" significa que ele depende daquele recurso do servidor. Os itens com "?" ou "parcial" vieram da memória e **precisam ser confirmados por testes caixa-preta contra versões atuais do MVDSV e do ezQuake**.

### 2.5 Demos e QTV

- **QWD:** gravação das mensagens do servidor do ponto de vista do cliente, com timestamps. Formato simples.
- **MVD:** formato gravado no servidor, com múltiplas perspectivas e comandos de demo (dem_read/dem_set/dem_multiple/dem_single/dem_stats/dem_all) endereçados por jogador. É o formato de torneio e o principal para espectadores. O multiview desenha vários pontos de vista ao mesmo tempo.
- **QTV:** MVD transmitido por **TCP** através de proxies (handshake do tipo `QTV\nVERSION: 1.x\n...` seguido do fluxo). Os hubs de QTV são listados em sites da comunidade. Do lado do cliente, é um player de MVD com buffer e atraso de rede.
- **Avançar e voltar em demos:** o MVD não tem keyframes, então pular para um ponto exige reprocessar desde o início ou usar snapshots em cache. O QWNext pode montar índices de snapshot **no próprio cliente**. É uma melhoria real que não exige mudar o formato.

### 2.6 Licenciamento e clean room

- A GPL protege a expressão (o código), não o protocolo. A interoperabilidade é legítima (cf. Diretiva Europeia de Software, art. 6, e decisões americanas como *Sega v. Accolade* e *Sony v. Connectix* sobre engenharia reversa para interoperabilidade). **Isto não é aconselhamento jurídico. Consulte um advogado se o projeto não for GPL.**
- **Processo clean room, se o QWNext não for GPL:**
  1. A Equipe A lê os fontes GPL e escreve *especificações de comportamento*, sem código: layouts de mensagem, máquinas de estado, as equações do pmove como matemática, casos de borda.
  2. A Equipe B implementa somente a partir dessas especificações.
  3. Revisões das especificações procuram trechos copiados literalmente.
  4. Mantêm-se registros de origem, e capturas caixa-preta (pcaps, demos) servem como fixtures de teste.

  O pmove é a zona de perigo: é pequeno, e uma reescrita vai ficar parecida com o original. A especificação deve descrever a física como equações e vetores de teste.
- **Alternativa pragmática:** licenciar o QWNext como **GPLv2-ou-posterior**, compatível com todo o ecossistema. Assim o código de referência pode ser consultado livremente, mesmo com uma arquitetura original. **É a recomendação**, salvo motivo comercial em contrário. GPLv3-somente seria incompatível com componentes GPLv2-somente, caso um dia se queira incorporá-los.
- **Assets:** o `pak0.pak` shareware é redistribuível nos termos próprios dele; o `pak1.pak` registrado não é. Nunca distribua assets da id além do que a licença shareware permite. Dê suporte a pacotes livres de substituição (projetos da comunidade do tipo FreeQuake/LibreQuake), verificando a licença de cada um.

---

## 3. Comparação de APIs gráficas

### 3.1 O que o QW realmente exige da GPU

Alguns milhares de superfícies de mundo, cerca de 100 modelos alias, partículas, lightmaps (128×128 em atlas), céu, água, HUD e efeitos de pós-processamento opcionais. As chamadas de desenho são triviais para o hardware moderno. **O que importa é baixo custo de submissão na CPU, controle exato da swapchain e do momento do present, e comportamento previsível do driver.**

### 3.2 Vulkan 1.3/1.4

| Recurso | Útil para o QW? | Observações |
|---|---|---|
| Dynamic rendering (núcleo 1.3) | **Sim** | Sem objetos de render pass/framebuffer; RHI mais simples |
| Synchronization2 (núcleo 1.3) | **Sim** | Barreiras mais claras, menos bugs |
| Descriptor indexing (núcleo 1.2) | **Sim** | Array de texturas bindless: todas as texturas e lightmaps num só conjunto; materiais viram índices |
| Timeline semaphores (núcleo 1.2) | **Sim** | Controle de frames em voo, upload assíncrono |
| Buffer device address | Útil | Opcional; simplifica caminhos GPU-driven |
| Gravação de comandos multithread | **Em geral não** | Os quadros do QW são minúsculos e threads trazem jitter. Manter uma única thread de renderização |
| VMA (AMD, MIT) | **Sim** | Alocador padrão do mercado |
| Pipeline cache / `VK_EXT_graphics_pipeline_library` / shader objects | Útil | Poucos pipelines no total; criar todos no carregamento elimina travadas |
| `VK_KHR_present_id` / `present_wait` (e as variantes `_2` mais novas) | **Fundamental** | Medir e controlar a latência de apresentação |
| `VK_EXT_swapchain_maintenance1` | Útil | Trocar o present mode sem recriar a swapchain |
| `VK_NV_low_latency2` / `VK_AMD_anti_lag` | Opcional | SDKs de latência dos fabricantes |
| HDR (`VK_EXT_hdr_metadata`, espaços de cor) | Modo Aprimorado | No Windows depende do driver; o HDR no Linux/Wayland ainda está amadurecendo |
| Ray tracing / ray query | Só no Modo Aprimorado | Sombras/GI por RT no BSP são possíveis, mas o esforço é grande e o ganho pequeno |
| Mesh shaders (`VK_EXT_mesh_shader`) | **Não** | Não há gargalo de geometria a resolver |
| Novidades do núcleo 1.4 | Desejáveis | A 1.4 tornou núcleo várias extensões de manutenção e os push descriptors. **Mínimo exigido: 1.3**, para cobrir GPUs mais antigas e Android |

- **Plataformas:** Windows e Linux (três fabricantes; Mesa RADV/ANV/NVK). Android tem Vulkan 1.1 amplamente e 1.3 nos aparelhos novos. macOS via MoltenVK ou o trabalho mais recente do Mesa de Vulkan sobre Metal.
- **Licença:** padrão aberto.

### 3.3 Direct3D 12

- **O que oferece:** Agility SDK (distribuído junto com o app, sem dependência da versão do Windows), recursos dinâmicos do SM 6.6+ (`ResourceDescriptorHeap`, bindless de verdade), Enhanced Barriers, DXR 1.1, mesh shaders, Work Graphs, DirectStorage, flip-model DXGI com `FRAME_LATENCY_WAITABLE_OBJECT` e HDR do Windows. O PIX é excelente.
- **Vantagem sobre o Vulkan para o QW: marginal.** As vantagens reais são as integrações de primeira linha com DLSS FG, XeSS FG/XeLL e FSR FG (várias saem primeiro em D3D12) e um HDR um pouco mais uniforme no Windows. Nenhuma delas importa no Modo Competitivo.
- **Veredito:** desnecessário na v1. Manter a RHI estreita para permitir um backend D3D12 depois, se surgirem problemas de driver Vulkan no Windows em campo (por exemplo, o histórico de algumas iGPUs Intel) ou se o Modo Aprimorado precisar de recursos exclusivos de D3D12.

### 3.4 OpenGL 4.6

- Maduro, porém **congelado**: o esforço da Khronos está no Vulkan.
- DSA, mapeamento persistente, MDI e ingestão de SPIR-V (`GL_ARB_gl_spirv`) existem, mas os drivers variam, principalmente no SPIR-V. Bindless textures ARB não existem em todos os fabricantes.
- O controle de apresentação é mais fraco (controle de swap via WGL/GLX, sem equivalente ao present-wait). O macOS para no GL 4.1, e ele está obsoleto lá.
- **Veredito:** não criar backend GL 4.6. Se um dia for preciso um fallback para hardware muito antigo, usar GL 3.3/GLES 3.0, mas só depois de avaliar a demanda. Os clientes existentes (ezQuake) já atendem hardware antigo.

### 3.5 Camadas de abstração

| Opção | Licença | Backends | Encaixe no QW | Problema |
|---|---|---|---|---|
| **SDL_GPU** (SDL3) | zlib | Vulkan, D3D12, Metal | Bom: as necessidades do QW cabem no modelo dele | Pouco controle sobre os detalhes de latência; os SDKs de fabricante (Reflex/Anti-Lag) exigem handles nativos que não fazem parte da API principal [V]; shaders via SDL_shadercross |
| wgpu-native / Dawn | MIT/Apache / BSD | VK, D3D12, Metal, GL | OK | Custo extra de validação, ecossistema WGSL, menos controle do present, toolchain Rust num build C++ (wgpu) |
| Diligent Engine | Apache-2.0 | D3D11/12, VK, GL, Metal, WebGPU | OK | Grande, traz convenções próprias de engine |
| bgfx | BSD-2 | Muitos | OK para 2D/3D clássico | Linguagem e toolchain de shader próprias; o modelo de encoder/frame acrescenta um quadro de buffer por design (atenuável); controle do present abstraído |
| **RHI própria e fina** | sua | VK primeiro | Melhor controle | Os bugs são seus. Mantê-la **pequena** (≈ 20 conceitos) |

**Recomendação:** uma RHI própria, propositalmente estreita e moldada ao QW: buffers, texturas, uma tabela bindless, poucos pipelines, uma command list e uma swapchain com present mode explícito e ganchos de latência. **Vulkan é o único backend na v1.** O SDL_GPU é a alternativa viável se a equipe for muito pequena. Prototipar as duas opções na Fase 3 e decidir pela latência input-to-photon medida, não por gosto.

---

## 4. Tecnologias de GPU dos fabricantes: avaliação honesta

Na resolução nativa, o QW já roda muito acima da taxa do monitor em GPUs modestas. Todas as tecnologias abaixo são avaliadas com isso em mente.

| Tecnologia | O que faz | Hardware específico | Latência | Competitivo? | Modo | APIs | Restrições |
|---|---|---|---|---|---|---|---|
| DLSS SR / DLAA | Upscaling / AA por ML | RTX | O SR pode reduzir o tempo de GPU; o DLAA custa mais | Não. Inútil com a GPU ociosa, e traz borrão temporal e ghosting em jogadores rápidos | Aprimorado (talvez só DLAA) | D3D11/12, Vulkan (via Streamline/NGX) | Licença NVIDIA; Streamline é aberto (MIT), mas os binários do DLSS são proprietários |
| DLSS FG / MFG | Quadros interpolados | RTX 40 / 50 | **Aumenta a latência** (segura um quadro real) | **Nunca** | Aprimorado (no máximo para assistir demos) | D3D12; suporte a Vulkan existe [V] | Idem |
| Ray Reconstruction | Denoiser por ML para RT | RTX | — | Não | Só com path tracing | — | — |
| **NVIDIA Reflex** | Inicia a simulação "na hora certa" e elimina a fila de renderização; marcadores de PC Latency | GeForce 900+ | **Reduz a latência só quando a GPU é o gargalo** | Marginal para o QW; útil para **medir** (estatísticas PCL) | Ambos, opcional | D3D11/12, Vulkan (`VK_NV_low_latency2`) | Licença do SDK NVIDIA |
| FSR 2/3 (analítico) | Upscaling e FG | Qualquer GPU (shader) | O FG aumenta | Não | Aprimorado | D3D12, Vulkan | MIT (FidelityFX) |
| FSR 4 / Redstone (ML) | Upscaling, FG e Ray Regeneration por ML | RDNA4 (suporte mais amplo [V]) | O FG aumenta | Não | Aprimorado | D3D12 primeiro; Vulkan [V] | Licença AMD; ver termos do SDK |
| **Anti-Lag 2** | Equivalente ao Reflex | Radeon (RDNA) | Reduz, se a GPU for o gargalo | Marginal | Opcional | D3D12, Vulkan (`VK_AMD_anti_lag`) | SDK AMD |
| XeSS SR | Upscaling por ML/DP4a | Qualquer (melhor com XMX) | — | Não | Aprimorado | D3D12, Vulkan, D3D11 | Licença Intel |
| XeSS FG / XeLL | FG / baixa latência | Arc (FG) | FG aumenta, XeLL reduz | XeLL marginal | Opcional | Principalmente D3D12 [V] | Licença Intel |
| VRS | Reduz a taxa de shading em regiões | Turing / RDNA2 / Xe+ | — | Não (piora a nitidez) | **Não usar** | VK, D3D12 | — |
| **VRR (G-Sync/FreeSync)** | O monitor acompanha o framerate | Monitor + GPU | Baixa latência sem tearing *abaixo* do refresh máximo | **Sim** | Ambos | Present mode + driver | — |
| HDR10 | Maior faixa de luminância | Monitor HDR | Desprezível | Neutro. Risco de mudar o "visual" | Aprimorado | VK, D3D12 | — |
| Ray tracing / path tracing por hardware | Iluminação por RT | RTX / RDNA2+ / Arc | Pesado na GPU | Não | Aprimorado (futuro distante) | VK RT, DXR | — |
| Mesh shaders | Pipeline de geometria | Turing+ / RDNA2+ | — | Não | **Não usar** | VK, D3D12 | — |
| Melhoria de textura por IA / neural | Upscaling offline de texturas | Nenhum em runtime, se feito offline | — | Neutro | Pipeline de assets, offline | — | Atenção à licença dos modelos e dos assets gerados |

**Conclusão:**
- Na Fase 6, criar uma **abstração de marcadores de latência** (início da simulação, amostragem de input, submissão, present). Reflex e Anti-Lag 2 entram como provedores opcionais, sobretudo para medir PCL e para notebooks fracos.
- Adiar todos os upscalers e o frame generation para a Fase 11, atrás de uma fronteira de plugin, talvez para sempre.
- **O frame generation deve ser impossível de ativar no Modo Competitivo.**

---

## 5. Arquitetura de renderização

### 5.1 Forward, deferred ou clustered

- A iluminação do QW é **lightmap pré-calculado mais poucas luzes dinâmicas** (foguetes, clarões de tiro, brilho de quad/pent). O deferred gasta banda e compatibilidade com MSAA para resolver um problema de "muitas luzes" que o QW não tem.
- **Recomendação: renderização forward.**
  - Modo Competitivo: lightmap × albedo clássico, com as luzes dinâmicas somadas no shader a partir de uma pequena lista em uniform/SSBO (≤ 32).
  - Modo Aprimorado: **clustered forward** (um passe de compute distribui as luzes em froxels), com muitas luzes, normal/specular maps e sombras no mesmo pipeline.
  - Os dois modos compartilham o mesmo frame graph; o Aprimorado só acrescenta passes.

### 5.2 Subsistemas

| Elemento | Abordagem |
|---|---|
| BSP e PVS | Descompressão do PVS na CPU para a folha da visão → lista de superfícies visíveis ordenada por material num vertex buffer persistente → draws indiretos. Culling na GPU é desnecessário. Também suportar BSP2/HLBSP via PEXT, por compatibilidade |
| Lightmaps | Em atlas, em texturas grandes. Os estilos de luz animados (strings `lightstyle` a 10 Hz) usam 4 slots de estilo por superfície, combinados no shader. **Sem reenvio pela CPU**, o que é melhor que a abordagem clássica |
| MDL | Enviar todos os frames uma vez e interpolar vértices no vertex shader (lerp do frame A para o B). A interpolação deve ser opcional, porque a comunidade competitiva diverge sobre ela |
| Sprites, partículas | Quads instanciados; simulação de partículas na GPU opcional (Aprimorado). O Competitivo mantém a opção das partículas quadradas clássicas |
| Céu | Céu clássico de duas camadas com rolagem, e skybox em cubemap |
| Água / transparências | Distorção clássica no fragment shader; `r_wateralpha`; passe transparente ordenado. No Aprimorado: refração/reflexão via cópia de tela |
| Neblina | Por fragmento, a partir do worldspawn ou do comando `fog` |
| Texturas | Paleta → RGBA no carregamento (ou LUT de paleta no shader, para o visual autêntico e os fullbrights). Texturas de substituição em TGA/PNG/DDS/KTX2 |
| Skins / cores | Remapeamento das cores superior/inferior no shader, a partir de uma máscara de índices de paleta. **Skins e cores forçadas para inimigos são recursos competitivos** (convenções `enemyskin`/`teamskin` do ezQuake) |
| Pós-processamento | Competitivo: nenhum, ou só uma LUT barata de gama/contraste. Aprimorado: tonemapping, bloom, SMAA/TAA, saída HDR |
| Antialiasing | Competitivo: MSAA ou nenhum. Nunca temporal por padrão |

### 5.3 Dois perfis, uma arquitetura

```mermaid
flowchart LR
  Scene[Extração da cena<br/>PVS, entidades, partículas] --> FG[Frame graph]
  FG --> C1[Mundo opaco + modelos]
  C1 --> C2[Céu]
  C2 --> C3[Transparentes/água/partículas]
  C3 --> HUD[HUD/UI]
  HUD --> Present
  FG -.só no Aprimorado.-> E1[Compute de clustering de luzes]
  FG -.só no Aprimorado.-> E2[Shadow maps]
  FG -.só no Aprimorado.-> E3[Pós: tonemap/bloom/AA/upscale]
```

**Invariante:** a geometria relevante para a jogabilidade (posições das entidades, origem da visão, viewheight, cálculo do FOV, frames dos modelos) é calculada uma única vez, na etapa de *extração da cena*, antes de os perfis se separarem. O Modo Aprimorado só pode mudar a aparência, nunca as posições. Isso deve ser garantido por um teste: renderizar os dois perfis a partir de uma demo e comparar as projeções das entidades na tela.

---

## 6. Arquitetura de baixa latência

### 6.1 As quatro frequências

| Relógio | Típico | Responsável | Observações |
|---|---|---|---|
| **Amostragem de input** | Mouse de 1 a 8 kHz | SO → thread de input | Acumular, com timestamp |
| **Física / comando (rede)** | ~77 Hz (norma da comunidade; o servidor impõe limites, ex.: verificações de `sv_maxfps`/`msec` do MVDSV) | Simulação | Cada `msec` do usercmd ≈ 13 ms. **Precisa respeitar o que o servidor espera** |
| **Renderização** | 240 a 1000+ FPS, ou travada num múltiplo do refresh | Render | As visões são interpoladas ou extrapoladas entre estados previstos, com os ângulos mais recentes do mouse aplicados **no momento do render** |
| **Atualização do monitor** | 144 a 500+ Hz | Monitor | VRR ou fixa |

**O truque principal são os ângulos de visão.** A posição vem da física prevista na taxa de comando, interpolada para renderizar suave. **Os ângulos de visão são lidos do mouse imediatamente antes de cada render**, então a latência da mira acompanha a taxa de renderização, não os 77 Hz. (A física independente do ezQuake segue o mesmo princípio.) O ângulo enviado no próximo usercmd é o último acumulado.

### 6.2 Desenho do loop

```mermaid
sequenceDiagram
  participant IT as Thread de input
  participant NT as Thread de rede
  participant MT as Principal/Simulação
  participant RT as Submissão do render
  IT->>MT: anel lock-free: deltas do mouse + timestamps em ns
  NT->>MT: fila SPSC: pacotes recebidos (com timestamp)
  MT->>MT: no tick de comando: monta usercmd, prevê (pmove)
  MT->>NT: envia pacote (ou envia direto)
  MT->>RT: por quadro: estado interpolado + ângulos mais recentes
  RT->>RT: espera (present_wait / objeto waitable), lê input tarde, grava, submete, apresenta
```

- **Threads:**
  - **Input:** eventos Raw Input/SDL, prioridade máxima.
  - **Rede:** recv bloqueante, timestamp em todo pacote e **nenhuma** lógica de jogo.
  - **Principal:** simulação, extração da cena e submissão do render. Uma única thread mantém os quadros do QW determinísticos e baratos.
  - **Áudio:** callback do miniaudio.
  - O carregamento de assets usa um pequeno pool de jobs.
- **Apresentação:**
  - Padrão competitivo: `IMMEDIATE` (com tearing, menor latência), ou `FIFO` com VRR e limite de FPS alguns quadros abaixo do refresh (recomendação comum para VRR; verificar para cada tecnologia de monitor).
  - O `MAILBOX` dá baixa latência sem tearing, mas desperdiça trabalho de GPU. Oferecer como opção.
  - Manter no máximo 2 frames em voo, com cadência por `present_wait` para que a CPU não corra na frente. A "fila de render" é a principal latência escondida.
- **Limitador de quadros:**
  - Windows: `CreateWaitableTimerEx` com `CREATE_WAITABLE_TIMER_HIGH_RESOLUTION`, seguido de uma espera ativa curta nos últimos ~0,5 ms.
  - Linux: `clock_nanosleep(CLOCK_MONOTONIC, TIMER_ABSTIME)` mais espera ativa.
  - Não depender do `timeBeginPeriod` (mudança de comportamento no Windows 11). A espera ativa deve ser opcional, por causa dos notebooks.
- **Prioridades:**
  - Windows: `MMCSS` (tarefa "Games") para as threads principal e de render.
  - Linux: ajustes normais de `nice` e, opcionalmente, `rtkit`.
  - **Sem afinidade de CPU por padrão:** em CPUs híbridas (núcleos P/E), afinidade fixa atrapalha, a não ser que seja configurada a partir de medições.
- **Memória:** nenhuma alocação no heap por quadro. Usar alocadores em arena por quadro, SoA nos arrays de entidades e pools fixos para os buffers de rede.

### 6.3 Sistema de medição (desde a Fase 1)

| Métrica | Método |
|---|---|
| Tempo de quadro da CPU e variância (p50/p99/p99,9, máx.) | Timestamps de alta resolução, histogramas móveis, gráfico na tela |
| Tempo de quadro da GPU | Timestamp queries do Vulkan |
| Present até a tela | `present_id`/`present_wait`; PCL do fabricante (estatísticas do Reflex) quando houver |
| **Input-to-photon** | Externo: **NVIDIA LDAT**, fotodiodo + Arduino, ou câmera de alta velocidade (1000 fps+) num mapa de teste de clique-até-clarão. O OSLTT é uma opção open source [V]. **Nunca divulgar números sem isso** |
| Polling do input | Eventos por segundo; diferença entre o timestamp do evento e seu consumo |
| RTT, perda, jitter e choke de rede | Acks do netchan, `svc_chokecount`, timestamps de pacote → gráfico |
| Erro de predição | Diferença entre a origem prevista e a do servidor no comando confirmado (tamanho e frequência das correções) |
| Atraso de interpolação | Tempo do render menos o tempo do snapshot |
| Regressão | Benchmark headless (estilo timedemo) de um MVD fixo que gera JSON, comparado no CI em máquinas fixas |

---

## 7. Motor de rede

- **Threads:** desenho **híbrido**. Uma thread dedicada faz recepção, timestamp, validação de tamanho e checksum, e coloca na fila. A interpretação para o estado do jogo acontece na thread principal, no início do tick, o que mantém o estado em uma só thread e dispensa locks. O envio acontece logo após criar o usercmd, na thread principal; como não bloqueia, não precisa trocar de thread.
- **Camadas:**
  1. Socket (UDP IPv4/IPv6; TCP para QTV)
  2. Netchan (sequência, alternadores do confiável, fragmentação quando o PEXT permitir, qport)
  3. Codec de mensagens (leitor/escritor com verificação de limites, condicionado ao conjunto de capacidades)
  4. Máquina de estados do protocolo (conectando → challenge → etapas de signon → ativo → desconectado; timeouts; reconexão automática com o mesmo qport)
  5. Armazém de snapshots (anel de 64 frames, aplicação de deltas)
  6. Predição e interpolação
- **Várias sessões:** desenhar a `Session` como objeto desde o primeiro dia. A sessão de jogo, os fluxos de QTV, a reprodução de demos e os pings do navegador de servidores usam o mesmo codec. Assim o caminho de demo e o de rede são idênticos (demo = entrada de rede gravada), o que é importante para os testes.
- **Navegador de servidores:** consultar os masters (UDP, no estilo `c\n`) e as APIs HTTP da comunidade (QuakeWorld hub e similares; verificar endpoints e termos). Pings de `status` em paralelo, com limite de taxa.
- **Nenhum protocolo novo.** Recursos modernos opcionais (por exemplo, downloads melhores) só pela negociação de extensões que já existe.

---

## 8. Compatibilidade de jogabilidade e física

**Tem de ser idêntico:**
- O pmove: aceleração no chão, atrito (incluindo a antecipação de atrito na beirada), aceleração no ar com o teto de wishspeed 30 (é isso que faz o strafejump funcionar), regras de pulo, waterjump, escadas quando aplicável, o recorte do `PM_FlyMove` com até 4 planos, step-up de 18 unidades e o `PM_NudgePosition`.
- Tamanhos de hull.
- O comportamento de precisão numérica: coordenadas quantizadas a 1/8 de unidade no protocolo clássico, contra float com PEXT.
- A fixação e o arredondamento do `msec`, o tratamento do `pm_type` (Z_EXT), o movimento de espectador, o viewheight e o tratamento de teleportes.

**Armas e projéteis são decididos no servidor.** O cliente prevê apenas o que o ezQuake prevê (por exemplo, extrapolação de projéteis e predição do frame da arma com a extensão de troca no servidor). Não invente predições que o servidor não possa confirmar.

**Como validar sem copiar código:**
1. **Testes de rastro dourado (golden trace):** gravar MVDs e QWDs num MVDSV local, usado como caixa-preta. Eles contêm as origens e velocidades autoritativas dos jogadores a cada frame e, para o próprio cliente, os usercmds enviados. Reaplicar os usercmds no pmove do QWNext a partir do estado gravado e exigir desvio por passo ≤ épsilon (idealmente bit a bit no protocolo clássico quantizado).
2. **Teste diferencial ao vivo:** um bot headless do QWNext e um cliente de referência enviam scripts de usercmd *idênticos* a um MVDSV local (corridas de strafejump, sequências de bhop, deslizar em rampa, atrito na beirada, saída da água). Comparar as posições no servidor.
3. **Suíte de mapas de teste:** BSPs pequenos feitos para isso (rampas, escadas, paredes finas, quinas, água, teleportes).
4. **Fuzzing de deltas** contra o servidor, para achar divergências.

A física deve ser determinística **dada a mesma sequência de usercmds e de `msec`**. Essa propriedade é o contrato de regressão.

---

## 9. Arquitetura de input

- **Windows:**
  - O SDL3 usa Raw Input no modo de mouse relativo. Com mouses de 4 a 8 kHz, o custo de um `WM_INPUT` por mensagem é um problema conhecido.
  - A boa prática é uma **thread de input dedicada** com janela oculta própria, leitura em lote via `GetRawInputBuffer`, deltas com timestamp e anel lock-free. O SDL3 avançou nisso (processamento de raw input em thread separada na 3.x; verificar as hints atuais).
  - **Plano:** começar pelo SDL3, criar um backend nativo de Raw Input atrás da mesma interface e ficar com o que *medir* melhor em latência de evento e uso de CPU a 8 kHz.
- **Linux:** o SDL3 no Wayland usa `zwp_relative_pointer_v1` + `pointer_constraints` (deltas sem aceleração); no X11 usa eventos raw do XInput2. Acesso direto ao evdev exige o grupo `input`, então só como opção.
- **Política:**
  - Nunca aplicar a aceleração do SO.
  - Sensibilidade em graus por contagem (compatível com `sensitivity` × `m_yaw` 0,022), com as opções legadas do tipo `m_accel` e precisão sub-pixel opcional (o resto é acumulado entre quadros).
  - Tratar a perda de foco (soltar a captura e limpar o estado das teclas).
  - Vários teclados e mouses funcionam como um único dispositivo lógico.
  - Binds baseados em scancode, preservando os nomes legados do `bind`.
- **Medição:** timestamp do evento (o SDL3 fornece em ns), depois consumo, depois present. Usar os equipamentos LDAT/fotodiodo da seção 6.3.

---

## 10. Áudio

| Opção | Licença | Veredito |
|---|---|---|
| **miniaudio** | Domínio público / MIT-0 | **Recomendado.** Arquivo único; WASAPI (modo compartilhado de baixa latência, exclusivo opcional), PulseAudio/ALSA (PipeWire via pipewire-pulse, sem backend nativo), AAudio/OpenSL no Android; avisos de troca de dispositivo |
| OpenAL Soft | LGPL | Bom HRTF. Usar só como backend espacial opcional, se os usuários quiserem HRTF |
| Áudio do SDL3 | zlib | Funciona, mas é mais básico; reserva aceitável |
| WASAPI/PipeWire nativos | — | Não compensa; o miniaudio já os encapsula |

- **Mixer próprio:** os 8 canais por entidade do QW mais os sons estáticos e de ambiente.
- **Espacialização:** estéreo clássico (atenuação por distância e pan), que precisa soar "certo" para os veteranos; HRTF opcional no Modo Aprimorado.
- **Mixagem:** em float a 48 kHz, com buffer de ~5 a 10 ms (medir os underruns).
- **Voz:** Opus, se o PEXT2_VOICECHAT for implementado.

---

## 11. Interface e experiência do usuário

| Opção | Avaliação |
|---|---|
| **Dear ImGui** (MIT) | Ideal para console, overlays de depuração, gráficos de desempenho e a ferramenta do editor de HUD. Não serve para uma interface de produto polida e com temas |
| **RmlUi** (MIT) | UI em modo retido, no estilo HTML/CSS, desenhada pelo *seu* renderizador, com data binding e pegada pequena. **Recomendada para menus, navegador de servidores, configurações e perfis** |
| Qt | Forte, mas pesado, com obrigações da LGPL; seu loop de eventos e de janelas briga com o loop do jogo. Rejeitar |
| CEF / Ultralight | Chromium pesado / proprietário. Rejeitar |
| UI totalmente própria | Custo alto; só para o HUD dentro do jogo |

- **Diretriz do usuário (D13):** interface inteiramente nova e moderna: menus, botões, HUDs e layouts. O menu tradicional do Quake não entra, nem como opção padrão. O modo broadcast/demo viewer já prototipado pelo usuário é a referência inicial de HUD.
- **HUD:** sistema próprio de elementos guiado por dados (layout em JSON/TOML). Importar as cvars `hud_*` do ezQuake numa camada de compatibilidade, porque as configs dos veteranos são condição para a adoção.
- **Console:**
  - Sistema completo de cvars, comandos e aliases, `exec` e a semântica do `cfg_load`.
  - Uma *tabela de mapeamento* de nomes de cvars legados (nomes do ezQuake → QWNext).
  - Filtro de `stufftext` com lista permitida e lista bloqueada; comandos perigosos como `bind` e `alias` tratados com cuidado.
- **Matchmaking:** só pelos serviços que a comunidade já tem. Verificar quais APIs existem; não presumir.

---

## 12. Sistema de arquivos e conteúdo

- **Essenciais:** PAK, BSP29 (mais BSP2 / 2PSB), MDL, SPR, WAD2 (gfx.wad e texturas embutidas no BSP), LMP, skins PCX, paleta/colormap, WAV, arquivos `.loc` e `.cfg`.
- **Adições modernas:**
  - PK3/ZIP (FTE e ezQuake usam).
  - Texturas e skins de substituição em TGA/PNG/JPEG (convenções de nomes do ezQuake).
  - Texturas comprimidas DDS/KTX2.
  - Música OGG/Opus.
  - Lightmaps coloridos externos `.lit`.
  - MD3 (substituições comuns; D) e IQM (P).
  - WAL é do Quake 2: não é necessário.
- **VFS:** ordem de montagem id1 → qw → gamedir (`*gamedir` do serverinfo) → pastas do usuário. Busca sem diferenciar maiúsculas no Linux. Sanitização de caminhos (rejeitar `..`, caminhos absolutos e letras de unidade). Downloads gravados só numa pasta isolada.
- **Carregamento:** decodificação assíncrona no pool de jobs, upload para a GPU numa fila de transferência com timeline semaphores, hash de conteúdo para os caches e pré-carregamento na troca de mapa.

---

## 13. Multiplataforma

| Área | Windows | Linux | Android | macOS |
|---|---|---|---|---|
| Janela/input | SDL3 (+ Raw Input nativo) | SDL3 (Wayland/X11) | SDL3 (toque, gamepad, captura do mouse) | SDL3 |
| GPU | Vulkan 1.3 | Vulkan 1.3 (Mesa/NV) | Vulkan 1.1–1.3; GPUs em tiles; qualidade de driver variável | MoltenVK (portability subset) |
| Áudio | miniaudio/WASAPI | miniaudio/PipeWire | miniaudio/AAudio | miniaudio/CoreAudio |
| Distribuição | Zip portátil, instalador | AppImage, Flatpak | APK/AAB | Exige notarização |

**A realidade do Android:**
- GPUs em tiles preferem operações de load/store ajustadas para tiles (dynamic rendering com clear/dontcare).
- O throttling térmico domina o desempenho.
- Controles por toque são um projeto de UX à parte.
- O público de QW no Android é pequeno.

Um único código-base funciona porque SDL3 + Vulkan + miniaudio cobrem tudo isso. O custo de abstração é mínimo se o código de plataforma ficar em `platform/`, com seleção em tempo de compilação em vez de polimorfismo em tempo de execução.

---

## 14. Linguagem e ferramentas

| Opção | Veredito |
|---|---|
| **C++20** | **Base recomendada.** Concepts, `std::span`, designated initializers, `<bit>`. Os módulos ainda são desajeitados entre MSVC/Clang/GCC e CMake, então evitar por ora |
| C++23 | Usar de forma seletiva onde os três compiladores concordam (`std::expected`, `std::to_underlying`, `std::print` quando disponível), com controle por feature |
| C++26 | Não está pronto (reflexão e contracts são atraentes, mas faltam anos para serem portáveis) |
| Rust | Excelente para parsing seguro de pacotes. Mas os ecossistemas de Vulkan, SDL3 e SDKs de fabricantes são C/C++ primeiro, e a comunidade e os contribuidores de QW são centrados em C. Rust puro é viável (ash/wgpu), com um grupo menor de contribuidores nesse nicho |
| Híbrido | Possível (por exemplo, um crate Rust de parsing via ABI C), mas dobra a complexidade do build. Não recomendado para equipe pequena |

**Ferramentas:**
- **Build:** CMake (≥ 3.28) + Ninja + presets. Clang/clang-cl como principal nos dois SOs (um único compilador para diagnósticos e sanitizers), com MSVC e GCC no CI para portabilidade.
- **Dependências:** vcpkg em *manifest mode* com baseline fixada, ou fontes incluídos no repositório com checksums. **Preferir incluir um conjunto pequeno:** SDL3, Volk, VMA, miniaudio, RmlUi, Dear ImGui, Tracy, zlib/miniz, stb_image ou libspng, Opus (opcional) e um framework de testes.
- **Testes:** Catch2 v3 (mais simples) ou GoogleTest. Qualquer um serve; o Catch2 é mais leve.
- **Análise:** clang-tidy; ASan/UBSan/TSan no CI; **libFuzzer em todos os parsers** (netchan, mensagens, BSP/MDL/SPR/PCX/WAD/PAK, arquivos de demo).
- **Profiling:** Tracy (CPU, zonas de GPU, memória, contenção de locks), RenderDoc, Nsight Graphics/Systems, Radeon GPU Profiler + Radeon Memory Visualizer, Intel GPA (a Intel mudou de foco; verificar o status atual) e PIX, se um dia houver D3D12.

---

## 15. Segurança e manutenção

- **Modelo de ameaça:** servidores maliciosos existem (`stufftext`, downloads, pacotes malformados), assim como arquivos de demo e de mapa maliciosos.
- **Parsing:** um único `MsgReader` com leituras limitadas, que *nunca* lê além do fim. Uma leitura excedente marca erro e a conexão é derrubada (sem comportamento indefinido). Validar índices de entidade, modelo, som e jogador contra os limites negociados. Fuzzing em tudo.
- **Stufftext:** classificar os comandos (seguro / precisa estar na lista permitida / nunca). No modo de desenvolvimento, registrar no console os comandos enviados pelo servidor.
- **Downloads:** lista de extensões permitidas (`.bsp .mdl .spr .wav .pcx .png .tga .lmp .loc`), limites de tamanho, sanitização de caminhos e nada executável.
- **Plugins:** se houver, usar uma **camada de script isolada** (por exemplo, Lua 5.4 ou Wasm via wasm3/WAMR), sem acesso a arquivos ou rede por padrão. *Plugins nativos em DLL convidam cheats e travamentos*, e a comunidade competitiva rejeitaria um cliente com ABI de plugin sem restrições.
- **Relatórios de falha:** Sentry Native ou Crashpad (opt-in, com política de privacidade); minidumps guardados localmente.
- **Migração de configuração:** esquema de config versionado, importador de configs do ezQuake, e nunca reescrever `.cfg` do usuário em silêncio.
- **Cadeia de suprimentos:** versões e hashes fixados, SBOM (CycloneDX), builds reproduzíveis quando possível e releases assinados.
- **Postura antifraude:** definir na Fase 0 com os administradores das ligas. Um cliente open source não consegue ter antifraude forte. O ecossistema sempre usou verificações sociais e de ruleset, além de ferramentas no servidor. Não prometer mais que isso.

---

## 16. Projetos de referência: o que aproveitar e o que evitar

| Projeto | Aprender | Evitar |
|---|---|---|
| ezQuake | A lista de recursos que os veteranos esperam: física independente, sistema de HUD, multiview, respostas `f_*`, configs, macros de teamplay (`$health`, `%l`) | Estado global monolítico, renderizador preso ao GL legado, décadas de cvars acumuladas |
| FTEQW | Especificações das extensões; o CSQC como alerta sobre escopo; design multiprotocolo | O excesso de escopo de "suportar tudo" |
| MVDSV / KTX | O que o *servidor* espera: limites de taxa, verificações de `msec`, rulesets | — |
| vkQuake | Um renderizador Vulkan prático para Quake, um sistema de tarefas, agrupamento de lightmaps/superfícies no Vulkan | Protocolo NetQuake (não é QW) |
| QuakeSpasm / Ironwail | Ironwail: técnicas modernas de GL (lightmaps e culling na GPU, desempenho altíssimo em mapas antigos); boas ideias de desempenho para BSP | Foco em NQ; somente GL |
| DarkPlaces | Iluminação em tempo real sobre conteúdo do Quake; referência para o Modo Aprimorado | Pouca manutenção; física divergente |
| SDL3 | A camada de plataforma | — |
| bgfx / Diligent / wgpu | Ideias de desenho de API de RHI | Adotar as convenções de um framework inteiro |

---

## 17. Arquitetura final

```mermaid
flowchart TB
  subgraph Plataforma[plataforma: SDL3 + backends nativos]
    Win[Janela/Monitor] --- In[Input: SDL3 / thread RawInput]
    Aud[miniaudio] --- Time[Timers de alta resolução] --- FS[Arquivos do SO]
  end
  subgraph Core
    VFS[VFS: PAK/PK3/pastas] --- Con[Console/Cvars/Comandos] --- Jobs[Pool de jobs] --- Log[Log/Trace]
  end
  subgraph Rede
    Sock[UDP/TCP] --> Chan[Netchan] --> Codec[Codec + capacidades] --> Sess[Máquina de estados da sessão]
    Demo[Fontes QWD/MVD/QTV] --> Codec
  end
  subgraph Jogo
    Snap[Snapshots] --> Pred[Predição pmove] --> Interp[Interpolação] --> World[Estado do mundo no cliente]
  end
  subgraph Render
    Ext[Extração da cena] --> FGraph[Frame graph: Competitivo / Aprimorado] --> RHI[RHI fina] --> VK[Vulkan 1.3]
  end
  subgraph UI
    Rml[RmlUi menus/navegador] --- Imgui[ImGui console/ferramentas] --- HUD[Sistema de HUD]
  end
  Plataforma --> Core --> Rede --> Jogo --> Render
  Jogo --> UI --> Render
  Jogo --> Snd[Mixer] --> Aud
```

| # | Área | Recomendação | Alternativas | Principal risco | Complexidade |
|---|---|---|---|---|---|
| 1 | Linguagem | C++20 (+ C++23 seletivo) | Rust | Segurança de memória, atenuada por fuzzing e sanitizers | — |
| 2 | Ferramentas | Clang/clang-cl + CMake/Ninja; MSVC e GCC no CI | Só MSVC | Divergência entre compiladores | B |
| 3 | API gráfica | Só Vulkan 1.3 (v1) | + D3D12 depois; SDL_GPU | Bugs de driver Windows em algumas iGPUs | M |
| 4 | Renderização | Forward (Competitivo), clustered forward (Aprimorado), um frame graph | Deferred | Escopo crescente no Aprimorado | M→A |
| 5 | RHI | Própria, fina, moldada ao QW | SDL_GPU | Os bugs são nossos | M |
| 6 | Shaders | Slang → SPIR-V, compilado offline e embutido | HLSL+DXC; GLSL+glslang | Maturidade do Slang (atenuada pela compatibilidade com HLSL) | B |
| 7 | Rede | Thread de rede para E/S, estado na thread principal, objetos Session, codec condicionado às capacidades | Tudo na thread principal | Casos de borda das extensões | A |
| 8 | Jogabilidade | pmove clean room + rastros dourados | — | Divergência sutil | A |
| 9 | Input | SDL3 + thread nativa de Raw Input (Windows) | Só SDL | Custo a 8 kHz | M |
| 10 | Áudio | miniaudio + mixer próprio | OpenAL Soft | Baixo | B |
| 11 | UI | RmlUi + Dear ImGui + HUD próprio | Qt, própria | Esforço de estilização no RmlUi | M |
| 12 | Arquivos | VFS em camadas, PAK/PK3, downloads isolados | — | Segurança de caminhos | B |
| 13 | Assets | Ler os formatos nativos direto; conversor offline opcional para KTX2 | — | — | B |
| 14 | Profiling | Tracy + RenderDoc + ferramentas dos fabricantes + LDAT/fotodiodo | — | — | B |
| 15 | Testes | Catch2, libFuzzer, rastros dourados de física, MVDSV headless no CI, comparação de render de demos | GoogleTest | Hardware de CI para desempenho | M |
| 16 | Plataformas | Windows + Linux primeiro; Android depois; macOS via MoltenVK, sem garantia | — | UX no Android | A |

- **Obrigatório (v1):** protocolo 28 + Z_EXT + downloads em blocos + PEXT básico, pmove, QWD/MVD, renderizador Competitivo, compatibilidade de console e configs, navegador de servidores, respostas `f_*`, Raw Input, overlay de medição.
- **Opcional:** QTV, multiview, renderizador Aprimorado, HDR, provedores Reflex/Anti-Lag, HRTF, voz.
- **Futuro:** backend D3D12, upscalers, RT, Android, macOS, scripts isolados.

### 17.1 Estrutura de repositório (somente proposta)

```
qwnext/
  CMakeLists.txt  CMakePresets.json  LICENSE  docs/
  docs/spec/          # especificações clean room de protocolo e física, vetores de teste
  docs/adr/           # registros de decisão de arquitetura (ADR)
  external/           # dependências incluídas, versões fixadas + checksums
  src/
    base/             # tipos, arenas, contêineres, log, tempo, assert
    platform/         # sdl3/, win32/ (rawinput, timers), linux/
    core/             # console, cvars, comandos, importação de config, jobs
    vfs/              # pak, pk3, pastas, isolamento
    formats/          # bsp, mdl, spr, wad, pcx, lmp, integração tga/png
    net/              # socket, netchan, codec, capacidades, sessão, master, qtv
    demo/             # leitura/gravação de qwd e mvd, índice de busca
    game/             # snapshots, pmove, predição, interpolação, macros de teamplay
    render/
      rhi/            # interface
      rhi_vulkan/
      scene/          # extração (independente do perfil)
      passes/         # mundo, modelos, céu, água, partículas, pós
      profiles/       # competitivo, aprimorado
      shaders/        # .slang
    audio/            # mixer, espacialização, backend miniaudio
    ui/               # integração rmlui, ferramentas imgui, hud
    app/              # loop principal, cadência de quadros, marcadores de latência
  tests/  unit/ fuzz/ physics_golden/ demo_render/ integration_mvdsv/
  tools/  latency_rig/ demo_analyzer/ asset_converter/
```

---

## 18. Roteiro (sem estimativas de tempo; complexidade relativa)

| Fase | Objetivos | Depende de | Entregas | Riscos | Validação | Complex. | Especialidade |
|---|---|---|---|---|---|---|---|
| **0 Pesquisa/especificações** | Decisão de licença; especificações de protocolo e física; contato com a comunidade; fixtures de teste (pcaps, MVDs) | — | Especificações, ADRs, corpus de testes, carta de intenção com MVDSV/KTX/ligas | Rejeição pela comunidade | Especificações revisadas por especialistas no protocolo | M | Protocolo, jurídico, comunidade |
| 1 Núcleo | base, console/cvars, VFS, log, Tracy, CI, harness de fuzzing | 0 | App headless carrega PAKs e roda configs | Engenharia excessiva | Unidade e fuzz no CI | M | C++ de sistemas |
| 2 Plataforma | Janela/input/timers SDL3, Raw Input nativo, limitador de quadros | 1 | App de teste de input com estatísticas de latência | Condições de corrida na thread de input | Taxas de eventos a 8 kHz, TSan limpo | M | Win32/Linux |
| 3 Base gráfica | RHI + Vulkan, present modes, present_wait, render de BSP/MDL a partir de demo | 1, 2 | Renderiza mapas e modelos; timers de GPU | Variação entre drivers | Testes de pixel, capturas RenderDoc, zero erros de validação | A | Vulkan |
| 4 Protocolo | Netchan, codec, signon, capacidades, downloads, consulta a masters | 1 | Conecta em vanilla e MVDSV, assiste como espectador | Casos de borda das extensões | Caixa-preta contra várias versões de servidor | A | Redes |
| 5 Movimento | pmove, predição, interpolação, física independente | 4 | Cliente jogável | Divergência de física | Rastros dourados; testes cegos com veteranos | A | Física |
| 6 Desempenho competitivo | Marcadores de latência, overlays, equipamento externo, Reflex/Anti-Lag (opcional) | 3, 5 | Relatório de input-to-photon medido contra o ezQuake no mesmo hardware | Erro de medição | Dados de LDAT/fotodiodo, p99 do tempo de quadro | M | Desempenho |
| 7 Assets | Substituições, PK3, carregamento assíncrono, skins, `.lit`, gráficos do HUD | 3 | Paridade de conteúdo | Peculiaridades dos formatos | Testes com corpus de assets | M | Gráficos/ferramentas |
| 8 Áudio | Mixer, espacialização, troca de dispositivo | 1 | Paridade de som | Diferenças sutis de mixagem | Testes A/B com veteranos | B | Áudio |
| 9 Demos/QTV | Gravar e tocar QWD/MVD, índice de busca, multiview, QTV | 4, 5 | Backend do navegador de demos | Casos de borda do MVD | Toca o acervo de demos da comunidade | M | Redes |
| 10 UI/UX | Menus RmlUi, navegador, configurações, editor de HUD, importação de configs do ezQuake | 1, 3 | UX de release candidate | Escopo | Testes de usabilidade | M–A | UI/UX |
| 11 Render avançado | Clustered forward, sombras, HDR, pós, upscalers opcionais | 3, 7 | Modo Aprimorado | Escopo crescente | Teste de invariância entre perfis | A | Renderização |
| 12 Expansão | Polimento de empacotamento no Linux, Android, macOS | todas | Ports | UX e drivers no Android | Matriz de dispositivos | A | Mobile |

> **Revisado em 2026-12-17:** a Fase 4 (Protocolo) vem logo depois da Fase 1, antes das Fases 2 e 3. Especificação detalhada do M1: `05-especificacao-m1.md`.

**Primeiro marco recomendado ("M1: Espectador Headless"):** um build de linha de comando, sem renderização, que:
- conecta a um servidor MVDSV + KTX local;
- completa o signon, incluindo a negociação Z_EXT e os downloads em blocos;
- entra como espectador e interpreta todas as mensagens sem erro durante 30 minutos de uma partida (com bots ou real);
- grava um QWD;
- passa no fuzzing do codec.

Isso testa primeiro a camada de compatibilidade mais difícil, e os riscos que ela revelar aparecem antes de qualquer investimento em UI. O M2 acrescenta então uma visualização mínima em wireframe com Vulkan da mesma sessão.

---

## 19. Registro de riscos

| # | Risco | Probabilidade | Impacto | Mitigação |
|---|---|---|---|---|
| R1 | Ligas e servidores não aceitam o cliente novo | Alta | Crítico | Contato na Fase 0; implementar `f_*`; transparência; builds de teste em servidores da comunidade |
| R2 | Divergência de física (a sensação "está errada") | Média | Crítico | Rastros dourados, testes diferenciais, testes cegos com veteranos |
| R3 | Contaminação por GPL num projeto não GPL | Média | Alto | Escolher GPLv2+, ou clean room documentado |
| R4 | Escopo crescendo em direção ao FTE | Alta | Alto | ADR de "fora do escopo": CSQC, protocolo NQ, formatos de Q2/Q3 |
| R5 | Problemas de driver Vulkan em algumas iGPUs no Windows | Média | Médio | CI e beta com hardware variado; RHI pronta para D3D12 |
| R6 | Exploits por servidores maliciosos | Média | Alto | Parser limitado, fuzzing, política de stufftext, downloads isolados |
| R7 | Afirmações de latência sem dados | Média | Alto (credibilidade) | Equipamentos externos; metodologia publicada |
| R8 | Esgotamento da equipe pequena / dependência de uma pessoa | Alta | Alto | v1 enxuta; documentação; ADRs |
| R9 | Mudança de licença de SDKs de fabricantes | Baixa | Baixo | Só como plugins opcionais |
| R10 | Lacunas de compatibilidade de configs afastam os veteranos | Alta | Médio | Importador de configs do ezQuake, tabela de aliases de cvars |

---

## 20. Pontos do pedido original que vale questionar

- **"Várias APIs gráficas":** não na v1. Cada backend dobra, grosso modo, o trabalho de QA gráfico, e o benefício para o QW é mínimo.
- **Gravação de comandos multithread, mesh shaders, work graphs, DirectStorage, VRS:** resolvem problemas que o QW não tem.
- **DLSS/FSR/XeSS no núcleo:** no máximo um plugin do Modo Aprimorado. O frame generation precisa ficar bloqueado no Modo Competitivo.
- **Gerenciamento de plugins nativos:** um risco de cheats e de estabilidade. Script isolado, ou nada.
- **"Integração com matchmaking":** depende de serviços da comunidade que podem não ter APIs estáveis. Tratar como integração externa, não como pilar da arquitetura.
- **1000+ FPS como meta em si:** as metas reais são latência input-to-photon baixa e *estável* e nenhuma fila de render. Medir isso.

---

## 21. Bibliografia (fontes primárias; links não reverificados nesta sessão)

- Especificação e registro do Vulkan: https://registry.khronos.org/vulkan/ · Vulkan Guide: https://github.com/KhronosGroup/Vulkan-Guide
- Anúncio do Vulkan 1.4: https://www.khronos.org/news/ · VMA: https://github.com/GPUOpen-LibrariesAndSDKs/VulkanMemoryAllocator · Volk: https://github.com/zeux/volk
- D3D12 / Agility SDK: https://devblogs.microsoft.com/directx/ · https://microsoft.github.io/DirectX-Specs/
- Flip model e swapchains waitable do DXGI: https://learn.microsoft.com/windows/win32/direct3ddxgi/
- Especificação do OpenGL 4.6: https://registry.khronos.org/OpenGL/
- SDL3 e SDL_GPU: https://wiki.libsdl.org/SDL3/ · https://github.com/libsdl-org/SDL
- wgpu: https://github.com/gfx-rs/wgpu · Dawn: https://dawn.googlesource.com · Diligent: https://github.com/DiligentGraphics/DiligentEngine · bgfx: https://github.com/bkaradzic/bgfx
- Slang: https://github.com/shader-slang/slang · DXC: https://github.com/microsoft/DirectXShaderCompiler
- NVIDIA Streamline/DLSS/Reflex: https://developer.nvidia.com/rtx/streamline · https://developer.nvidia.com/performance-rendering-tools/reflex · https://github.com/NVIDIAGameWorks/Streamline
- AMD FidelityFX SDK / Anti-Lag 2: https://gpuopen.com/fidelityfx-sdk/ · https://gpuopen.com/fidelityfx-antilag2/
- Intel XeSS: https://github.com/intel/xess · https://www.intel.com/content/www/us/en/developer/topic-technology/gamedev/xess.html
- Timers de alta resolução no Windows: https://learn.microsoft.com/windows/win32/api/synchapi/nf-synchapi-createwaitabletimerexw · Mudanças no timeBeginPeriod: https://learn.microsoft.com/windows/win32/api/timeapi/nf-timeapi-timebeginperiod
- Raw Input: https://learn.microsoft.com/windows/win32/inputdev/raw-input · Relative pointer do Wayland: https://wayland.app/protocols/relative-pointer-unstable-v1
- miniaudio: https://miniaud.io · OpenAL Soft: https://openal-soft.org · Opus: https://opus-codec.org
- RmlUi: https://github.com/mikke89/RmlUi · Dear ImGui: https://github.com/ocornut/imgui · Tracy: https://github.com/wolfpld/tracy · RenderDoc: https://renderdoc.org
- QuakeWorld: id-Software/Quake (GPL): https://github.com/id-Software/Quake · ezQuake: https://github.com/QW-Group/ezquake-source · MVDSV: https://github.com/QW-Group/mvdsv · KTX: https://github.com/QW-Group/ktx · FTEQW: https://sourceforge.net/projects/fteqw/ (e o espelho no GitHub) · vkQuake: https://github.com/Novum/vkQuake · Ironwail: https://github.com/andrei-drexler/ironwail · Hub da comunidade: https://www.quakeworld.nu
- Documentação do protocolo: Unofficial Quake Specs e notas do protocolo QW (wikis da comunidade), e a documentação de extensões no repositório do FTE. **Use essas fontes para a especificação, e as capturas caixa-preta como verdade.**
