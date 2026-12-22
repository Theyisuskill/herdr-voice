# Herdr Voice UI recipe

The 350 px status control and 520 × 650 popup share a JavaScript GPUI mod. The four pages cover dictation, history, dictionaries and settings. Only the open history view requests original and formatted texts. The visible recording view polls the level and rolling preview. Herdr checks skip live commands.

The Rust client calls the user service over a private Unix socket. The daemon owns a single recording state machine, temporary text history and cancellation. The native engine streams audio in memory, runs a disposable local decoder for previews and uses Silero speech segments to choose final window boundaries. The Voxtype backend uses file output with auto-submit disabled.

The framed herdr-core connection rechecks the original target before sending one bracketed paste. Recovery is written at the delivery boundary. Settings, installation and upgrades use an exclusive lock. The installer embeds the JavaScript mod, snapshots managed files, checks the live app and restores on failure.
