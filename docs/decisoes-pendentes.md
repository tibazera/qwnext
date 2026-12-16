# Decisões pendentes (Fase 0)

Estas decisões precisam ser tomadas **antes** de qualquer código.

| # | Decisão | Opções | Recomendação | Status |
|---|---|---|---|---|
| D1 | Licença do QWNext | GPLv2-ou-posterior; licença permissiva com processo *clean room* | **GPLv2+**, compatível com todo o ecossistema (ezQuake, MVDSV, KTX e FTEQW são GPL) | Aberta |
| D2 | Aceitação pela comunidade | Contato com mantenedores de MVDSV/KTX e administradores de ligas | Fazer já na Fase 0 | Aberta |
| D3 | Backend gráfico v1 | Somente Vulkan 1.3; Vulkan + D3D12; SDL_GPU | **Somente Vulkan 1.3** atrás de uma RHI fina; prototipar SDL_GPU para comparar | Aberta |
| D4 | Linguagem de shader | Slang; HLSL + DXC; GLSL | **Slang** (alternativa: HLSL + DXC) | Aberta |
| D5 | Framework de UI | RmlUi + Dear ImGui; Qt; UI própria | **RmlUi + Dear ImGui** | Aberta |
| D6 | Visibilidade do repositório | Privado; público | Privado até a D1 estar decidida | Privado |
| D7 | URLs de "Synapse Engine" e "SparkEngine" | — | Precisam ser informadas para entrarem no estudo | Aberta |
| D8 | Inspeção real do código das engines de referência | Clone raso em pasta temporária, somente leitura | Autorizar para substituir os itens [V] | Aberta |
