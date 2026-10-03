"""
WhisperKey — Voice-to-Text local para Windows.

Paquete principal que contiene todos los módulos del sistema:
- state: AppState dataclass con threading locks
- sounds: feedback auditivo via winsound
- injection: inyección de texto via pyperclip + pynput
- audio: captura de audio via sounddevice
- engine: servidor residente whisper.cpp (whisper-server)
- transcription: transcripción via el motor whisper.cpp
- hotkeys: listener de teclado via pynput
- tray: icono de bandeja via pystray
- overlay: overlay visual de grabación
"""
