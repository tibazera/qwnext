# Roteiro de contribuição e release

Use este roteiro para deixar cada mudança fácil de revisar e para montar releases a partir do mesmo commit no Windows e no Linux.

## O que o GitHub deve exigir

O branch `main` já está configurado para aceitar mudanças por PR, com uma aprovação e revisão do CODEOWNER. Para bloquear PRs sem as notas acima, o workflow também tem o check `pr-checklist`, que falha quando as seções obrigatórias estão vazias. Depois que essa mudança do workflow entrar na `main`, marque `pr-checklist`, `test`, `render` e `fuzz` como *required status checks* em **Settings → Branches → Branch protection rule for `main`**. Sem marcar um check como obrigatório, o GitHub só o exibe; não impede merge quando falha.

## Em cada mudança

1. Combine mudanças grandes numa issue. Trabalhe num branch separado e mantenha o PR focado num assunto.
2. No PR, anote: problema ou objetivo, resumo do que mudou, principais arquivos/pastas, como testar e resultado. Declare limitações ou verificações que ficaram pendentes.
3. Atualize `docs/modulos/` se mudar comportamento, configuração ou arquitetura. Se a mudança for visível para jogadores, adicione uma nota na seção da próxima versão em `CHANGELOG.md`.
4. Rode os testes relevantes descritos em `docs/modulos/testes.md`. Mudanças de interface ou pacote também devem dizer quais telas e pacotes foram conferidos.
5. Para arte, código ou dados externos, anote URL/origem, licença e crédito necessário. Não inclua dados proprietários do Quake nem redistribua conteúdo sem autorização.
6. Não versione arquivos gerados em `dist/`, builds, executáveis, pacotes de release ou arquivos locais de jogo. O PR deve conter as fontes/documentação necessárias para reproduzir a mudança, não os artefatos prontos.

## Quando lançar

1. Confira se a versão desejada já foi publicada. Não reutilize uma versão que já tem release pública. Se a versão em `CMakeLists.txt` ainda não foi publicada, ela pode receber estas mudanças; caso contrário, aumente a versão ali.
2. Adicione no topo de `CHANGELOG.md` a seção `## X.Y.Z`. Escreva notas curtas para jogadores; `tools/release.sh` usa essa seção como notas da release.
3. Faça commit e push do código e espere o workflow `ci` terminar com sucesso para esse commit. O pacote Linux da release vem desse build do CI.
4. Compile o executável Windows da mesma versão em `build/win`. No ambiente MSYS2/Git Bash, rode:

   ```sh
   sh tools/release.sh "resumo curto da versão"
   ```

   O script monta `dist/qwnext-win64.zip` e `dist/QWNext-Setup.exe`, baixa do CI o pacote Linux do mesmo commit e prepara `dist/release/` com os dois pacotes e seus manifests (`update.txt` e `update-linux.txt`). Ele para se a versão ou o commit não corresponderem.

5. Revise os nomes, tamanhos, hashes e manifests em `dist/release/`; confirme que o instalador Windows e a instalação Linux incluem os arquivos necessários. Só então publique:

   ```sh
   sh tools/release.sh "resumo curto da versão" --publish
   ```

   A publicação requer árvore Git limpa e o commit enviado ao branch remoto. O comando cria `vX.Y.Z`; os clientes passam a encontrar essa versão pelo updater.

## Quando mudar o pacote de arte

Os pacotes de arte são separados dos artefatos do cliente. A pasta-fonte pode ficar fora deste repositório; não adicione os arquivos pesados gerados a um PR.

1. Gere os ZIPs e o manifesto de hashes com `python tools/art/package.py PASTA_QWNEXT dist/art-v2`.
2. Se `qwnext-arte.zip` mudar, atualize o hash fixado em `tools/package-installer.ps1` (instalador Windows) e `tools/package-linux.sh` (download usado no pacote Linux).
3. Publique primeiro os ZIPs de arte e `qwnext-arte.sha256` na release `arte-v2`. O pacote Linux busca a arte dessa release; mudar somente os hashes no código não atualiza o arquivo remoto.
4. Depois prepare a release do cliente pelo fluxo acima. O instalador Windows embute `qwnext-arte.zip`; Linux recebe esse pacote pelo download de arte.

## O que entregar para revisão

- PR com mudança pequena, explicação e checklist preenchido.
- Documentação de módulo e nota de changelog quando aplicáveis.
- Comandos de verificação e resultados, incluindo falhas ou etapas não rodadas.
- Origem, licença e crédito de qualquer conteúdo externo.
- Nenhum executável, ZIP/TAR de release, PAK ou outro arquivo de jogo do usuário.
