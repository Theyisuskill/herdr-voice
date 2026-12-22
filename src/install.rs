use super::*;
use sha2::{Digest, Sha256};
const SERVICE: &str = "herdr-voice.service";
fn manifest() -> PathBuf {
    own().join("installation.json")
}
fn unit() -> PathBuf {
    config().join("systemd/user").join(SERVICE)
}
fn digest(path: &Path) -> Result<String> {
    Ok(Sha256::digest(fs::read(path)?)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}
fn capture(paths: &[PathBuf]) -> Result<PathBuf> {
    let dir = own().join("backups").join(format!("rust-{}", uid()?));
    fs::DirBuilder::new()
        .mode(0o700)
        .recursive(true)
        .create(&dir)?;
    let mut list = vec![];
    for (i, path) in paths.iter().enumerate() {
        ensure!(
            !path.is_symlink(),
            "Enlace no administrado: {}",
            path.display()
        );
        let mode = if path.exists() {
            atomic(&dir.join(i.to_string()), &fs::read(path)?, 0o600)?;
            Some(path.metadata()?.mode() & 0o777)
        } else {
            None
        };
        list.push(json!({"path":path,"mode":mode}));
    }
    save(&dir.join("index.json"), &json!(list))?;
    Ok(dir)
}
fn restore(dir: &Path) -> Result<()> {
    let list = load(&dir.join("index.json"), Value::Null)?;
    for (i, row) in list
        .as_array()
        .context("Respaldo inválido")?
        .iter()
        .enumerate()
    {
        let path = Path::new(s(&row["path"]));
        if let Some(mode) = row["mode"].as_u64() {
            atomic(path, &fs::read(dir.join(i.to_string()))?, mode as u32)?
        } else if path.exists() {
            fs::remove_file(path)?
        }
    }
    Ok(())
}
// default.target starts before the graphical session exports PATH and
// WAYLAND_DISPLAY, so the daemon belongs to graphical-session.target.
pub fn service_unit(bin: &Path) -> String {
    format!(
        "[Unit]\nDescription=Herdr Voice\nPartOf=graphical-session.target\nAfter=graphical-session.target\n[Service]\nEnvironment=\"PATH=%h/.local/bin:/usr/local/bin:/usr/bin\"\nExecStart=\"{}\" daemon\nRestart=on-failure\nUMask=0077\nLimitCORE=0\n[Install]\nWantedBy=graphical-session.target\n",
        bin.display()
    )
}
async fn system(args: &[&str]) -> Result<()> {
    let mut c = vec!["--user"];
    c.extend(args);
    run("systemctl", &c).await?;
    Ok(())
}
async fn restart() -> Result<()> {
    system(&["restart", "voxtype"]).await?;
    for _ in 0..60 {
        if run("voxtype", &["status"]).await.as_deref().ok() == Some("idle") {
            return Ok(());
        }
        sleep(Duration::from_millis(250)).await
    }
    bail!("Voxtype no respondió")
}
pub async fn update_vox(p: &Value) -> Result<()> {
    let cfg = config().join("voxtype/config.toml");
    let prefs = own().join("preferences.json");
    let mut m = load(&manifest(), Value::Null)?;
    ensure!(m.is_object(), "Sin instalación");
    ensure!(
        run("voxtype", &["status"]).await? == "idle",
        "Voxtype ocupado"
    );
    let before = capture(&[cfg.clone(), manifest(), prefs.clone()])?;
    let result: Result<()> = async {
        let current: toml::Value = toml::from_str(&fs::read_to_string(cfg)?)?;
        for key in ["initial_prompt", "language"] {
            let full = format!("whisper.{key}");
            let existing = current
                .get("whisper")
                .and_then(|w| w.get(key))
                .and_then(|v| v.as_str());
            if existing != m["applied"][&full]["value"].as_str() {
                m["original"][&full] = json!({"present":existing.is_some(),"value":existing});
            }
            let value = if key == "language" {
                s(&p["speech_language"]).to_owned()
            } else {
                let base = s(&m["original"][&full]["value"]);
                let words = p["glossary"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(s)
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("{base} {words}").trim().to_owned()
            };
            if existing != Some(&value) {
                run("voxtype", &["config", "set", &full, &value]).await?;
            }
            m["applied"][&full] = json!({"present":true,"value":value});
        }
        save(&manifest(), &m)?;
        save(&prefs, p)?;
        restart().await
    }
    .await;
    if result.is_err() {
        restore(&before)?;
        restart().await?
    }
    result
}
async fn start_v3() -> Result<()> {
    system(&["daemon-reload"]).await?;
    system(&["enable", "--now", SERVICE]).await?;
    for _ in 0..40 {
        if let Ok(v) = client(&["status".into()]).await
            && v["version"] == 3
        {
            return Ok(());
        }
        sleep(Duration::from_millis(100)).await;
    }
    bail!("Servicio sin respuesta")
}
async fn reload_ui(path: &Path) -> Result<()> {
    run("herdr-app", &["check", path.to_str().context("Ruta")?]).await?;
    let status: Value = serde_json::from_str(&run("herdr-app", &["status"]).await?)?;
    if status["layout"] == "dictado" {
        run(
            "herdr-app",
            &["do", "layout.switch", r#"{"name":"dictado"}"#],
        )
        .await?;
    }
    let live: Value = serde_json::from_str(&run("herdr-app", &["status"]).await?)?;
    ensure!(
        live["errors"].as_array().is_none_or(Vec::is_empty),
        "Error de Herdr"
    );
    Ok(())
}
fn attach(node: &mut Value) -> bool {
    if let Some(children) = node["children"].as_array_mut() {
        for child in children {
            if child["id"] == "status" {
                let mut status = child.take();
                status.as_object_mut().unwrap().remove("size");
                *child = json!({"id":"dictado-status-row","type":"row","size":{"px":30},"resizable":false,"children":[{"id":"dictado-control","type":"block","size":{"px":350},"content":{"mod":"dictado"}},status]});
                return true;
            }
            if attach(child) {
                return true;
            }
        }
    }
    false
}
fn record(cfg: &toml::Value, key: &str) -> Value {
    let mut cur = cfg;
    for part in key.split('.') {
        let Some(v) = cur.get(part) else {
            return json!({"present":false});
        };
        cur = v;
    }
    json!({"present":true,"value":cur})
}
async fn set(key: &str, rec: &Value) -> Result<()> {
    if rec["present"] == true {
        let val = &rec["value"];
        let value = val
            .as_str()
            .map(String::from)
            .unwrap_or_else(|| val.to_string());
        run("voxtype", &["config", "set", key, &value]).await?;
    } else {
        run("voxtype", &["config", "unset", key]).await?;
    }
    Ok(())
}
async fn switch(name: &Value) -> Result<()> {
    run(
        "herdr-app",
        &["do", "layout.switch", &json!({"name":name}).to_string()],
    )
    .await?;
    Ok(())
}
fn voice_cfg() -> PathBuf {
    config().join("voxtype/config.toml")
}
fn fresh_paths(app: &Path) -> [PathBuf; 3] {
    [
        app.join("layouts/dictado.json"),
        app.join("mods/dictado/mod.json"),
        config().join("systemd/user/voxtype.service.d/herdr-voice.conf"),
    ]
}
async fn setup(m: &mut Value) -> Result<()> {
    let app = PathBuf::from(s(&m["app_home"]));
    let paths = fresh_paths(&app);
    let mut layout = load(
        &app.join("layouts")
            .join(format!("{}.json", s(&m["previous_layout"]))),
        Value::Null,
    )?;
    ensure!(attach(&mut layout), "Falta bloque status");
    layout["cloned_from"] = json!({"name":m["previous_layout"],"version":"herdr-voice-v3"});
    let cfg = toml::from_str(&fs::read_to_string(voice_cfg())?)?;
    let preferences = own().join("preferences.json");
    let p = format::defaults(load(&preferences, json!({}))?);
    format::validate(&p)?;
    let base = record(&cfg, "whisper.initial_prompt");
    let prompt = format!(
        "{} {}",
        s(&base["value"]),
        p["glossary"]
            .as_array()
            .unwrap()
            .iter()
            .map(s)
            .collect::<Vec<_>>()
            .join(", ")
    );
    let changes = json!({"audio.max_duration_secs":300,"output.mode":"file","output.file_mode":"overwrite","output.post_output_command":null,"output.auto_submit":false,"text.smart_auto_submit":false,"output.post_process.command":null,"output.notification.on_transcription":false,"whisper.streaming":false,"streaming.type_partials":false,"whisper.language":p["speech_language"],"vad.enabled":true,"vad.backend":"whisper","whisper.initial_prompt":prompt.trim()});
    for (key, val) in changes.as_object().unwrap() {
        let old = record(&cfg, key);
        let desired = if val.is_null() {
            json!({"present":false})
        } else {
            json!({"present":true,"value":val})
        };
        if old != desired {
            set(key, &desired).await?;
        }
        m["original"][key] = old;
        m["applied"][key] = desired;
    }
    save(&preferences, &p)?;
    save(&paths[0], &layout)?;
    atomic(&paths[1], include_bytes!("../mods/dictado/mod.json"), 0o600)?;
    atomic(
        &paths[2],
        b"[Service]\nEnvironment=\"RUST_LOG=warn\"\n",
        0o600,
    )?;
    for f in paths {
        m["files"][f.to_str().unwrap()] = json!(digest(&f)?);
    }
    system(&["daemon-reload"]).await?;
    restart().await
}
async fn remove(m: &Value, active: &Value) -> Result<()> {
    let cfg = toml::from_str(&fs::read_to_string(voice_cfg())?)?;
    for (k, applied) in m["applied"].as_object().context("Manifiesto inválido")? {
        if record(&cfg, k) == *applied {
            set(k, &m["original"][k]).await?;
        }
    }
    if active == "dictado" {
        switch(&m["previous_layout"]).await?
    }
    for (name, hash) in m["files"].as_object().context("Archivos")? {
        let path = Path::new(name);
        if path.is_file() && !path.is_symlink() && digest(path)? == *hash {
            fs::remove_file(path)?;
        }
    }
    fs::remove_file(manifest())?;
    system(&["daemon-reload"]).await?;
    restart().await
}
pub async fn manage(action: &str) -> Result<()> {
    let dir = runtime()?;
    let lock = fs::File::create(dir.join("control.lock"))?;
    lock.try_lock()?;
    let status = load(&dir.join("state.json"), json!({}))?;
    ensure!(
        matches!(s(&status["phase"]), "" | "idle" | "error")
            && run("voxtype", &["status"]).await? == "idle",
        "Dictado en curso"
    );
    let current: Value = serde_json::from_str(&run("herdr-app", &["status"]).await?)?;
    let active = &current["layout"];
    let fresh = !manifest().exists();
    ensure!(
        !fresh || action == "install",
        "Falta la instalación. Usa install"
    );
    let root = env::var_os("HERDR_APP_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| config().join("herdr-app"));
    let mut m = load(
        &manifest(),
        json!({"app_home":root,"previous_layout":active,"applied":{},"original":{},"files":{}}),
    )?;
    let was_v3 = m["version"] == 3;
    let app = PathBuf::from(s(&m["app_home"]));
    ensure!(app.is_absolute() && !s(active).is_empty(), "Revisa Herdr");
    let ui = app.join("mods/dictado");
    let bin = home().join(".local/bin");
    let files = [
        bin.join("dictado-control"),
        bin.join("dictado-alternar"),
        bin.join("dictado-herdr-pegar"),
        ui.join("main.js"),
        unit(),
    ];
    let rollback = action == "rollback";
    let uninstall = action == "uninstall"
        || (rollback && m["fresh_backup"] == m["backup"] && !m["backup"].is_null());
    ensure!(!rollback || was_v3, "Sin versión Rust");
    ensure!(
        !uninstall || m["legacy_baseline"] != true || m["legacy_restore_known"] == true,
        "Falta respaldo original"
    );
    if fresh {
        ensure!(
            active != "dictado" && !ui.exists() && fresh_paths(&app).iter().all(|f| !f.exists()),
            "Conflicto con instalación anterior"
        );
        run("voxtype", &["setup", "vad"]).await?;
    }
    for file in &files {
        if file.exists() && !uninstall {
            ensure!(
                m["files"][file.to_str().unwrap()] == digest(file)?,
                "Archivo externo: {}",
                file.display()
            );
        }
    }
    if action == "check" {
        if was_v3 {
            ensure!(
                client(&["status".into()]).await?["version"] == 3,
                "Servicio no disponible"
            );
            // Runs inside the daemon, so it covers the environment it really has.
            let live = client(&["diagnose".into()]).await?;
            ensure!(live["ok"] == true, "Servicio: {}", s(&live["error"]));
        }
        run("herdr-app", &["check", ui.to_str().unwrap()]).await?;
        println!("Archivos validados, versión {}", m["version"]);
        return Ok(());
    }
    let mut paths = files.to_vec();
    paths.push(manifest());
    if fresh {
        paths.extend(fresh_paths(&app));
        paths.push(own().join("preferences.json"))
    }
    if fresh || uninstall {
        paths.push(voice_cfg());
    }
    if uninstall {
        for name in m["files"].as_object().context("Manifiesto")?.keys() {
            let path = PathBuf::from(name);
            if !paths.contains(&path) && !path.is_symlink() {
                paths.push(path)
            }
        }
    }
    let backup = capture(&paths)?;
    println!("Respaldo {}", backup.display());
    if was_v3 {
        system(&["stop", SERVICE]).await?;
    }
    let result: Result<()> = async {
        if fresh {
            setup(&mut m).await?;
            m["fresh_backup"] = json!(backup);
        }
        if uninstall || rollback {
            if was_v3 {
                system(&["disable", SERVICE]).await?;
            }
            if uninstall {
                return remove(&m, active).await;
            }
            let base = PathBuf::from(s(&m["backup"]));
            ensure!(base.starts_with(own().join("backups")), "Respaldo inválido");
            restore(&base)?;
            system(&["daemon-reload"]).await?;
            let mut prev = load(&manifest(), Value::Null)?;
            for key in ["original", "applied"] {
                prev[key] = m[key].clone();
            }
            save(&manifest(), &prev)?;
            if prev["version"] == 3 {
                start_v3().await?
            } else {
                let history = load(&dir.join("history.json"), json!([]))?;
                if !history[0].is_null() {
                    save(&dir.join("last.json"), &history[0])?
                }
            }
        } else {
            let binary = fs::read(env::current_exe()?)?;
            let service = service_unit(&files[0]);
            if was_v3 {
                // Drops links from the previous WantedBy before it is replaced.
                system(&["disable", SERVICE]).await?;
            }
            for (i, file) in files.iter().enumerate() {
                let bytes = match i {
                    0 => binary.as_slice(),
                    1 => b"#!/bin/sh\nexec dictado-control toggle\n",
                    2 => b"#!/bin/sh\nexec dictado-control status\n",
                    3 => include_bytes!("../mods/dictado/main.js"),
                    _ => service.as_bytes(),
                };
                atomic(file, bytes, if i < 3 { 0o700 } else { 0o600 })?;
                m["files"][file.to_str().unwrap()] = json!(digest(file)?);
            }
            m["backup"] = json!(backup);
            m["version"] = json!(3);
            save(&manifest(), &m)?;
            start_v3().await?;
            if fresh {
                switch(&json!("dictado")).await?;
            }
        }
        reload_ui(&ui).await
     }.await;
    if let Err(e) = result {
        if was_v3 || unit().exists() {
            let _ = system(&["disable", "--now", SERVICE]).await;
        }
        restore(&backup)?;
        system(&["daemon-reload"]).await?;
        if fresh || uninstall {
            switch(active).await?;
            restart().await?;
        }
        if was_v3 {
            start_v3().await?
        }
        if !fresh {
            let _ = reload_ui(&ui).await;
        }
        return Err(e);
    }
    Ok(())
}
