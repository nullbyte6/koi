<div align="center">

<img src="assets/icon.svg" alt="Logo de Koi" width="128">

# Koi

**Un asistente de escritorio para Windows que funciona en tu propio ordenador.**

Rust · Slint · Ollama · GPL v3

[English](README.md) · Español · [Français](README_FR.md) · [日本語](README_JA.md) · [简体中文](README_ZH.md)

</div>

Koi conversa, recuerda, habla, escucha y hace cosas en tu PC, con modelos locales servidos por
[Ollama](https://ollama.com). Sin cuentas ni claves de API.

## Primeros pasos

Descarga `koi.exe` del [último release](https://github.com/nullbyte6/koi/releases/latest) y
ejecútalo en Windows 11. Nada más: en el primer arranque instala Ollama, los modelos que elijas y
la voz, en las carpetas que tú digas. Ocupa muchos gigabytes, y si una descarga se interrumpe,
continúa en el siguiente arranque.

Koi habla en voz alta con CosyVoice en una NVIDIA RTX o una AMD RX 9070 XT, y con Kokoro, mucho
más pequeño y en el procesador, en cualquier otro equipo.

## Qué hace

- **Conversar** con dos modelos locales, uno pequeño para hablar y otro más grande que razona y
  usa herramientas, con respuestas con formato, gráficas, adjuntos, historial y memoria.
- **Trabajar en tu PC:** archivos, PowerShell, git, búsquedas en internet, control multimedia,
  eventos, tareas, recordatorios y rutinas. "¿Por dónde iba?", "¿Qué me está llenando el disco?" o
  "Deshaz eso" funcionan.
- **Organizar tus días** en un calendario con eventos, tareas, recordatorios y rutinas.
- **Memoria de pez:** un ajuste opcional con el que Koi recuerda los demás chats de la misma
  carpeta.
- **Hablar** en el modo en vivo o dictar, e interrumpirlo diciendo "Koi".
- **Hacerlo tuyo:** tu koi, tus comandos, su forma de responder y dónde va cada cosa, en español,
  inglés, francés, japonés o chino simplificado (los tres últimos, con traducción automática).
- **Tenerlo a mano:** una mini ventana, una paleta de comandos y un icono en el área de
  notificaciones.
- **Guardar contraseñas** en Kura, una bóveda integrada en Koi que funciona sin ningún modelo.

## Permisos

Los modelos y la voz se ejecutan en tu equipo. Koi sale a internet para instalar lo que necesita,
para buscar, leer páginas y mostrar fotos y vídeos, y a través de los comandos que le dejes
ejecutar. De serie, pide permiso antes de hacer algo más que leer. Con **Actuar sin preguntar**
actúa por su cuenta, pero sigue preguntando antes de mirar la pantalla, o antes de ejecutar
comandos, abrir cosas y leer páginas web después de haber leído contenido externo. Cada uso de
una herramienta queda registrado.

> [!NOTE]
> Los comandos ya se pueden ejecutar en un entorno aislado: pulsa **Permitir aislado** cuando
> Koi pida permiso y el comando no tendrá red y solo llegará a la carpeta de trabajo. Los que se
> ejecutan de cualquier otra forma no están aislados, y leer archivos de la carpeta de trabajo
> (por defecto, tu carpeta personal) nunca pide permiso. Si esa carpeta es tu carpeta personal o
> un disco entero, un comando aislado no llega a ninguno de tus archivos.

Tus chats, recuerdos y ajustes están en `%USERPROFILE%\.koi`, y la zona de peligro de la barra
lateral los borra.

## Calendario

La sección Inicio de la barra lateral tiene un calendario: el mes, lo que pasa el día elegido, las
tareas atrasadas y las que no tienen fecha. Pulsa **Añadir** para crear un evento, una tarea o un
recordatorio, y pulsa una entrada para editarla o eliminarla.

Los eventos tienen inicio y fin, o duran todo el día, con lugar opcional y un aviso antes de
empezar. Pueden repetirse cada tantos días, semanas, meses o años, hasta una fecha si la indicas, y se puede
saltar una sola repetición. También puedes pedírselo a Koi en el chat, como en «Dentista el martes
a las 5». Todo se queda en tu equipo; no se sincroniza con otros calendarios.

## Kura

El botón del candado del cuadro de texto abre Kura, una bóveda de contraseñas: buscar, añadir,
generar y copiar contraseñas, importar el CSV de un navegador, desbloquear con Windows Hello y
cambiar la contraseña maestra.

Todo lo que guarda está en un solo archivo cifrado, `%USERPROFILE%\.koi\db\vault.kura` (Argon2id
y XChaCha20-Poly1305). Sin la contraseña maestra no se puede recuperar, así que haz copia de ese
archivo. Los modelos no pueden abrirlo: con Kura abierta la ventana no sale en las capturas de
pantalla, y mientras esté abierta o haya una contraseña en el portapapeles no pueden mirar la
pantalla, leer el portapapeles ni ejecutar comandos. La zona de peligro de la barra lateral no
borra la bóveda; lo hacen los ajustes de Kura.

## Atajos de teclado

| Teclas | Acción |
| --- | --- |
| `Ctrl` + `Shift` + `K` | Mini ventana, desde cualquier sitio (se cambia en los ajustes) |
| `Ctrl` + `Alt` + `K` | Preguntar por el texto seleccionado en cualquier aplicación |
| `Ctrl` + `Alt` + `S` | Preguntar por una parte de la pantalla |
| `Ctrl` + `K` | Paleta de comandos |
| `Ctrl` + `N` | Nuevo chat |
| `Ctrl` + `H` | Historial |
| `Ctrl` + `B` | Barra lateral, y luego `1` a `7` para sus secciones |
| `Ctrl` + `1` a `9` | Tus comandos |
| `Ctrl` + `Shift` + `C` | Ocultar o mostrar la conversación |
| `Ctrl` + `+` / `-` / `0` | Ampliar, reducir o restablecer el zoom |
| `F11` | Entrar o salir de pantalla completa |
| `Alt`, mantenido | Mover y redimensionar los widgets |

## Línea de comandos

Ejecútalos desde la carpeta donde está `koi.exe`, o añádela a tu `PATH`:

```powershell
.\koi                                     # Abre Koi trabajando en tu carpeta personal
.\koi .                                   # Lo abre trabajando en la carpeta actual
.\koi --ask "¿Qué dejé pendiente?"        # Envía un mensaje, o uno de tus /comandos
.\koi --new --ask "¿Qué dejé pendiente?"  # Empieza un chat nuevo y envía el mensaje en él
.\koi --live                              # Abre el modo live para hablar
.\koi --background                        # Arranca sin abrir la ventana
.\koi --help                              # Muestra las opciones
.\koi --version                           # Muestra la versión
```

Pon una carpeta antes de las opciones para trabajar en ella, como en `koi . --ask "¿Qué ha cambiado?"`. Si Koi ya está abierto, es él quien recibe la petición; si pide otra carpeta, Koi se reinicia allí salvo que esté ocupado. Los permisos funcionan como siempre.

## Compilar desde el código

Hacen falta [Rust](https://rustup.rs), las Build Tools de C++ de Visual Studio,
[CMake](https://cmake.org/download/) y [LLVM](https://releases.llvm.org). Con
[Python](https://www.python.org/downloads/) 3.10 o posterior, un script instala lo que falte,
compila y ejecuta Koi:

```powershell
python develop.py
```

`python release.py` lo instala en el `PATH`, para que `koi <carpeta>` lo abra en esa carpeta.

## Más

[Contribuir](CONTRIBUTING.md) · [Código de conducta](CODE_OF_CONDUCT.md) ·
[Seguridad](SECURITY.md) · [Cambios](CHANGELOG.md) · [Licencia GPL v3](LICENSE)
