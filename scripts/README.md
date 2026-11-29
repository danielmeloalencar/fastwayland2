# Scripts de verificação

Todos os caminhos são resolvidos a partir da raiz do repositório; os scripts podem ser chamados de qualquer diretório.

## `check.sh`
Verificação obrigatória e não interativa para desenvolvimento e CI. Valida o ROADMAP e a sincronia do STATUS sem regravar documentos, depois executa formatação, clippy, testes Rust, typecheck e testes JS. Não executa testes de hardware nem de conformidade.

Se o STATUS estiver desatualizado, regenere-o explicitamente:

```sh
python3 scripts/status.py
scripts/check.sh
```

## `bootstrap-trixie.sh` e `fw doctor`
`bootstrap-trixie.sh --check` é o modo padrão e não altera o host: valida Debian 13, candidatos APT e as 20 dependências obrigatórias. `--install` é a única operação que instala pacotes, somente após ser explicitamente solicitada, usando root ou `sudo`.

```sh
scripts/bootstrap-trixie.sh --check
cargo run -p fw-cli -- doctor
cargo run -p fw-cli -- doctor --markdown > docs/adr/ADR-000-ambiente.md
```

`fw doctor` verifica ferramentas, pacotes, módulos pkg-config, protocolos e Smithay. Pacotes opcionais e um Smithay ainda não fixado geram avisos; ausência de requisitos gera saída 1. O modo Markdown inclui hardware, sessão, `apt-cache policy` e o inventário dos XMLs, sem instalar nada.

## `hw-test.sh`
Runner para testes de GPU, DRM/KMS, libinput, hotplug e sessão TTY. Os testes ficam em `tests/hardware/*.sh` e são executados em ordem lexical, cada um com timeout e log próprio.

```sh
scripts/hw-test.sh --list
scripts/hw-test.sh
FW_HW_TIMEOUT=20m scripts/hw-test.sh
```

Os binários podem ser substituídos por `FW_COMPOSITOR_BIN`, `FW_TESTCLIENT_BIN` e `FW_SHELL_HOST_BIN`; seus caminhos padrão ficam em `target/debug/`. Os casos M0-05, M0-06 e M0-07 usam os três no backend aninhado: validam, respectivamente, alpha/input, z-order/oclusão/hit-test e 120 transações de geometria com captura quadro a quadro. A M0-07 também faz uma segunda execução sem readback para medir a latência da transação separadamente. `m0-08-control-winit.sh` faz regressão do controle remoto e do socket `0600` sem alegar cobertura DRM.

### Sonda de restauração M0-08 — ensaio completo SUSPENSO

**Execute somente a sonda `--restore-probe`; o ensaio completo continua bloqueado.** Após duas perdas de DRM master antes do watchdog e incidentes de mouse/teclado travados no GNOME, a ordem de shutdown foi corrigida para não suprimir a tentativa de restauração KMS do Smithay. A sonda limita a exposição a uma única sessão, com parada automática por SSH, sem atalho físico e sem a terceira sessão cuja perda de master permanece sem explicação. O launcher e o runner recusam o modo completo; `FW_DRM_TTY_SIMULATION=1` é reservado aos mocks locais, sem hardware.

O launcher compila só os binários necessários, autentica e reutiliza SSH, valida a restauração de VT antes de abrir DRM, aplica timeout e gera um pacote de feedback mesmo em falha. Ele não instala pacotes nem roda fora de uma TTY física. A sonda exige frame do cliente correlacionado ao VBlank, parada confirmada pelo socket SSH, tentativa de restauração KMS sem `Failed to restore previous state`, liberação DRM/libseat e retorno ao VT de origem.

Se ainda não houver SSH no host, prepare-o **antes**, no desktop, e valide o acesso:

```sh
sudo apt install openssh-server
sudo systemctl enable --now ssh
hostname -I
ssh usuario@IP-deste-computador true
```

Depois pressione `Ctrl+Alt+F3`, faça login, entre no repositório e execute:

```sh
scripts/test-m0-08-tty.sh --restore-probe usuario@IP-deste-computador 2
```

O segundo argumento posicional depois de `--restore-probe` é o VT do desktop de origem (padrão `2`). Sem o destino, o launcher pergunta e usa VT2. Antes de abrir DRM, ele solicita a autenticação SSH interativamente (senha e/ou confirmação da chave do host), abre um `ControlMaster` em diretório privado de caminho curto sob `/tmp/opencode` e reutiliza essa conexão nos comandos não interativos; o master e o diretório temporário são removidos na finalização, inclusive em falha. Aparecerá uma única tela verde, encerrada automaticamente por SSH. Não pressione teclas, não use o mouse e não alterne VTs; o watchdog de dez segundos permanece como contingência. Aguarde a mensagem final e o retorno ao desktop.

Ao terminar, envie `target/m0-08-tty/latest.tar.gz`; o log principal também fica em `target/m0-08-tty/latest/console.log`. `restore_probe=ok` valida somente essa sonda e **não desbloqueia M0-08 nem o ensaio completo**. Em falha, não repita nem tente o modo completo: envie o pacote da mesma forma para diagnóstico.

Para automação futura, após o desbloqueio, a interface inferior permanece documentada:

```sh
FW_DRM_TTY_TEST=1 \
FW_DRM_SSH_TARGET=usuario@host \
FW_DRM_RESTORE_VT=2 \
scripts/hw-test.sh
```

O destino SSH precisa alcançar o mesmo host e checkout. O runner valida SSH e faz round-trip de VT antes de abrir DRM, exige um buffer do cliente confirmado no VBlank do mesmo frame ID, mantém watchdog independente e restaura o VT inclusive no timeout. Um SKIP ou a regressão winit não valida DRM/libinput físico.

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
- Retorno `0` significa sucesso; `77` registra **SKIP** por pré-requisito explícito ausente (sem alegar cobertura); qualquer outro código significa falha.
- `FW_SUITE_TEST_NAME` contém o nome do caso e `FW_SUITE_LOG_DIR`, o diretório da execução.
- O runner captura stdout/stderr em `<nome>.log` e o resultado em `<nome>.result` sob `target/`.
- Timeouts usam SIGTERM seguido de SIGKILL após 10 segundos e fazem a suíte falhar.
- Todos os casos são executados mesmo após uma falha; o resultado final agrega os erros.
