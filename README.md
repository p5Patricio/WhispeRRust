<p align="center">
  <img src="desktop/src/assets/logo.svg" alt="WhispeRRust" width="120">
</p>

# WhispeRRust

Dictado por voz 100% local para Windows, escrito en Rust. Mantenés una tecla, hablás, soltás, y el texto aparece donde está tu cursor. Whisper corre en tu propio equipo, con GPU NVIDIA o solo con el procesador: tu voz nunca sale de ahí.

![Rust](https://img.shields.io/badge/rust-stable-orange)
![Tauri](https://img.shields.io/badge/tauri-2-blue)
![Platform](https://img.shields.io/badge/platform-Windows%2010%20%7C%2011-lightgrey)
![License](https://img.shields.io/badge/license-MIT-green)
![GitHub release](https://img.shields.io/github/v/release/p5Patricio/WhisperKey)

---

## Qué hace

- **Dictado en cualquier app.** Editores, navegadores, chats, documentos, terminales y juegos con chat. El texto se pega con el portapapeles y `Ctrl+V`, y tu portapapeles anterior se restaura.
- **Una transcripción por dictado.** Todo lo que dijiste se transcribe al soltar la tecla y se pega una sola vez. Las pausas para pensar no cortan el texto. Los dictados de más de 25 s se parten en una pausa real y se unen al final.
- **Bilingüe.** Español, inglés y Spanglish técnico, con detección automática de idioma y un prompt inicial opcional para nombres y términos.
- **Toques en falso descartados.** Un toque corto o sin voz no llama al modelo y no pega nada.
- **Modo Juego.** Un interruptor libera toda la VRAM deteniendo el proceso del modelo. Al apagarlo, el modelo se vuelve a cargar.
- **Indicador flotante** (Listening, Recording, Transcribing, Cancelled, Error) que nunca roba el foco.
- **Historial** con búsqueda, agrupado por día y con copia en un clic.
- **Bandeja del sistema**, inicio con Windows y sonidos de aviso, todo opcional.

## Instalación

**Requisitos:** Windows 10 u 11 de 64 bits y un procesador con AVX2 (casi todos desde 2015). Con una GPU NVIDIA (GTX 900 o posterior) transcribe con CUDA; sin ella usa el procesador, más lento.

1. Descargá `WhispeRRust_<versión>_x64-setup.exe` desde el [último release](https://github.com/p5Patricio/WhisperKey/releases/latest). Pesa unos 1 GB porque incluye el modelo `small` de Whisper y las librerías de CUDA.
2. Ejecutalo. No pide permisos de administrador. El instalador todavía no está firmado: si aparece SmartScreen, elegí **Más información** y **Ejecutar de todas formas**.
3. Al abrirse carga el modelo incluido, sin descargar nada, y un recorrido corto te deja probar el micrófono y tu primer dictado.

¿Venís de la versión Python? WhispeRRust importa una sola vez tu `%APPDATA%\WhisperKey\config.toml` y reutiliza los modelos que ya descargaste. Desinstalá la versión Python para que las dos apps no compitan por las mismas teclas.

## Uso

| Acción | Tecla por defecto | Qué hace |
|---|---|---|
| Push-to-talk | Mantener **F9** | Graba mientras la mantenés y transcribe al soltar |
| Manos libres | **F10** | Empieza a grabar; otra pulsación transcribe |
| Cancelar | **Esc** | Descarta el dictado en curso (solo mientras graba) |

Todas las teclas se cambian en **Hotkeys**. La configuración vive en la barra lateral de la app (Model, Audio, Hotkeys, Overlay, System) y se guarda en `%APPDATA%\WhispeRRust\config.toml`.

### Modelos

El instalador incluye `small`, y `auto` lo usa mientras no tengas descargado el recomendado para tu GPU. La recomendación depende de la VRAM: menos de 4 GB `tiny`, de 4 a 6 `base`, de 6 a 10 `small`, de 10 a 16 `medium` y 16 o más `large-v3`. También podés elegir `large-v1`, `large-v2` o `large-v3-turbo`. Los demás modelos se descargan de Hugging Face a `~/.whisperkey/models` cuando los elegís.

En **Model > Compute device**, `Auto` usa CUDA y pasa al procesador si no hay GPU NVIDIA o si CUDA falla. `CUDA` y `CPU` fuerzan uno de los dos.

## Arquitectura

```
desktop/
├── src/                 UI en React + TypeScript (ventana principal y overlay)
├── src-tauri/           App Tauri 2: estado, hotkeys, grabación, inyección, bandeja, config, historial
└── crates/
    ├── wk-protocol/     Mensajes NDJSON entre la app y el proceso de inferencia
    ├── wk-audio/        Captura con cpal, VAD por RMS y segmentación del dictado
    └── wk-inference/    Sidecar con whisper-rs que transcribe (variantes CUDA y CPU)
```

- **Sidecar residente.** El modelo vive en un proceso aparte (`wk-inference`) que habla NDJSON por stdin/stdout. Está dentro de un Win32 Job Object, así que si la app se cierra o crashea, Windows lo mata y libera la VRAM.
- **Audio.** `cpal` captura, se resamplea a 16 kHz y se acumula todo el dictado. Solo los dictados largos se parten, en el punto más silencioso de los últimos segundos.
- **Inyección.** `arboard` + `SendInput` (`Ctrl+V`), restaurando el portapapeles anterior.

## Compilar desde el código

Requisitos: Rust estable (toolchain MSVC), CUDA 12.x (`CUDA_PATH` apuntando a la instalación), Node.js y pnpm.

```powershell
git clone https://github.com/p5Patricio/WhisperKey.git
cd WhisperKey\desktop
pnpm install
pnpm tauri build
```

El instalador queda en `desktop\target\release\bundle\nsis\`. `pnpm tauri build` compila los dos sidecars (CUDA y solo CPU), copia las DLL de CUDA y agrega el modelo `small` verificando su SHA-256 (`pnpm stage:sidecar`).

Tests:

```powershell
cd desktop
cargo test --workspace
pnpm build
```

## Versiones anteriores (Python)

WhispeRRust reemplaza a WhisperKey, la versión original en Python. Las versiones Python siguen disponibles como opciones secundarias:

| Versión | Motor | Código |
|---|---|---|
| WhisperKey v2 (Python + binarios C++ de whisper.cpp, CPU o GPU) | whisper.cpp | rama [`v2-python-whispercpp`](https://github.com/p5Patricio/WhisperKey/tree/v2-python-whispercpp), instaladores en los [releases v1.x](https://github.com/p5Patricio/WhisperKey/releases) |
| WhisperKey v1 (Python + faster-whisper) | faster-whisper | rama [`v1-python-fasterwhisper`](https://github.com/p5Patricio/WhisperKey/tree/v1-python-fasterwhisper) |

## Licencia

[MIT](LICENSE). Los componentes de terceros que incluye el instalador están en [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt).
