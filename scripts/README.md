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

### Launcher guiado M0-08

O caso `m0-08-drm-tty.sh` é destrutivo e retorna **SKIP** sem opt-in. O launcher `test-m0-08-tty.sh` é a forma recomendada: compila só os binários necessários, orienta o ensaio, aplica timeout e gera um pacote de feedback mesmo em falha. Ele não instala pacotes nem roda fora de uma TTY física.

Se ainda não houver SSH no host, prepare-o **antes**, no desktop, e valide o acesso:

```sh
sudo apt install openssh-server
sudo systemctl enable --now ssh
hostname -I
ssh usuario@IP-deste-computador true
```

Depois pressione `Ctrl+Alt+F3`, faça login, entre no repositório e execute:

```sh
scripts/test-m0-08-tty.sh usuario@IP-deste-computador 2
```

O segundo argumento é o VT do desktop de origem (padrão `2`). Sem argumentos, o launcher pergunta o destino SSH e usa VT2. Antes de abrir DRM, ele solicita a autenticação SSH interativamente (senha e/ou confirmação da chave do host), abre um `ControlMaster` em diretório privado de caminho curto sob `/tmp/opencode` e reutiliza essa conexão nos comandos não interativos; o master e o diretório temporário são removidos na finalização, inclusive em falha. Na primeira sessão, ao ver a tela verde, aguarde dois segundos e pressione fisicamente `Ctrl+Alt+Shift+Esc` (a instrução também aparece antes de o KMS tomar a tela); a segunda sai por SSH; na terceira, aguarde até dez segundos pelo watchdog sem pressionar nada nem trocar de VT. Entre as sessões, o VT de origem reaparece por três segundos antes da próxima abertura DRM: não interaja com ele nesse intervalo. Cada troca de VT aguarda `fgconsole` confirmar o destino por até dez segundos. Não alterne VTs manualmente.

Ao terminar, envie `target/m0-08-tty/latest.tar.gz`; o log principal também fica em `target/m0-08-tty/latest/console.log`. Um sucesso completo fornece a evidência necessária para revisar e desbloquear M0-08; uma falha deve ser enviada da mesma forma.

Para automação, a interface inferior continua disponível:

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
