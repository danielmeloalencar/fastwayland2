# Scripts de verificação

Todos os caminhos são resolvidos a partir da raiz do repositório; os scripts podem ser chamados de qualquer diretório.

## `check.sh`
Verificação obrigatória e não interativa para desenvolvimento e CI. Valida o ROADMAP e a sincronia do STATUS sem regravar documentos, depois executa formatação, clippy, testes Rust, typecheck e testes JS. Não executa testes de hardware nem de conformidade.

Se o STATUS estiver desatualizado, regenere-o explicitamente:

```sh
python3 scripts/status.py
scripts/check.sh
```

## `hw-test.sh`
Runner para testes de GPU, DRM/KMS, libinput, hotplug e sessão TTY. Os testes ficam em `tests/hardware/*.sh` e são executados em ordem lexical, cada um com timeout e log próprio.

```sh
scripts/hw-test.sh --list
scripts/hw-test.sh
FW_HW_TIMEOUT=20m scripts/hw-test.sh
```

**Segurança obrigatória:** antes de uma sessão TTY, mantenha acesso SSH de outra máquina ou o atalho `Ctrl+Alt+Shift+Esc` e watchdog ativos. O runner não substitui essas proteções. Preferir compositor aninhado para testes que não exigem DRM.

## `conformance.sh`
Runner para clientes de conformidade em `tests/conformance/*.sh`. Cada caso controla o compositor e os clientes necessários usando `FW_COMPOSITOR_BIN` e `FW_TESTCLIENT_BIN`. Assim como no hardware, há timeout e evidência por caso.

```sh
scripts/conformance.sh --list
scripts/conformance.sh
FW_CONFORMANCE_TIMEOUT=2m scripts/conformance.sh
```

A ausência de testes é informada e não finge cobertura. Para marcar um protocolo em `PROTOCOLS.md`, registre no JOURNAL/tarefa o diretório de logs produzido pelo caso correspondente.

## Contrato dos casos de teste
- Cada arquivo `.sh` é executado com Bash a partir da raiz do repositório.
- Retorno `0` significa sucesso; qualquer outro código significa falha.
- `FW_SUITE_TEST_NAME` contém o nome do caso e `FW_SUITE_LOG_DIR`, o diretório da execução.
- O runner captura stdout/stderr em `<nome>.log` e o resultado em `<nome>.result` sob `target/`.
- Timeouts usam SIGTERM seguido de SIGKILL após 10 segundos e fazem a suíte falhar.
- Todos os casos são executados mesmo após uma falha; o resultado final agrega os erros.
