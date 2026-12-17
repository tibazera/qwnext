# Testes, fuzzing e CI

## 1. Unitários (`tests/test_main.cpp`, alvo `qwnext-tests`)
- Usam apenas `assert`, sem framework. São compilados com `-UNDEBUG`, então valem também no build de release.
- Ao final imprimem `tests: OK`.

| Teste | Cobre |
|---|---|
| CRC / MD4 | Valor de verificação 0x29B1, MD4("abc") |
| `MsgReader`/`MsgWriter` | Ida e volta, NUL obrigatório |
| Netchan | Reliable, ack, reenvio com perda |
| svc básico | serverdata, listas, deltas |
| `testSafePath` | Traversal, absoluto, drive, barra invertida |
| `testStuffFilter` | Separação de comandos, retenção, CRLF, aspas, comentário, macro, teto de 8 KiB |
| `testLimits` | Índice de som estático, cursor de soundlist e teto de 4096 estáticas: rejeita além do limite e mantém o alinhamento no limite |
| `testReplacementDeltas` | Frame RD completo, delta, remoção, frame fora de ordem rejeitado com estado preservado |

Com `-DQWNEXT_SANITIZE=ON`, tudo roda sob ASan/UBSan com `-fno-sanitize-recover=all`: qualquer diagnóstico aborta o processo.

## 2. Fuzzing (`tests/fuzz_svc.cpp`, alvo `fuzz-svc`)
- Compilação: `CC=clang CXX=clang++ cmake -DQWNEXT_FUZZ=ON`. A biblioteca `qwcore` inteira também é instrumentada.
- A entrada é uma sequência de `[u16 tamanho][pacote]` aplicada a **um único** parser, com sequências crescentes e `deltaSequence` definido como faria o cliente. Assim, os deltas alcançam bases válidas.
- As sementes ficam em `tests/fuzz-seeds/`: pacotes reais de uma demo do dm6, encadeados.
- Uma exceção é o resultado esperado para entrada ruim. Crash, leak ou UB são os bugs procurados.

```sh
./build/fuzz-svc corpus tests/fuzz-seeds -max_total_time=3600 -max_len=65536
```

## 3. Testes ao vivo (`tests/live/`, sempre em Linux/WSL)
Ambiente em `~/qwnext-srv`:
- ezquakesv (branch `csqc`, `EZQUAKE_SERVER_ONLY`) e MVDSV;
- KTX (`ktx/qwprogs.so`, `-progtype 1 -game ktx`);
- mapas GPL dm1–dm6.

| Script | Critério | O que faz |
|---|---|---|
| `rec.sh` | A1, A2, A5 | Sessão curta gravando `~/m1.qwd` |
| `mapchg.sh` | A3 | dm6 → dm4 → dm2 via fifo no stdin do servidor (`SRV=./mvdsv PORT=27599` para o MVDSV) |
| `a7.sh` | A7 | Servidor com `spectator_password`: precisa falhar com o motivo |
| `rd.sh` | RD | ezquakesv com `sv_pext_replacementdeltas 1`, troca de mapa, gravação |
| `play.sh` | A5 | ezQuake `csqc` em `timedemo` sob `xvfb-run` (sem janela). `DEMO=` escolhe o arquivo |

## 4. CI (`.github/workflows/ci.yml`)
- **A cada push/PR:**
  - build ASan/UBSan e unitários;
  - fuzz de 5 min.
- **Toda noite (cron 05:00 UTC):** fuzz de 1 h, que é o critério A6.
- `UBSAN_OPTIONS=halt_on_error=1`.

## 5. Estado dos critérios do M1
Ver `docs/06-relatorio-piloto-m1.md`.
