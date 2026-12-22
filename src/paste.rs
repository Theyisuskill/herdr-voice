use super::*;
use tokio::process::{Child, ChildStdin, ChildStdout};
pub async fn target() -> Result<Value> {
    let status: Value = serde_json::from_str(&run("herdr-app", &["status"]).await?)?;
    let ls: Value = serde_json::from_str(&run("herdr-app", &["ls"]).await?)?;
    let mut dest = json!({"space":status["space"],"tab":status["tab"],"focused_pane":status["focused_pane"],"terminal":null});
    ensure!(!s(&dest["focused_pane"]).is_empty(), "Selecciona un panel");
    for space in ls["spaces"].as_array().context("Herdr")? {
        if space["id"] != dest["space"] {
            continue;
        }
        for tab in space["tabs"].as_array().into_iter().flatten() {
            if tab["id"] != dest["tab"] {
                continue;
            }
            for pane in tab["terminals"].as_array().into_iter().flatten() {
                if pane["pane"] == dest["focused_pane"] {
                    if (space["machine"].is_null()
                        || space["machine"] == false
                        || space["machine"] == "")
                        && (s(&status["agent"]).is_empty() || status["agent"] == pane["terminal"])
                    {
                        dest["terminal"] = pane["terminal"].clone();
                    }
                    return Ok(dest);
                }
            }
        }
    }
    bail!("Panel no disponible")
}
struct Link {
    _proc: Child,
    tx: ChildStdin,
    rx: tokio::io::BufReader<ChildStdout>,
    channel: u32,
}
impl Link {
    async fn send(&mut self, ch: u32, kind: u8, data: &[u8]) -> Result<()> {
        self.tx.write_u32_le(ch).await?;
        self.tx.write_u8(kind).await?;
        self.tx.write_u32_le(data.len() as u32).await?;
        self.tx.write_all(data).await?;
        Ok(())
    }
    async fn frame(&mut self) -> Result<(u32, u8, Vec<u8>)> {
        let ch = self.rx.read_u32_le().await?;
        let kind = self.rx.read_u8().await?;
        let n = self.rx.read_u32_le().await?;
        ensure!(n <= 16 * 1024 * 1024 && kind != 2, "Canal cerrado");
        let mut buf = vec![0; n as usize];
        self.rx.read_exact(&mut buf).await?;
        Ok((ch, kind, buf))
    }
    async fn attach(id: &str) -> Result<Self> {
        ensure!(
            !id.is_empty() && !id.contains('/') && !id.starts_with('-'),
            "Terminal remoto"
        );
        let info: Value = serde_json::from_str(&run("hc", &["get", id, "--json"]).await?)?;
        ensure!(info["state"] == "live", "Terminal cerrado");
        let mut proc = Command::new("hc")
            .arg("connect")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()?;
        let mut link = Self {
            tx: proc.stdin.take().unwrap(),
            rx: tokio::io::BufReader::new(proc.stdout.take().unwrap()),
            _proc: proc,
            channel: 0,
        };
        link.tx.write_all(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"hello\",\"params\":{\"framed\":true}}\n").await?;
        let mut line = String::new();
        link.rx.read_line(&mut line).await?;
        ensure!(
            serde_json::from_str::<Value>(&line)?["error"].is_null(),
            "Protocolo incompatible"
        );
        let req = json!({"jsonrpc":"2.0","id":2,"method":"terminal.attach","params":{"terminal":id,"cols":info["cols"],"rows":info["rows"],"observe":false,"history":0}});
        link.send(0, 0, req.to_string().as_bytes()).await?;
        let mut paint = Vec::new();
        let mut paint_id = 0;
        loop {
            let (ch, kind, data) = link.frame().await?;
            if kind != 0 {
                continue;
            }
            if ch == 0 {
                let reply: Value = serde_json::from_slice(&data)?;
                if reply["id"] == 2 {
                    link.channel = reply["result"]["channel"].as_u64().context("Sin canal")? as u32;
                }
            } else {
                ensure!(paint_id == 0 || paint_id == ch, "Otro canal");
                paint_id = ch;
                paint.extend(data);
                ensure!(paint.len() <= 1024 * 1024, "Sin modo de pegado");
            }
            if link.channel != 0
                && paint_id == link.channel
                && paint.windows(8).any(|w| w == b"\x1b[?2004h")
            {
                return Ok(link);
            }
        }
    }
    async fn paste(&mut self, text: &str) -> Result<()> {
        let data = bracket(text)?;
        self.send(self.channel, 0, &data).await?;
        self.send(
            0,
            0,
            br#"{"jsonrpc":"2.0","id":3,"method":"server.status","params":{}}"#,
        )
        .await?;
        loop {
            let (ch, k, d) = self.frame().await?;
            if ch == 0 && k == 0 && serde_json::from_slice::<Value>(&d)?["id"] == 3 {
                break;
            }
        }
        let _ = self.send(self.channel, 2, &[]).await;
        Ok(())
    }
}
pub fn bracket(text: &str) -> Result<Vec<u8>> {
    let clean: String = text
        .chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        .collect();
    ensure!(clean.len() <= 128 * 1024, "Texto extenso");
    Ok(format!("\x1b[200~{clean}\x1b[201~").into_bytes())
}
pub async fn copy(text: &str) -> Result<()> {
    pipe("wl-copy", &["--type", "text/plain;charset=utf-8"], text, 8).await?;
    Ok(())
}
pub async fn deliver(app: &App, entry: Value, retry: bool) -> Result<String> {
    let dest = &entry["target"];
    let same = target().await.ok().as_ref() == Some(dest);
    if retry && !same {
        bail!("Vuelve al panel original")
    }
    let mut link = None;
    if same
        && let Ok(Ok(c)) = timeout(Duration::from_secs(4), Link::attach(s(&dest["terminal"]))).await
        && target().await.ok().as_ref() == Some(dest)
    {
        link = Some(c);
    }
    {
        let mut st = app.lock().await;
        ensure!(st.phase != "cancelling", "Cancelado");
        if !retry {
            st.store(entry.clone())?
        }
        st.phase = "sending";
    }
    let text = s(&entry["text"]);
    let pasted = if let Some(mut conn) = link {
        matches!(
            timeout(Duration::from_secs(4), conn.paste(text)).await,
            Ok(Ok(()))
        )
    } else {
        false
    };
    let copied = copy(text).await.is_ok();
    Ok(if pasted {
        "Texto pegado"
    } else if copied {
        "Texto copiado al portapapeles"
    } else {
        "Texto disponible en Historial"
    }
    .into())
}
#[cfg(test)]
pub async fn probe(id: &str) -> Result<()> {
    Link::attach(id)
        .await?
        .paste("Prueba á\nsegunda línea")
        .await
}
