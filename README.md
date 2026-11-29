# NitroFan

Controle das FANs do Acer Nitro AN515-57 no Linux, no estilo do NitroSense.

- Modos Auto, Máximo, Manual e Curva (pontos arrastáveis, uma curva para CPU e outra para GPU)
- Gráficos de temperatura e RPM dos últimos 10 minutos
- Perfis de energia e CoolBoost
- Ícone na bandeja com temperaturas e troca rápida de modo, iniciado no login

## Partes

| Pasta | Conteúdo |
|---|---|
| `daemon/` | `nitrofand`, serviço root que lê os sensores e controla as FANs |
| `gui/` | `nitrofan`, a janela (egui); `nitrofan --tray`, o ícone na bandeja |
| `common/` | Protocolo do socket e lógica das curvas |
| `dist/` | Unit do systemd, atalhos e ícone |

O serviço continua aplicando o modo escolhido com a janela fechada. O socket
`/run/nitrofan/sock` só é acessível a usuários do grupo `wheel`.

## Segurança

- Nos modos Manual e Curva, CPU a 90 °C ou GPU a 85 °C força as FANs no máximo
  até caírem abaixo de 80 °C e 75 °C.
- A velocidade mínima é 20%.
- Se o serviço parar ou falhar ao controlar as FANs, elas voltam para o automático.

## Driver

Depende do módulo [acer-wmi-linuwu](https://github.com/adityaruplaha/acer-wmi-linuwu)
(testado no commit `e7227e0`, versão `7.3.0.1`, kernel 7.3.6, BIOS V1.22), que
substitui o `acer_wmi` do kernel.

```sh
git clone https://github.com/adityaruplaha/acer-wmi-linuwu && cd acer-wmi-linuwu
pkexec sh -c 'cd "$1" && dkms add . && dkms install acer-wmi-linuwu/7.3.0.1 && modprobe -r acer_wmi && modprobe acer_wmi' sh "$PWD"
```

O DKMS recompila o módulo a cada kernel novo. Se uma atualização quebrar a
compilação, o serviço não sobe e o firmware segue controlando as FANs.

Para voltar ao driver original:

```sh
pkexec dkms remove acer-wmi-linuwu/7.3.0.1 --all
```

## Instalar o app

```sh
cargo build --release
pkexec "$PWD/install.sh"              # instala e inicia o serviço
pkexec "$PWD/install.sh" --uninstall  # remove
```

Depois abra **NitroFan** pelo menu ou com `nitrofan`. O ícone da bandeja aparece
no próximo login, ou na hora com `nitrofan --tray &`.

## Desenvolvimento

```sh
cargo test
cargo clippy --all-targets
journalctl -u nitrofand -f
```
