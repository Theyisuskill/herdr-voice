use super::*;
use regex::Regex;
use std::collections::HashMap;
pub fn defaults(mut p: Value) -> Value {
    let d = json!({"mode":"natural","engine_choice":"voxtype","speech_language":"es","ui_language":"es","model":"large-v3-turbo","preview":true,"gpu":true,"glossary_case":true,"spoken_breaks":false,"rules":[],"glossary":["Odoo","PostgreSQL","Python","Herdr","Codex"],"history_limit":10,"ollama":"","profile":"","spaces":{},"dictionaries":{
 "Odoo":["Odoo","QWeb","ORM","OWL","Many2one","PostgreSQL","Python"],"Venezuela":["SENIAT","IGTF","ISLR","IVA","RIF","BCV"],"Infraestructura":["Docker","GitHub","SSH","Nginx","Linux","Vulkan","SQL"],"Clientes":[]}});
    for (k, v) in d.as_object().unwrap() {
        if p[k].is_null() {
            p[k] = v.clone()
        }
    }
    p
}
pub fn validate(p: &Value) -> Result<()> {
    for (key, values) in [
        ("mode", &["natural", "code", "prompt", "docs"][..]),
        ("engine_choice", &["voxtype", "native"]),
        ("model", &["small", "large-v3-turbo"]),
    ] {
        ensure!(values.contains(&s(&p[key])), "Opción inválida: {key}")
    }
    ensure!(
        matches!(p["history_limit"].as_u64(), Some(1 | 10)),
        "Historial inválido"
    );
    ensure!(
        p["ollama"]
            .as_str()
            .is_some_and(|v| v.len() < 120 && !v.contains(":cloud") && !v.ends_with("-cloud")),
        "Usa un modelo local"
    );
    for key in ["glossary_case", "spoken_breaks", "preview", "gpu"] {
        ensure!(p[key].is_boolean(), "Ajuste inválido")
    }
    let dict = p["dictionaries"]
        .as_object()
        .context("Diccionarios inválidos")?;
    ensure!(
        s(&p["profile"]).is_empty() || dict.contains_key(s(&p["profile"])),
        "Perfil inválido"
    );
    for group in dict.values().chain([&p["glossary"]]) {
        let terms = group.as_array().context("Lista inválida")?;
        ensure!(
            terms.len() <= 100
                && terms.iter().all(|v| valid(v, 80))
                && terms.iter().map(|v| s(v).chars().count()).sum::<usize>() <= 1500,
            "Máximo 100 términos de 80 caracteres y 1500 en total"
        );
    }
    let rules = p["rules"].as_array().context("Reglas inválidas")?;
    let mut seen = std::collections::HashSet::new();
    ensure!(rules.len() <= 100, "Máximo 100 reglas");
    for r in rules {
        ensure!(
            valid(&r["from"], 200)
                && valid(&r["to"], 200)
                && seen.insert(s(&r["from"]).trim().to_lowercase()),
            "Revisa reglas vacías o duplicadas"
        )
    }
    Ok(())
}
fn valid(v: &Value, n: usize) -> bool {
    let t = s(v);
    !t.trim().is_empty() && t.chars().count() <= n && !t.contains(char::is_control)
}
pub fn terms<'a>(p: &'a Value, space: &str) -> Vec<&'a str> {
    let profile = p["spaces"][space].as_str().unwrap_or(s(&p["profile"]));
    p["glossary"]
        .as_array()
        .into_iter()
        .flatten()
        .chain(p["dictionaries"][profile].as_array().into_iter().flatten())
        .map(s)
        .collect()
}
pub fn render(text: &str, p: &Value, space: &str) -> Result<String> {
    let mut table = HashMap::new();
    let mode = s(&p["mode"]);
    if p["glossary_case"] == true && mode != "code" {
        for t in terms(p, space) {
            table.insert(t.to_lowercase(), t);
        }
    }
    if p["spoken_breaks"] == true || matches!(mode, "docs" | "prompt") {
        for (word, out) in [
            ("dictado nueva línea", "\n"),
            ("dictado nueva linea", "\n"),
            ("dictado nuevo párrafo", "\n\n"),
            ("dictado nuevo parrafo", "\n\n"),
            ("dictation new line", "\n"),
            ("dictation new paragraph", "\n\n"),
        ] {
            table.insert(word.into(), out);
        }
    }
    if matches!(mode, "docs" | "prompt") {
        for (word, out) in [
            ("dictado viñeta", "\n- "),
            ("dictado punto", "."),
            ("dictado coma", ","),
            ("dictado dos puntos", ":"),
            ("dictado título", "\n\n## "),
        ] {
            table.insert(word.into(), out);
        }
        if mode == "prompt" {
            for (word, out) in [
                ("dictado objetivo", "Objetivo\n"),
                ("dictado contexto", "\n\nContexto\n"),
                ("dictado requisitos", "\n\nRequisitos\n- "),
            ] {
                table.insert(word.into(), out);
            }
        }
    }
    for r in p["rules"].as_array().into_iter().flatten() {
        table.insert(s(&r["from"]).trim().to_lowercase(), s(&r["to"]));
    }
    if table.is_empty() {
        return Ok(text.into());
    }
    let mut keys = table.keys().collect::<Vec<_>>();
    keys.sort_by_key(|t| std::cmp::Reverse(t.len()));
    let pattern = keys
        .iter()
        .map(|k| regex::escape(k))
        .collect::<Vec<_>>()
        .join("|");
    let re = Regex::new(&format!(
        r"(?i)\x60{{3}}(?s:.*?)\x60{{3}}|\x60[^\x60\n]*\x60|(?:https?://|www\.)\S+|\b(?:sudo|systemctl|docker|git|python[0-9.]*\s+-\w|pip|cargo|ssh|dnf|npm|podman|journalctl|service|psql)\b[^\n]*|(?:^|\s)[./~][^\s]+|(?P<term>{pattern})"
    ))?;
    let word = |c: char| c.is_alphanumeric() || "_/@-".contains(c);
    let mut result = String::new();
    let mut pos = 0;
    for cap in re.captures_iter(text) {
        let Some(m) = cap.name("term") else { continue };
        let left = &text[..m.start()];
        let right = &text[m.end()..];
        if m.start() < pos
            || left.ends_with(word)
            || left.ends_with('.')
            || right.starts_with(word)
            || right.strip_prefix('.').is_some_and(|t| t.starts_with(word))
        {
            continue;
        }
        let Some(out) = table.get(&m.as_str().to_lowercase()) else {
            continue;
        };
        result.push_str(&text[pos..m.start()]);
        pos = m.end();
        if out.contains('\n') || matches!(*out, "." | "," | ":") {
            result.truncate(result.trim_end_matches([' ', ',', '\t']).len());
            let rest = right.trim_start_matches(['.', ',', ';', ':']);
            pos = text.len()
                - if out.contains('\n') {
                    rest.trim_start_matches([' ', '\t'])
                } else {
                    rest
                }
                .len();
        }
        result.push_str(out);
    }
    result.push_str(&text[pos..]);
    Ok(if result.trim().is_empty() {
        text
    } else {
        result.trim()
    }
    .to_string())
}
