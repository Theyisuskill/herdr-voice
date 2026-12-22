use super::*;
use cpal::{
    FromSample, SampleFormat, SizedSample, Stream, StreamConfig,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use tokio::sync::mpsc;
use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters};
const RATE: usize = 16000;

fn model(name: &str) -> PathBuf {
    home().join(format!(".local/share/voxtype/models/ggml-{name}.bin"))
}
pub fn check(p: &Value) -> Result<()> {
    for name in [s(&p["model"]), "silero-vad"] {
        ensure!(model(name).is_file(), "Falta modelo {name}")
    }
    Ok(())
}
// The decoder is a short-lived process. Cancelling drops its pipes and kills it,
// including during GPU work. No audio touches disk or process arguments.
pub fn decode() -> Result<()> {
    use std::io::{BufRead, Read};
    let mut input = std::io::stdin().lock();
    let mut header = String::new();
    input.read_line(&mut header)?;
    let h: Value = serde_json::from_str(&header)?;
    let mut bytes = Vec::new();
    input
        .take((RATE * 300 * 4) as u64)
        .read_to_end(&mut bytes)?;
    let samples = bytes
        .chunks_exact(4)
        .map(|x| f32::from_le_bytes(x.try_into().unwrap()))
        .collect::<Vec<_>>();
    if samples.len() < RATE / 4 || samples.iter().all(|x| x.abs() < 0.0001) {
        return Ok(());
    }
    // whisper_full_with_state does not run whisper_full's VAD wrapper.
    let mut vad_cfg = whisper_rs::WhisperVadContextParams::new();
    vad_cfg.set_use_gpu(false);
    vad_cfg.set_n_threads(2);
    let mut vad =
        whisper_rs::WhisperVadContext::new(model("silero-vad").to_str().unwrap(), vad_cfg)?;
    let segments = vad
        .segments_from_samples(whisper_rs::WhisperVadParams::new(), &samples)?
        .map(|v| ((v.start * 160.) as usize, (v.end * 160.) as usize))
        .collect::<Vec<_>>();
    if segments.is_empty() {
        return Ok(());
    }
    let mut config = WhisperContextParameters::default();
    config.use_gpu(h["gpu"] == true);
    let ctx = WhisperContext::new_with_params(model(s(&h["model"])).to_str().unwrap(), config)?;
    // Bound prompt drift on long dictations. Prefer gaps detected by Silero,
    // otherwise split on the quietest short frame near the end of each window.
    let mut start = 0;
    let mut pieces = Vec::new();
    while start < samples.len() {
        let end = if samples.len() - start <= 29 * RATE {
            samples.len()
        } else {
            let lo = start + 18 * RATE;
            let hi = start + 27 * RATE;
            segments
                .windows(2)
                .map(|w| (w[0].1 + w[1].0) / 2)
                .filter(|v| *v >= lo && *v <= hi)
                .next_back()
                .unwrap_or_else(|| {
                    let width = RATE / 10;
                    lo + samples[lo..hi]
                        .chunks_exact(width)
                        .enumerate()
                        .min_by_key(|(_, chunk)| {
                            chunk.iter().map(|x| (x.abs() * 32768.) as u64).sum::<u64>()
                        })
                        .map(|(i, _)| i * width + width / 2)
                        .unwrap_or(0)
                })
        };
        if segments.iter().any(|&(a, b)| b > start && a < end) {
            let mut state = ctx.create_state()?;
            let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
            params.set_n_threads(4);
            params.set_language(Some(s(&h["language"])));
            params.set_print_progress(false);
            params.set_print_special(false);
            params.set_print_realtime(false);
            params.set_print_timestamps(false);
            params.set_initial_prompt(s(&h["prompt"]));

            params.set_no_context(true);
            state.full(params, &samples[start..end])?;
            for segment in state.as_iter() {
                pieces.push(segment.to_string().trim().to_owned())
            }
        }
        start = end;
    }
    print!("{}", pieces.join(" "));
    Ok(())
}
async fn infer(samples: &[f32], mut header: Value) -> Result<String> {
    let mut pcm = Vec::with_capacity(samples.len() * 4);
    for x in samples {
        pcm.extend(x.to_le_bytes())
    }
    loop {
        let mut child = Command::new(std::env::current_exe()?)
            .arg("decode")
            .stdin(Stdio::piped())
            .stderr(Stdio::null())
            .stdout(Stdio::piped())
            .kill_on_drop(true)
            .spawn()?;
        let mut stdin = child.stdin.take().unwrap();
        stdin.write_all(format!("{header}\n").as_bytes()).await?;
        stdin.write_all(&pcm).await?;
        drop(stdin);
        let out = child.wait_with_output().await?;
        if out.status.success() {
            return Ok(String::from_utf8(out.stdout)?.trim().to_owned());
        }
        ensure!(header["gpu"] == true, "Falló Whisper local");
        header["gpu"] = json!(false);
    }
}
type Packet = Option<Vec<f32>>;
fn stream<T: SizedSample + Copy>(
    dev: &cpal::Device,
    cfg: &StreamConfig,
    tx: mpsc::Sender<Packet>,
) -> Result<Stream>
where
    f32: FromSample<T>,
{
    let channels = cfg.channels as usize;
    let rate = cfg.sample_rate.0 as usize;
    let err = tx.clone();
    let (mut total, mut n, mut phase) = (0f32, 0usize, 0usize);
    Ok(dev.build_input_stream(
        cfg,
        move |input: &[T], _| {
            let mut mono = Vec::with_capacity(input.len() / channels);
            for frame in input.chunks_exact(channels) {
                total += frame.iter().map(|v| f32::from_sample_(*v)).sum::<f32>() / channels as f32;
                n += 1;
                phase += RATE;
                if phase >= rate {
                    mono.push(total / n as f32);
                    total = 0.;
                    n = 0;
                    phase -= rate;
                }
            }
            if tx.try_send(Some(mono)).is_err() {
                let _ = tx.try_send(None);
            }
        },
        move |_| {
            let _ = err.try_send(None);
        },
        None,
    )?)
}
fn capture() -> Result<(Stream, mpsc::Receiver<Packet>)> {
    let dev = cpal::default_host()
        .default_input_device()
        .context("Sin micrófono")?;
    let fmt = dev
        .supported_input_configs()?
        .find_map(|f| {
            if f.channels() == 1
                && f.sample_format() == SampleFormat::I16
                && f.min_sample_rate().0 <= RATE as u32
                && f.max_sample_rate().0 >= RATE as u32
            {
                Some(f.with_sample_rate(cpal::SampleRate(RATE as u32)))
            } else {
                None
            }
        })
        .map(Ok)
        .unwrap_or_else(|| dev.default_input_config())?;
    let cfg = fmt.config();
    ensure!(cfg.sample_rate.0 >= RATE as u32, "Frecuencia insuficiente");
    let (tx, rx) = mpsc::channel(128);
    let stream = match fmt.sample_format() {
        SampleFormat::F32 => stream::<f32>(&dev, &cfg, tx)?,
        SampleFormat::I16 => stream::<i16>(&dev, &cfg, tx)?,
        SampleFormat::I32 => stream::<i32>(&dev, &cfg, tx)?,
        SampleFormat::U16 => stream::<u16>(&dev, &cfg, tx)?,
        _ => bail!("Formato de audio no compatible"),
    };
    stream.play()?;
    Ok((stream, rx))
}
pub async fn record(app: &App, p: &Value, space: &str) -> Result<String> {
    check(p)?;
    let header = json!({"language":p["speech_language"],"model":p["model"],"gpu":p["gpu"],"prompt":format::terms(p,space).join(", ")});
    let mut samples = Vec::with_capacity(300 * RATE);
    let mut input = Some(capture()?);
    let mut partial: Option<
        std::pin::Pin<Box<dyn std::future::Future<Output = Result<String>> + Send>>,
    > = None;
    let mut next = RATE * 5;
    let mut last = Instant::now();
    let mut peak = 0f32;
    let mut warned = false;
    phase(app, "recording").await;
    loop {
        let state = app.lock().await.phase;
        match state {
            "cancelling" => bail!("Cancelado"),
            "stopping" => break,
            "paused" => {
                input.take();
                partial = None;
                sleep(Duration::from_millis(60)).await;
                continue;
            }
            _ => {}
        }
        if input.is_none() {
            input = Some(capture()?);
            last = Instant::now();
        }
        tokio::select! {
            chunk = input.as_mut().unwrap().1.recv() => {
                let data = chunk.flatten().context("Micrófono desconectado")?;
                let mut st = app.lock().await;
                if matches!(st.phase, "paused" | "cancelling") { continue; }
                last = Instant::now();
                peak = data.iter().fold(peak * 0.94, |a,x| a.max(x.abs()));
                samples.extend(data.into_iter().take(300 * RATE - samples.len()));
                st.elapsed = samples.len() / RATE;
                st.level = (peak * 100.).min(100.) as u32;
                if st.elapsed >= 270 && !warned {
                    warned = true;
                    warn();
                }
                if st.elapsed >= 300 { break; }
                if samples.len() >= next && partial.is_none() && p["preview"] == true && model("small").is_file() {
                    next = samples.len() + RATE * 4;
                    let tail = samples[samples.len().saturating_sub(RATE * 12)..].to_vec();
                    let mut h = header.clone();
                    h["model"] = json!("small");
                    partial = Some(Box::pin(async move { infer(&tail,h).await }));
                }
            }
            result = async { partial.as_mut().unwrap().await }, if partial.is_some() => {
                if let Ok(t) = result { app.lock().await.partial = t; }
                partial = None;
            }
            _ = sleep(Duration::from_millis(80)) => {
                ensure!(last.elapsed().as_secs() < 4, "Sin señal del micrófono");
            }
        }
    }
    drop(input);
    drop(partial);
    phase(app, "transcribing").await;
    tokio::select! {r=timeout(Duration::from_secs(600),infer(&samples,header))=>r?,_=cancelled(app)=>bail!("Cancelado")}
}
