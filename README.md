<p align="center">
  <img src="dist/nitrofan.svg" width="128" alt="Ícone do NitroFan">
</p>

<h1 align="center">NitroFan</h1>

Controle das FANs do Acer Nitro AN515-57 no Linux, no estilo do NitroSense.
Veja os [modelos suportados](#modelos-suportados).

> Projeto não oficial, sem vínculo com a Acer. Testado só em um AN515-57 (BIOS
> V1.22). Mexer nas FANs é por sua conta e risco.

- Modos Auto, Máximo, Manual e Curva (pontos arrastáveis, uma curva para CPU e outra para GPU)
- Gráficos de temperatura e RPM dos últimos 10 minutos
- Perfis de energia e CoolBoost
- Ícone na bandeja com temperaturas e troca rápida de modo, que pode iniciar com o sistema
- Temas escuro, claro ou o do sistema
- Ação configurável para a tecla N (NitroSense)

## Partes

| Pasta | Conteúdo |
|---|---|
| `daemon/` | `nitrofand`, serviço root que lê os sensores e controla as FANs |
| `gui/` | `nitrofan`, a janela (egui); `nitrofan --tray`, o ícone na bandeja |
| `common/` | Protocolo do socket e lógica das curvas |
| `dist/` | Unit do systemd, atalhos e ícone |

O serviço continua aplicando o modo escolhido com a janela fechada. O socket
`/run/nitrofan/sock` só é acessível a usuários do grupo `wheel`.

## Tecla N (NitroSense)

Nas configurações, escolha o que ela faz: abrir o NitroFan (padrão), trocar o
modo das FANs, trocar o perfil de energia ou nada. Abrir a janela depende do
ícone da bandeja estar rodando. Se você sair dele pelo menu, abrir o NitroFan o
liga de novo.

Só uma janela fica aberta: abrir outra vez chama a que já existe.

Funciona onde a tecla chega como tecla comum do teclado (scancode `0xf5`),
confirmado no AN515-57. Em modelos onde o próprio driver trata a tecla, ela
segue trocando o perfil de energia e a configuração não tem efeito.

Para isso o serviço, que roda como root, lê o teclado interno. Ele compara cada
evento com o código dessa tecla e descarta o resto, sem guardar nem enviar nada
(veja `daemon/src/key.rs`).

## Segurança

- Nos modos Manual e Curva, CPU a 90 °C ou GPU a 85 °C força as FANs no máximo
  até caírem abaixo de 80 °C e 75 °C.
- A velocidade mínima é 20%.
- Se o serviço parar ou falhar ao controlar as FANs, elas voltam para o automático.

## Modelos suportados

Lista tirada do código do [driver](#driver) no commit fixado: são os modelos em
que ele expõe o controle das FANs (PWM). **Só o AN515-57 foi testado com o
NitroFan**; os demais devem funcionar, mas ninguém confirmou.

| Modelo | Controle das FANs | Perfis de energia | CoolBoost | Testado com o NitroFan |
|---|:-:|:-:|:-:|:-:|
| Nitro AN515-57 | ✅ | ✅ | ✅ | ✅ (BIOS V1.22) |
| Nitro AN515-46 | ✅ | ✅ | ❌ | ❌ |
| Nitro AN515-58 | ✅ | ✅ | ❌ | ❌ |
| Nitro ANV15-51 | ✅ | ✅ | ❌ | ❌ |
| Predator PH16-72 | ✅ | ✅ | ❌ | ❌ |
| Predator PHN16-72 | ✅ | ✅ | ❌ | ❌ |
| Predator PT14-51 | ✅ | ✅ | ❌ | ❌ |

Para ver o nome do seu: `cat /sys/class/dmi/id/product_name`. Outros modelos que
o driver reconhece sem PWM não funcionam com o NitroFan. Se testar um da lista,
abra uma issue contando o resultado.

## Driver

O NitroFan depende do módulo de kernel
[acer-wmi-linuwu](https://github.com/adityaruplaha/acer-wmi-linuwu) (GPL), que
substitui o `acer_wmi` original. Precisa de kernel 6.14 ou mais novo.

```sh
./install-driver.sh --check      # só mostra a situação, sem mudar nada
./install-driver.sh              # instala
./install-driver.sh --uninstall  # volta ao driver original
```

O script confere o modelo, instala as dependências que faltarem (pacman, apt ou
dnf), baixa o commit `e7227e0` (versão `7.3.0.1`, testada no kernel 7.3.6) e
instala via DKMS, que recompila o módulo a cada kernel novo. Foi usado apenas em
Arch Linux. Se uma atualização quebrar a compilação, o serviço não sobe e o
firmware segue controlando as FANs.

## Instalar pelo AppImage

Baixe o AppImage da
[página de releases](https://github.com/AdrianoBarbosa/nitrofan/releases) e:

```sh
chmod +x NitroFan-*-x86_64.AppImage
./NitroFan-*-x86_64.AppImage --install-driver  # módulo de kernel
./NitroFan-*-x86_64.AppImage --install    # serviço, app, menu e bandeja
./NitroFan-*-x86_64.AppImage --uninstall  # remove
```

Precisa de systemd, polkit (`pkexec`), um usuário no grupo `wheel` e glibc 2.35
ou mais nova. O driver é um módulo de kernel e não vai dentro do AppImage.

## Instalar pelo código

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
packaging/build-appimage.sh   # gera o AppImage (usa Docker)
journalctl -u nitrofand -f
```

## Licença

[MIT](LICENSE). O driver é um projeto separado, sob GPL, e não é distribuído aqui.
