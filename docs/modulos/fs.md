# Módulo `fs`: sistema de arquivos virtual e checksum do mapa

**Arquivos:** `src/fs/vfs.h`, `vfs.cpp`

**Referência:** `common.c` / `fs.c` do Quake (`COM_FindFile`, `COM_LoadPackFile`) e `CM_LoadMap` do MVDSV, que calcula o checksum.

## 1. API
```cpp
Vfs vfs(basedir, gamedir);                    // gamedir vem do servidor (svc_serverdata)
std::optional<std::vector<uint8_t>> f = vfs.read("maps/dm6.bsp");
std::optional<MapChecksums> cs = mapChecksums(*f);
bool ok = safeRelativePath("maps/dm6.bsp");
```

## 2. Ordem de busca (igual à do Quake)
Para cada diretório, em ordem: `gamedir` (se for válido e diferente de `qw`/`id1`), depois `qw`, depois `id1`.
1. Os `.pak` do diretório, do **maior número para o menor** (`pak9` vence `pak0`).
2. Os arquivos soltos do diretório.

O primeiro que contiver o arquivo vence. Nomes dentro do PAK são comparados em minúsculas.

## 3. Segurança: o nome vem do servidor
O servidor escolhe o `gamedir` e os nomes dos modelos, então tudo é tratado como entrada hostil.
- `safeRelativePath` rejeita:
  - caminho vazio ou absoluto;
  - `\`, `:` (drive do Windows), componente vazio (`a//b`), `.` e `..`.
- `gamedir` precisa ser **um único componente** seguro. Um `gamedir` inválido é ignorado e a busca continua em `qw` e `id1`.
- **Contenção real:** diretórios, PAKs e arquivos soltos passam por `weakly_canonical`. Assim, um link simbólico que aponte para fora de `basedir` é recusado.
- **PAK:**
  - O cabeçalho precisa ser `PACK`.
  - O diretório (`dirofs`/`dirlen`) precisa caber no arquivo, com `dirlen` múltiplo de 64.
  - Cada entrada (`pos`/`len`) é verificada contra o tamanho do arquivo **antes** de qualquer alocação.
  - Entradas inválidas são ignoradas.

## 4. Checksum do mapa (`mapChecksums`)
O servidor confere o checksum no `prespawn`.
- `checksum` é o XOR dos MD4 dobrados (`blockChecksum`) de cada lump, **menos as entidades**.
- `checksum2` também ignora visibilidade, folhas e nós.
- **O que o cliente envia:** o `checksum` integral. O ezquakesv calcula o `checksum2` por outras regras; ver o relatório `docs/06`. O integral é o mesmo nos dois servidores e ambos o aceitam. Isso foi conferido com um MD4 independente em Python.

## 5. Limites conhecidos
- Não lê `.pk3` (zip) (`ponytail:` no `vfs.h`). Vai ser preciso quando um mapa só existir num pk3, e junto com downloads.
- Não há cache: cada `read` abre o arquivo de novo. Para o M1 basta, porque só o BSP é lido.

## 6. Testes
- `testSafePath` cobre traversal, absoluto, drive, barra invertida e barra dupla.
- O checksum é validado ao vivo: o servidor aceita o `prespawn` em dm1–dm6.
