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
- Tecla N (NitroSense) abre o app, sem nada rodando na bandeja, ou faz outra ação
- Serviço e driver instalados, trocados e removidos pela própria interface
- Temas escuro, claro ou o do sistema

## Usar

Baixe o AppImage da
[página de releases](https://github.com/AdrianoBarbosa/nitrofan/releases) e abra:

```sh
chmod +x NitroFan-*-x86_64.AppImage
./NitroFan-*-x86_64.AppImage
```

O AppImage é o próprio app, não precisa instalar. Na primeira vez, clique em
**Configurar serviço e driver** (ou engrenagem, **Avançado**):

1. Em **Driver**, escolha um [driver](#driver), se ainda não tiver.
2. Em **Serviço**, clique em **Instalar serviço**.

Só o serviço e o driver vão para o sistema, com a senha de administrador. Na sua
conta ficam o atalho no menu e duas units do systemd para a tecla N. O app guarda
o caminho do AppImage: se mover o arquivo, abra-o uma vez no lugar novo.

Para atualizar, abra o AppImage novo e clique em **Reinstalar serviço**. Vindo da
0.1.x, isso também remove o app antigo de `/usr/local/bin` e o ícone da bandeja.

Pelo terminal: `--install`, `--uninstall` e
`--install-driver [--driver linuwu|sense] [--check|--uninstall]`.

Precisa de systemd, polkit (`pkexec`), um usuário no grupo `wheel` e glibc 2.35
ou mais nova. O driver é um módulo de kernel e não vai dentro do AppImage.

## Partes

| Pasta | Conteúdo |
|---|---|
| `daemon/` | `nitrofand`, serviço root que lê os sensores e controla as FANs |
| `gui/` | `nitrofan`, a janela (egui) |
| `common/` | Protocolo do socket e lógica das curvas |
| `dist/` | Unit do serviço e ícone |

O serviço continua aplicando o modo escolhido com a janela fechada. O socket
`/run/nitrofan/sock` só é acessível a usuários do grupo `wheel`.

## Tecla N (NitroSense)

Nas configurações, escolha o que ela faz: abrir o NitroFan (padrão), trocar o
modo das FANs, trocar o perfil de energia ou nada. Para abrir o app, o serviço
grava em `/run/nitrofan/key`, e uma unit `nitrofan-key.path` do seu usuário
percebe e abre a janela. Nada do NitroFan fica rodando na sua sessão.

Funciona onde a tecla chega como tecla comum do teclado (scancode `0xf5`),
confirmado no AN515-57 com o acer-wmi-linuwu. Em modelos onde o próprio driver
trata a tecla, ela segue trocando o perfil de energia e a configuração não tem
efeito.

Para isso o serviço, que roda como root, lê o teclado interno. Ele compara cada
evento com o código dessa tecla e descarta o resto, sem guardar nem enviar nada
(veja `daemon/src/key.rs`).

## Segurança

- Nos modos Manual e Curva, CPU a 90 °C ou GPU a 85 °C força as FANs no máximo
  até caírem abaixo de 80 °C e 75 °C.
- A velocidade mínima é 20%.
- Se o serviço parar ou falhar ao controlar as FANs, elas voltam para o automático.

## Driver

O NitroFan precisa de um destes módulos de kernel (GPL) e de kernel 6.14 ou mais
novo:

| | [acer-wmi-linuwu](https://github.com/adityaruplaha/acer-wmi-linuwu) (padrão) | [Linuwu-Sense](https://github.com/0x7375646F/Linuwu-Sense) |
|---|---|---|
| Commit fixado | `e7227e0` (`7.3.0.1`) | `4483b6c` |
| CoolBoost no AN515-57 | ✅ | ❌ |
| Como convive com o `acer_wmi` | substitui | coloca em blacklist |
| Situação aqui | testado no AN515-57 | compila no kernel 7.3.6, **não testado no hardware** |

Troque pela tela **Avançado** ou pelo script:

```sh
./install-driver.sh --check                # só mostra a situação
./install-driver.sh                        # acer-wmi-linuwu
./install-driver.sh --driver sense         # Linuwu-Sense
./install-driver.sh --uninstall            # volta ao driver original
```

O script instala as dependências que faltarem (pacman, apt ou dnf), compila via
DKMS, que recompila a cada kernel novo, e só remove o driver atual depois de o
novo compilar. Foi usado apenas em Arch Linux.

## Modelos suportados

Com o acer-wmi-linuwu, no commit fixado, estes são os modelos em que o driver
expõe o controle das FANs. **Só o AN515-57 foi testado com o NitroFan**. O
Linuwu-Sense reconhece outros modelos; o script confere se o seu aparece no código
dele.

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

## Compilar pelo código

```sh
cargo build --release
./target/release/nitrofan   # instale o serviço pela tela Avançado
cargo test
cargo clippy --all-targets
packaging/build-appimage.sh # gera o AppImage (usa Docker)
journalctl -u nitrofand -f
```

## Licença

[MIT](LICENSE). Os drivers são projetos separados, sob GPL, e não são distribuídos aqui.
