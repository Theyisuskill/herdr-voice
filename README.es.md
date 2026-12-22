# Herdr Voice 3.0

[English](README.md) · Español

Dictado local para Herdr App en Linux. Pulsa **Dictar**, espera a que aparezca el contador, habla y pulsa **Detener**. El texto se pega para revisarlo sin enviar Enter. El botón **×** cancela antes de que empiece la entrega.

## Configurar desde ⋯

| Pestaña | Qué puedes hacer |
|---|---|
| Dictado | Selecciona Natural, Código, Prompt o Documentos. Durante la grabación nativa muestra el nivel y la transcripción provisional de los últimos segundos. |
| Historial | Compara el original con el resultado, copia, vuelve a aplicar ajustes, reintenta el pegado o borra un dictado. Para enseñar una corrección, escribe el error y su reemplazo, prueba la regla sobre el original y confirma el guardado. |
| Diccionarios | Edita términos comunes o de Odoo, Venezuela, Infraestructura y Clientes. Elige un perfil predeterminado o pulsa **Vincular al espacio** antes de guardar para asignarlo solo al espacio activo. |
| Ajustes | Selecciona motor, idioma e historial. Con Rust puedes elegir modelo, aceleración Vulkan y vista previa. El nombre de modelo de Ollama se deja vacío para desactivar IA. |

Pulsa **Guardar ajustes** después de modificar opciones. Los cambios de vocabulario común e idioma reinician Voxtype cuando está libre. El resto se aplica en el controlador.

### Formato por voz

En Natural y Código, activa **Saltos por voz** para usar «dictado nueva línea» y «dictado nuevo párrafo». El prefijo permite hablar de «una nueva línea de producción» literalmente. También se admiten «dictation new line» y «dictation new paragraph».

En Documentos y Prompt se activan los saltos, «dictado título», «dictado viñeta», «dictado coma», «dictado punto» y «dictado dos puntos». Prompt añade «dictado objetivo», «dictado contexto» y «dictado requisitos». Por ejemplo, «dictado objetivo revisar Odoo dictado requisitos validar IVA dictado viñeta ejecutar pruebas» crea dos secciones y una lista.

En Código se desactiva la capitalización automática. Se mantienen las reglas explícitas. El controlador protege bloques entre acentos graves, URL, rutas y comandos comunes como `python -m pip` o `systemctl restart odoo`. Revisa los comandos antes de ejecutarlos. Se aplica una pasada, con prioridad a la frase más larga y luego a las reglas explícitas.

## Audio y privacidad

- El motor Rust captura mediante CPAL. Usa 16 kHz mono, Silero VAD, Whisper.cpp local y cinco minutos de audio efectivo. **Ⅱ** libera el micrófono al pausar y **▶** continúa. El aviso llega cuando quedan 30 segundos.
- La vista previa usa Small a partir de los cinco segundos, con ventanas de hasta doce segundos. Puede tardar en aparecer. Al detener se descartan los parciales y se procesa la grabación completa con el modelo elegido. Si falla el proceso Vulkan, se reintenta en CPU.
- Voxtype es la alternativa seleccionable y el valor inicial en instalaciones nuevas. Usa su propio servicio y modelo. La pausa, el medidor, la vista previa y el contexto acústico por espacio requieren Rust. La capitalización y las reglas funcionan con ambos.
- Solo se pega en el espacio, pestaña, panel y terminal local originales con pegado entre corchetes. Si el destino cambia o falla, revisa el portapapeles y el historial. Nunca se usa `hc send`.
- El directorio privado `$XDG_RUNTIME_DIR/herdr-voice` conserva hasta diez originales y resultados. Al elegir **Solo último** se eliminan los anteriores. Borrar no limpia el portapapeles externo. El plugin no guarda archivos de audio. Las reglas confirmadas sí son persistentes.
- La IA es opcional. Requiere curl, Ollama en 127.0.0.1:11434 y un modelo de texto instalado localmente. Solo **Sugerir con IA local** envía el resultado seleccionado a Ollama. Puedes copiar la propuesta o descartarla. No se descargan modelos de IA ni se sustituyen los originales.

## Compilar, instalar y revertir

Se requiere Herdr App abierto con bloque status, hc, systemd de usuario, wl-copy, notify-send y Voxtype configurado y libre. Se probó Voxtype 1.1.1. Ubica ggml-large-v3-turbo.bin, ggml-small.bin y ggml-silero-vad.bin en `~/.local/share/voxtype/models/`. En equipos sin Small desactiva la vista previa.

Para compilar usa Rust estable con Cargo, GCC y G++, CMake, make, pkg-config, libclang y cabeceras ALSA. Para Vulkan añade cabeceras y biblioteca de desarrollo Vulkan y glslc. El instalador incluye el mod en el binario. Recompila también después de cambiar JavaScript.

```sh
cargo build --locked --release --features vulkan
# Primera instalación
target/release/dictado-control install
# En una instalación administrada v2 o v3, usa en su lugar
target/release/dictado-control upgrade
dictado-control check
dictado-control diagnose
dictado-control status
```

Omite `--features vulkan` para CPU. Con `--no-default-features` se compila solo el controlador para Voxtype. Antes de cambiar a esta variante selecciona Voxtype. El instalador conserva las preferencias, crea respaldos en `~/.config/herdr-voice/backups/` y rechaza conflictos de archivos administrados. Para migrar una versión anterior a v2 se necesita primero su manifiesto de instalación v2.

```sh
# Volver a la versión anterior. Tras una primera instalación equivale a desinstalar.
dictado-control rollback
# O retirar el plugin y conservar modelos, preferencias y respaldos.
dictado-control uninstall
```

El servicio es `herdr-voice.service`. El controlador, la entrega y el instalador funcionan en Rust. Los scripts Python de v2 quedan como referencia de compatibilidad y pruebas.

## Validación

```sh
cargo test --locked --release --features vulkan
python3 -m unittest discover -s tests -v
herdr-app check mods/dictado
```

La prueba Rust aislada de herdr-core se ejecuta por separado con HC_SESSION exclusivo cuyo nombre empiece por hvtest y HV_TEST_TERMINAL apuntando a un receptor desechable. Las pruebas Python de integración requieren el binario release y simulan servicios. No publiques historial, vocabulario privado ni grabaciones.

Para repetir la captura con voz sintética ejecuta `python3 tests/virtual_voice.py` en Linux con espeak-ng, FFmpeg, los tres modelos y el binario release. La prueba usa un dispositivo ALSA privado, un portapapeles simulado y un directorio de usuario temporal.
