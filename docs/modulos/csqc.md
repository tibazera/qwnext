# CSQC (`src/csqc`)

O servidor pode oferecer um módulo em QuakeC que roda no cliente (`csprogs.dat`). O KTX usa o dele para prever armas, projéteis, gancho, teleporte e sons. A meta é compatibilidade completa com o CSQC do ezquake-source.

## Estado

1. **Feito:** máquina virtual (`vm.h`, `vm.cpp`) e builtins que não dependem do jogo (`builtins.cpp`).
2. **Falta:** baixar e conferir o módulo, negociar `FTE_PEXT_CSQC`, entidades de rede, cena, entrada e sons. Até lá o cliente não anuncia a extensão e o servidor usa o caminho comum.
3. **Depois:** os demais builtins do ezQuake (422 registrados lá; o módulo do KTX usa 62).

## Máquina virtual

- Bytecode versão 6, o que todo cliente roda. Escrita do zero; o comportamento dos builtins segue `src/csqc_builtins.c` do ezQuake (GPLv2+).
- **O módulo não é confiável.** Offsets, textos, entidades e saltos são conferidos; qualquer falha vira `VmError`, e quem hospeda desliga o módulo.
- **Limites:** 10 milhões de instruções por chamada, 64 chamadas aninhadas, 4096 entidades, 64 MB de textos.
- **Textos** criados pelo módulo vivem enquanto um global ou campo os guarda; a limpeza roda ao fim da chamada externa.
- **Entidade 0** é o mundo e só aceita escrita com `worldWritable`, durante `CSQC_Init` e `CSQC_WorldLoaded`.
- Funções declaradas `#0` são ligadas pelo nome.

## Conferência

`testCsqcVm` monta um módulo à mão e roda também 3000 versões corrompidas, com ASan. Com o módulo real do KTX (compilado com `fteqcc`) e os builtins que faltam trocados por funções vazias, `CSQC_Init` termina e 1000 chamadas de `CSQC_UpdateView` levam 0,95 ms.
