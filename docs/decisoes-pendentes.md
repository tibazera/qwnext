# Decisões pendentes (Fase 0)

## Linguagens futuras

Avaliar Rust para componentes novos e isolados — por exemplo parsers, ferramentas ou serviços — quando isso trouxer segurança de memória sem exigir uma reescrita ampla. Manter o cliente e o renderizador atuais em C++20; não há plano aprovado para migrá-los.

Estas decisões precisam ser tomadas **antes** de qualquer código.

| # | Decisão | Opções | Recomendação | Status |
|---|---|---|---|---|
| D1 | Licença do QWNext | GPLv2-ou-posterior; licença permissiva com processo *clean room* | **GPLv2+**, compatível com todo o ecossistema, com registro de proveniência | **Aprovada** |
| D2 | Aceitação pela comunidade | Contato com mantenedores de MVDSV/KTX e administradores de ligas | Fazer já na Fase 0 | **Aprovada** |
| D3 | Backend gráfico v1 | Somente Vulkan 1.3; Vulkan + D3D12; SDL_GPU | **Somente Vulkan 1.3** atrás de uma RHI fina; prototipar SDL_GPU para comparar | **Aprovada** (forward simples; SDL3 para janela e input) |
| D4 | Linguagem de shader | Slang; HLSL + DXC; GLSL | **GLSL + glslangValidator no M2** (Slang comprovado equivalente; revisitar quando o número de shaders crescer) | **Aprovada para o M2** (M2-D2) |
| D5 | Framework de UI | RmlUi + Dear ImGui; Qt; UI própria | **RmlUi + Dear ImGui** | Aberta |
| D6 | Visibilidade do repositório | Privado; público | Privado até a D1 estar decidida | **Aprovado:** público, sem release (24/12/2026) |
| D7 | URLs de "Synapse Engine" e "SparkEngine" | — | Precisam ser informadas para entrarem no estudo | Aberta |
| D8 | Inspeção real do código das engines de referência | Clone raso em pasta temporária, somente leitura | Autorizar para substituir os itens [V] | **Feita** (ver docs 03 e 04) |
| D9 | Referência de comportamento CSQC | FTE; PR2 do MVDSV; `MVD1_EZCSQC` | FTE como referência, os outros como compatíveis | Adiada (até a VM QC) |
| D10 | Primeiro marco (M1) | — | Espectador headless: signon, troca de mapa, 30 min, QWD reproduzível no ezQuake | **Aprovada** |
| D11 | Matriz de lançamento | — | Versões fixas de MVDSV/KTX/ezQuake/FTE; mapas clássico, coords estendidas e que exija RD | **Aprovada** |
| D12 | Validação da física | — | Demos + rastros instrumentados do MVDSV | **Aprovada** |
| D13 | Interface | — | **Tudo novo, padrão moderno:** menus, botões, HUDs e layouts redesenhados do zero. **Nada do menu tradicional do Quake.** Ponto de partida do HUD/demo viewer: modo broadcast do usuário (`uq-demo-viewer`, `feature/demo-viewer`). A compatibilidade com `hud_*` do ezQuake é só camada de importação, não o visual | **Aprovada (usuário)** |

## Pedido do usuário (2026-12-18): console, opções completas e compatibilidade com cfg do ezQuake

Fica para o fim, depois do M2/M3 da interface. Antes da implementação vem um estudo próprio.

1. **Console:** console do cliente com comandos e variáveis, histórico, autocompletar e ajuda inline.
2. **Opções completas:** a aba Ajustes em RmlUi com todas as opções de vídeo, skins e modelos, HUD, entrada, som e rede.
3. **Estudo de nomes** (primeira versão em `docs/estudos/nomes-comandos.md`, só com o ezQuake): antes de fixar a API pública de comandos e variáveis, comparar ezQuake, FTE e outros clientes e escolher os melhores nomes. Sem copiar a sujeira histórica.
4. **Compatibilidade com cfg do ezQuake** (primeiro passo feito: `importcfg ARQUIVO [apply]` com relatório, para as variáveis que o QWNext já tem; binds e aliases esperam o sistema de entrada):
   - um importador lê o `config.cfg` e os `exec` do ezQuake;
   - traduz o que tem equivalente (binds, sensibilidade, FOV, nomes, cores, skins, aliases);
   - mostra num relatório o que foi aplicado, o que foi convertido e o que foi ignorado, com o motivo;
   - nunca sobrescreve a configuração própria do QWNext sem confirmação.
   - "Inteligente" quer dizer: binds e aliases são analisados (por exemplo, scripts de arma e de report de time viram ações nativas quando der) e os conflitos são apontados.
5. **Reports e binds inteligentes:** reports de time e binds de comunicação como recurso nativo, configurável pela interface, sem depender de scripts de alias.

## Pendência técnica: fim exato dos presents (swapchain)
A troca de swapchain aposenta a antiga e a libera depois de 4 presents enfileirados; no encerramento, uma única espera do dispositivo. Nenhuma das duas prova que o motor de apresentação soltou os semáforos (o Codex aceitou como limite conhecido, documentado em `docs/modulos/render.md`). Correção completa: fences de present do `VK_EXT_swapchain_maintenance1` onde houver; sem a extensão, conclusão por reaquisição de imagem (amostra `swapchain_recreation` da Khronos). Fazer quando houver relato de travamento ou erro de validação na troca de V-sync, tamanho ou ao fechar.
