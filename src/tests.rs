use super::*;
use format::{defaults, render, validate};
fn fmt(text: &str, p: Value) -> String {
    render(text, &defaults(p), "space").unwrap()
}
#[test]
fn natural() {
    assert_eq!(
        fmt("odoo, python y postgresql.", json!({})),
        "Odoo, Python y PostgreSQL."
    )
}
#[test]
fn commands() {
    for cmd in [
        "ejecuta python -m pip",
        "sudo systemctl restart odoo",
        "systemctl status odoo",
        "docker exec odoo python",
        "git clone git@github.com:odoo/odoo.git",
        "odoo.conf odoo-bin /opt/odoo/src odoo_id foo.odoo",
        "https://odoo.com/python",
        "\x60python odoo\x60",
    ] {
        assert_eq!(fmt(cmd, json!({})), cmd)
    }
}
#[test]
fn code_mode() {
    assert_eq!(
        fmt(
            "odoo udo",
            json!({"mode":"code","rules":[{"from":"udo","to":"Odoo"}]})
        ),
        "odoo Odoo"
    )
}
#[test]
fn disabled_case() {
    assert_eq!(fmt("odoo", json!({"glossary_case":false})), "odoo")
}
#[test]
fn breaks() {
    assert_eq!(
        fmt(
            "Nueva línea de producción, dictado nueva línea. Más, dictado nuevo párrafo, fin.",
            json!({"spoken_breaks":true})
        ),
        "Nueva línea de producción\nMás\n\nfin."
    )
}
#[test]
fn literal_when_off() {
    assert_eq!(fmt("dictado nueva línea", json!({})), "dictado nueva línea")
}
#[test]
fn prompt() {
    assert_eq!(
        fmt(
            "Dictado objetivo reparar. Dictado requisitos uno dictado viñeta dos",
            json!({"mode":"prompt"})
        ),
        "Objetivo\nreparar.\n\nRequisitos\n- uno\n- dos"
    )
}
#[test]
fn document() {
    assert_eq!(
        fmt(
            "Dictado título Inicio dictado nueva línea hola dictado punto",
            json!({"mode":"docs"})
        ),
        "## Inicio\nhola."
    )
}
#[test]
fn cascade() {
    assert_eq!(
        fmt(
            "escudo UDO, odoo",
            json!({"rules":[{"from":"udo","to":"odoo"},{"from":"odoo","to":"otra"}]})
        ),
        "escudo odoo, otra"
    )
}
#[test]
fn long_phrase() {
    assert_eq!(
        fmt(
            "odoo web",
            json!({"rules":[{"from":"odoo web","to":"Web"}]})
        ),
        "Web"
    )
}
#[test]
fn space_profile() {
    let p = defaults(json!({"spaces":{"space":"Venezuela"},"profile":"Odoo"}));
    assert_eq!(render("qweb iva", &p, "space").unwrap(), "qweb IVA");
    assert_eq!(render("qweb iva", &p, "else").unwrap(), "QWeb iva")
}
#[test]
fn invalid_options() {
    for v in [
        json!({"history_limit":20}),
        json!({"mode":"auto"}),
        json!({"preview":1}),
        json!({"glossary":[""]}),
        json!({"ollama":"model:cloud"}),
        json!({"rules":[{"from":"udo","to":"A"},{"from":"UDO","to":"B"}]}),
    ] {
        assert!(validate(&defaults(v)).is_err())
    }
}
#[test]
fn unit_waits_for_session() {
    let unit = install::service_unit(Path::new("/x/dictado-control"));
    assert!(unit.contains("WantedBy=graphical-session.target"));
    assert!(!unit.contains("default.target"));
    assert!(unit.contains("PATH=%h/.local/bin:"));
}
#[tokio::test]
async fn missing_program_is_named() {
    let err = run("hv-no-existe", &[]).await.unwrap_err();
    assert!(err.to_string().contains("hv-no-existe"))
}
#[test]
fn no_submit() {
    assert_eq!(
        paste::bracket("acción\n2").unwrap(),
        "\x1b[200~acción\n2\x1b[201~".as_bytes()
    )
}
#[test]
fn sanitize() {
    let d = paste::bracket("x\x1b[201~\r\u{3}\u{9b}").unwrap();
    assert_eq!(d, b"\x1b[200~x[201~\x1b[201~")
}
#[test]
fn size_cap() {
    assert!(paste::bracket(&"x".repeat(131073)).is_err())
}
fn state(d: &tempfile::TempDir) -> State {
    State::new(d.path().join("history.json"), defaults(json!({}))).unwrap()
}
#[test]
fn migrate() {
    let d = tempfile::tempdir().unwrap();
    let old = d.path().join("last.json");
    save(&old, &json!({"id":"a","raw":"private"})).unwrap();
    let st = state(&d);
    assert!(!old.exists());
    assert_eq!(st.history.len(), 1);
    assert!(!st.status(false).to_string().contains("private"));
    assert!(st.status(true).to_string().contains("private"));
    assert_eq!(st.path.metadata().unwrap().mode() & 0o777, 0o600)
}
#[test]
fn retention() {
    let d = tempfile::tempdir().unwrap();
    let mut st = state(&d);
    for i in 0..12 {
        st.store(json!({"id":i})).unwrap()
    }
    assert_eq!(state(&d).history.len(), 10);
    assert_eq!(st.history[0]["id"], 11);
    st.p["history_limit"] = json!(1);
    st.store(json!({"id":12})).unwrap();
    assert_eq!(state(&d).history.len(), 1)
}
#[tokio::test]
async fn erase() {
    let d = tempfile::tempdir().unwrap();
    let mut st = state(&d);
    for k in ["a", "b"] {
        st.store(json!({"id":k})).unwrap()
    }
    let a = Arc::new(Mutex::new(st));
    recover(&a, "clear", "a").await.unwrap();
    assert_eq!(state(&d).history[0]["id"], "b");
    recover(&a, "clear-all", "").await.unwrap();
    assert!(state(&d).history.is_empty())
}
#[tokio::test]
async fn quick_stop() {
    let d = tempfile::tempdir().unwrap();
    let a = Arc::new(Mutex::new(state(&d)));
    a.lock().await.phase = "starting";
    handle(a.clone(), vec!["stop".into()]).await.unwrap();
    phase(&a, "recording").await;
    assert_eq!(a.lock().await.phase, "stopping")
}
#[tokio::test]
async fn pause_resume() {
    let d = tempfile::tempdir().unwrap();
    let a = Arc::new(Mutex::new(state(&d)));
    a.lock().await.phase = "recording";
    assert!(handle(a.clone(), vec!["pause".into()]).await.is_err());
    a.lock().await.p["engine_choice"] = json!("native");
    for (cmd, phase) in [
        ("pause", "paused"),
        ("resume", "recording"),
        ("stop", "stopping"),
        ("cancel", "cancelling"),
    ] {
        assert_eq!(
            handle(a.clone(), vec![cmd.into()]).await.unwrap()["state"],
            phase
        )
    }
}
#[tokio::test]
async fn cancel_preserved() {
    let d = tempfile::tempdir().unwrap();
    let a = Arc::new(Mutex::new(state(&d)));
    a.lock().await.phase = "cancelling";
    phase(&a, "transcribing").await;
    assert_eq!(a.lock().await.phase, "cancelling");
    assert!(handle(a.clone(), vec!["start".into()]).await.is_err())
}
#[tokio::test]
#[ignore = "Requires dedicated HC_SESSION and HV_TEST_TERMINAL"]
async fn isolated_core() {
    assert!(env::var("HC_SESSION").unwrap().starts_with("hvtest"));
    timeout(
        Duration::from_secs(6),
        paste::probe(&env::var("HV_TEST_TERMINAL").unwrap()),
    )
    .await
    .unwrap()
    .unwrap()
}
