import { View, div } from "gpui-kit";
import { h_flex, v_flex, InputState, Input } from "gpui-base";
import { checking, exec, theme, props, openOverlay, closeOverlay } from "herdr";

const active = [
  "paused",
  "sending",
  "starting",
  "recording",
  "stopping",
  "transcribing",
  "delivering",
  "cancelling",
  "updating",
];
const clock = (s) =>
  `${Math.floor(s / 60)
    .toString()
    .padStart(2, "0")}:${(s % 60).toString().padStart(2, "0")}`;

export default class Dictation extends View {
  init(_props, cx) {
    this.data = { state: "checking", elapsed: 0, limit: 300 };
    this.panel = Boolean(props()?.panel || props()?.overlay);
    this.busy = false;
    this.refreshing = false;
    this.error = "";
    this.inputsReady = false;
    this.ruleInputs = [];
    this.page = "voice";
    this.items = [];
    this.suggestion = "";
    this.selected = "";
    this.bind = "";
    if (checking()) return;
    this.refresh(cx);
    cx.timer.every(250, (cx) => {
      this.tick = (this.tick || 0) + 1;
      if (this.data.state === "recording" || this.tick % 4 === 0) this.refresh(cx);
    });
  }

  text(es, en) {
    return this.data.ui_language === "en" ? en : es;
  }

  setupInputs(cx) {
    if (!this.panel || this.inputsReady) return;
    this.glossary = InputState.new({ value: (this.data.glossary ?? []).join(", ") });
    this.glossary.on("change", (_e, cx) => cx.notify());
    for (const rule of this.data.rules ?? []) this.addRule(rule.from, rule.to, cx);
    this.glossaryCase = this.data.glossary_case ?? true;
    this.spokenBreaks = this.data.spoken_breaks ?? false;
    this.options = {};
    for (const k of [
      "mode",
      "engine_choice",
      "model",
      "gpu",
      "preview",
      "speech_language",
      "profile",
      "history_limit",
    ])
      this.options[k] = this.data[k];
    this.dicts = {};
    for (const [name, terms] of Object.entries(this.data.dictionaries || {})) {
      this.dicts[name] = InputState.new({ value: terms.join(", ") });
      this.dicts[name].on("change", (_e, cx) => cx.notify());
    }
    this.llm = InputState.new({ value: this.data.ollama || "" });
    this.llm.on("change", (_e, cx) => cx.notify());
    this.learnFrom = InputState.new({ value: "" });
    this.learnTo = InputState.new({ value: "" });
    for (const field of [this.learnFrom, this.learnTo])
      field.on("change", (_e, cx) => {
        this.rulePreview = "";
        cx.notify();
      });
    this.inputsReady = true;
  }

  addRule(from, to, cx) {
    const row = { from: InputState.new({ value: from }), to: InputState.new({ value: to }) };
    row.from.on("change", (_e, cx) => cx.notify());
    row.to.on("change", (_e, cx) => cx.notify());
    this.ruleInputs.push(row);
    cx.notify();
  }

  refresh(cx) {
    if (this.refreshing || this.busy) return;
    this.refreshing = true;
    cx.spawn(async (cx) => {
      try {
        const page = this.page;
        const r = await exec("dictado-control", [
          page === "history" ? "history" : this.panel ? "panel" : "status",
        ]);
        if (page !== this.page || this.busy) return;
        const data = JSON.parse(r.stdout);
        if (!data.ok) throw new Error(data.error);
        const changed = JSON.stringify(this.data) !== JSON.stringify(data);
        if (data.items) {
          this.items = data.items;
          if (!this.items.some((x) => x.id === this.selected)) {
            this.selected = this.items[0]?.id || "";
            this.rulePreview = "";
            this.suggestion = "";
          }
        }
        this.data = data;
        this.setupInputs(cx);
        if (changed) cx.notify();
      } catch (_) {
        if (!this.busy && this.data.state !== "unavailable") {
          this.data.state = "unavailable";
          cx.notify();
        }
      } finally {
        this.refreshing = false;
      }
    });
  }

  action(name, cx, args = []) {
    if (this.busy) return;
    this.busy = true;
    this.error = "";
    cx.notify();
    cx.spawn(async (cx) => {
      try {
        const r = await exec("dictado-control", [name, ...args], { timeout: 125000 });
        const data = JSON.parse(r.stdout);
        if (!data.ok) this.error = data.error;
        else if (name === "preview-rule") this.rulePreview = data.preview_text;
        else if (name === "suggest") this.suggestion = data.suggestion;
        else {
          this.data = data;
          if (name === "settings" && this.bind) {
            this.options.profile = data.profile;
            this.bind = "";
          }
          if (["clear", "clear-all", "accept", "discard"].includes(name)) this.suggestion = "";
          if (name.startsWith("clear"))
            this.items = this.items.filter((x) => name !== "clear-all" && x.id !== args[0]);
        }
      } catch (_) {
        this.error = this.text(
          "No se pudo completar la acción. Revisa el servicio Herdr Voice.",
          "Action failed. Check Herdr Voice.",
        );
      } finally {
        this.busy = false;
      }
      cx.notify();
    });
  }

  addTechnicalTerms(cx) {
    const terms = this.glossary
      .value()
      .split(",")
      .map((s) => s.trim())
      .filter(Boolean);
    const known = new Set(terms.map((s) => s.toLowerCase()));
    for (const term of [
      "Odoo",
      "PostgreSQL",
      "Python",
      "Docker",
      "GitHub",
      "JavaScript",
      "OWL",
      "QWeb",
      "XML",
      "SQL",
      "API",
      "Codex",
      "Claude",
      "Herdr",
    ]) {
      if (!known.has(term.toLowerCase())) terms.push(term);
    }
    this.glossary.set_value(terms.join(", "));
    cx.notify();
  }

  save(cx) {
    const glossary = this.glossary
      .value()
      .split(",")
      .map((s) => s.trim())
      .filter(Boolean);
    const rules = this.ruleInputs.map((r) => ({ from: r.from.value().trim(), to: r.to.value() }));
    const options = { ...this.options, ollama: this.llm.value().trim(), dictionaries: {} };
    if (this.bind) options[this.bind] = true;
    for (const [name, state] of Object.entries(this.dicts))
      options.dictionaries[name] = state
        .value()
        .split(",")
        .map((t) => t.trim())
        .filter(Boolean);
    this.action("settings", cx, [
      "--options",
      JSON.stringify(options),
      "--glossary",
      JSON.stringify(glossary),
      "--rules",
      JSON.stringify(rules),
      this.glossaryCase ? "--glossary-case" : "--no-glossary-case",
      this.spokenBreaks ? "--spoken-breaks" : "--no-spoken-breaks",
    ]);
  }

  button(id, label, enabled, action, small = false) {
    const t = theme();
    return div()
      .id(id)
      .px(small ? 7 : 10)
      .py(small ? 2 : 6)
      .rounded(5)
      .bg(t.raised)
      .text_color(enabled ? t.foreground : t.dim)
      .text_size(12)
      .disabled(!enabled)
      .hover((s) => (enabled ? s.bg(t.hover) : s))
      .on_click((_e, cx) => {
        if (enabled) action(cx);
      })
      .child(label);
  }

  label() {
    const s = this.data.state;
    if (this.busy) return this.text("Procesando…", "Processing…");
    if (s === "paused") return this.text("■ Pausa ", "■ Paused ") + clock(this.data.elapsed);
    if (s === "sending") return this.text("Entregando…", "Sending…");
    if (s === "recording")
      return this.text("■ Detener", "■ Stop") + ` ${clock(this.data.elapsed)} / ${clock(this.data.limit)}`;
    if (s === "transcribing") return this.text("Transcribiendo…", "Transcribing…");
    if (s === "delivering") return this.text("Preparando pegado…", "Preparing paste…");
    if (s === "updating") return this.text("Aplicando ajustes…", "Applying settings…");
    if (s === "starting") return this.text("Iniciando…", "Starting…");
    if (s === "stopping") return this.text("Deteniendo…", "Stopping…");
    if (s === "cancelling") return this.text("Cancelando…", "Cancelling…");
    if (s === "unavailable" || s === "external_busy")
      return this.text("Dictado no disponible", "Dictation unavailable");
    if (s === "checking") return this.text("Comprobando…", "Checking…");
    return this.text("🎙 Dictar", "🎙 Dictate");
  }

  input(state, placeholder) {
    const t = theme();
    return Input.new(state)
      .h(32)
      .px(8)
      .rounded(5)
      .border_1()
      .border_color(t.input)
      .bg(t.background)
      .text_color(t.foreground)
      .text_size(12);
  }

  panelView(cx) {
    const t = theme();
    const running = active.includes(this.data.state);
    const disabled = running || this.busy;
    const caption = (text) => div().pt(12).pb(5).text_size(12).font_semibold().child(text);
    const section = v_flex()
      .id("dictado-settings-scroll")
      .w_full()
      .max_h(620)
      .overflow_y_scrollbar()
      .p(16)
      .gap(8)
      .bg(t.popover)
      .text_color(t.foreground)
      .child(
        h_flex()
          .items_center()
          .gap(10)
          .child(div().flex_1().font_semibold().child(this.text("Dictado", "Dictation")))
          .child(this.button("close", "×", true, () => closeOverlay(props().overlay))),
      )
      .child(div().text_size(12).text_color(t.muted).child(this.label()))
      .child(
        div()
          .text_size(12)
          .text_color(this.error ? t.blocked : t.muted)
          .child(this.error || this.data.message || ""),
      )
      .child(
        h_flex()
          .gap(5)
          .children(
            ["voice", "history", "terms", "settings"].map((page, i) =>
              this.button(
                "page-" + page,
                this.text(
                  ["Dictado", "Historial", "Diccionarios", "Ajustes"][i],
                  ["Voice", "History", "Dictionaries", "Settings"][i],
                ),
                this.page !== page && !this.busy,
                (cx) => {
                  this.page = page;
                  this.items = [];
                  this.rulePreview = "";
                  this.confirmClear = false;
                  this.suggestion = "";
                  this.refresh(cx);
                  cx.notify();
                },
              ),
            ),
          ),
      );
    if (!this.inputsReady) return section;
    const help = (text) => div().text_size(11).text_color(t.muted).child(text);
    const btn = (key, label, fn) => this.button(key, label, !disabled, fn);
    const choose = (key, values, labels) => {
      const row = h_flex().gap(4);
      values.forEach((v, i) =>
        row.child(
          btn(key + String(v), (this.options[key] === v ? "● " : "○ ") + labels[i], (cx) => {
            this.options[key] = v;
            cx.notify();
          }),
        ),
      );
      section.child(row);
    };
    const toggle = (key, label, obj = this.options) =>
      btn(key, (obj[key] ? "☑ " : "☐ ") + label, (cx) => {
        obj[key] = !obj[key];
        cx.notify();
      });
    const native = this.data.engine_choice === "native";
    const tr = (a, b) => this.text(a, b);
    if (this.page === "history") {
      section.child(caption(tr("Esta sesión · ", "This session · ") + this.items.length));
      if (!this.items.length) return section.child(help(tr("Sin dictados", "No dictations")));
      const list = v_flex().gap(4).max_h(135).id("hv-list").overflow_y_scrollbar();
      this.items.forEach((item, i) =>
        list.child(
          btn(
            "item-" + item.id,
            (this.selected === item.id ? "● " : "") +
              (i + 1) +
              " · " +
              item.text.replace(/\s+/g, " ").slice(0, 50),
            (cx) => {
              this.selected = item.id;
              this.rulePreview = "";
              this.suggestion = "";
              this.confirmClear = false;
              cx.notify();
            },
          ),
        ),
      );
      section.child(list);
      const item = this.items.find((x) => x.id === this.selected);
      if (!item) return section;
      const act = (key, label) => btn(key, label, (cx) => this.action(key, cx, [item.id]));
      section
        .child(caption("Original"))
        .child(help(item.raw))
        .child(caption(tr("Resultado", "Result")))
        .child(div().text_size(13).child(item.text))
        .child(
          h_flex()
            .gap(5)
            .child(act("copy", tr("Copiar", "Copy")))
            .child(act("copy-raw", tr("Copiar original", "Copy raw")))
            .child(act("retry", tr("Reintentar pegado", "Retry paste"))),
        )
        .child(act("copy-current", tr("Copiar con ajustes actuales", "Copy with current settings")))
        .child(caption(tr("Aprender una corrección", "Learn a correction")))
        .child(
          help(
            tr(
              "Escribe el error del original a la izquierda y la corrección a la derecha.",
              "Enter the original mistake on the left and its correction on the right.",
            ),
          ),
        )
        .child(
          h_flex()
            .gap(5)
            .child(div().flex_1().child(this.input(this.learnFrom)))
            .child(div().child("→"))
            .child(div().flex_1().child(this.input(this.learnTo))),
        )
        .child(
          btn("learn", tr("Probar en este dictado", "Preview on this dictation"), (cx) =>
            this.action("preview-rule", cx, [
              item.id,
              JSON.stringify({ from: this.learnFrom.value().trim(), to: this.learnTo.value() }),
            ]),
          ),
        );
      if (this.rulePreview)
        section.child(help(this.rulePreview)).child(
          btn("confirm-rule", tr("Confirmar y guardar regla", "Confirm and save rule"), (cx) => {
            const rule = { from: this.learnFrom.value().trim(), to: this.learnTo.value() };
            this.addRule(rule.from, rule.to, cx);
            this.rulePreview = "";
            this.action("settings", cx, ["--rules", JSON.stringify([...this.data.rules, rule])]);
          }),
        );
      if (this.data.ollama) section.child(act("suggest", tr("Sugerir con IA local", "Suggest with local AI")));
      if (this.suggestion)
        section.child(help(this.suggestion)).child(
          h_flex()
            .gap(5)
            .child(act("accept", tr("Copiar sugerencia", "Copy suggestion")))
            .child(act("discard", tr("Descartar", "Discard"))),
        );
      section.child(
        h_flex()
          .gap(5)
          .child(act("clear", tr("Borrar", "Delete")))
          .child(
            btn(
              "clear-all",
              this.confirmClear ? tr("Confirmar borrado", "Confirm deletion") : tr("Borrar todo", "Clear all"),
              (cx) => {
                if (this.confirmClear) this.action("clear-all", cx);
                this.confirmClear = !this.confirmClear;
                cx.notify();
              },
            ),
          ),
      );
      return section;
    }
    if (this.page === "voice") {
      if (running && !["sending", "updating"].includes(this.data.state)) {
        if (["recording", "paused"].includes(this.data.state)) {
          section.child(this.button("stop-panel", this.label(), !this.busy, (cx) => this.action("stop", cx)));
          if (native)
            section.child(
              this.button(
                "pause-panel",
                this.data.state === "paused" ? tr("Continuar", "Resume") : tr("Pausar", "Pause"),
                !this.busy,
                (cx) => this.action(this.data.state === "paused" ? "resume" : "pause", cx),
              ),
            );
        }
        section.child(
          this.button("cancel-panel", tr("Cancelar dictado", "Cancel dictation"), !this.busy, (cx) =>
            this.action("cancel", cx),
          ),
        );
        if (native) {
          const lvl = this.data.level || 0;
          section.child(
            help(
              tr("Nivel de entrada ", "Input level ") +
                lvl +
                "%" +
                (lvl >= 98
                  ? tr(" · Saturación", " · Clipping")
                  : lvl < 2
                    ? tr(" · Señal baja", " · Low signal")
                    : ""),
            ),
          );
          if (this.data.partial)
            section
              .child(caption(tr("Vista previa · últimos segundos", "Preview · recent audio")))
              .child(div().text_size(13).child(this.data.partial));
        }
        return section;
      }
      section.child(caption(tr("Modo de dictado", "Dictation mode")));
      choose(
        "mode",
        ["natural", "code", "prompt", "docs"],
        ["Natural", tr("Código", "Code"), "Prompt", tr("Documentos", "Docs")],
      );
      section
        .child(
          help(
            tr(
              "Código conserva las mayúsculas originales. Para dar órdenes usa «dictado nueva línea» o «dictado nuevo párrafo».",
              "Code preserves casing. Say “dictation new line” or “dictation new paragraph”.",
            ),
          ),
        )
        .child(
          toggle(
            "spokenBreaks",
            tr("Saltos por voz en Natural y Código", "Spoken breaks in Natural and Code"),
            this,
          ),
        )
        .child(
          help(
            tr(
              "En Prompt y Documentos puedes decir «dictado viñeta», «dictado título» o «dictado punto». Prompt añade objetivo, contexto y requisitos.",
              "Prompt and Docs also support Spanish formatting commands.",
            ),
          ),
        )
        .child(caption(tr("Motor activo", "Active engine")))
        .child(
          help(
            native
              ? "Rust · Whisper · " + this.data.model
              : tr(
                  "Voxtype · Para usar pausa, nivel y vista previa selecciona Rust en Ajustes.",
                  "Voxtype · Select Rust under Settings for pause, levels and preview.",
                ),
          ),
        );
    } else if (this.page === "settings") {
      section.child(caption(tr("Motor de audio", "Audio engine")));
      choose("engine_choice", this.data.native ? ["voxtype", "native"] : ["voxtype"], ["Voxtype", "Rust"]);
      choose("speech_language", ["es", "en", "auto"], ["Español", "English", "Auto"]);
      if (this.options.engine_choice === "native") {
        choose("model", ["large-v3-turbo", "small"], ["Large v3 Turbo", "Small"]);
        if (this.data.vulkan) section.child(toggle("gpu", "Vulkan"));
        section.child(toggle("preview", tr("Vista previa con Small", "Preview with Small")));
      }
      section.child(caption(tr("Historial temporal · sin audio", "Temporary history · no audio")));
      choose("history_limit", [1, 10], [tr("Solo último", "Last only"), tr("Últimos 10", "Last 10")]);
      if (this.options.history_limit === 1)
        section.child(help(tr("Al guardar se eliminan los anteriores.", "Saving removes earlier items.")));
      section
        .child(caption(tr("Modelo local de Ollama", "Local Ollama model")))
        .child(this.input(this.llm))
        .child(
          help(
            tr(
              "Vacío desactiva la IA. Las sugerencias solo se solicitan desde Historial.",
              "Leave blank to disable. Request suggestions in History.",
            ),
          ),
        );
    } else {
      section
        .child(caption(tr("Vocabulario común", "Shared vocabulary")))
        .child(this.input(this.glossary))
        .child(
          btn("add-technical", tr("+ Vocabulario de desarrollo", "+ Developer vocabulary"), (cx) =>
            this.addTechnicalTerms(cx),
          ),
        )
        .child(
          toggle("glossaryCase", tr("Respetar mayúsculas del vocabulario", "Match term capitalization"), this),
        )
        .child(caption(tr("Perfil predeterminado", "Default profile")));
      choose("profile", ["", "Odoo", "Venezuela"], [tr("Ninguno", "None"), "Odoo", "Venezuela"]);
      choose(
        "profile",
        ["Infraestructura", "Clientes"],
        [tr("Infraestructura", "Infrastructure"), tr("Clientes", "Customers")],
      );
      if (this.dicts[this.options.profile]) section.child(this.input(this.dicts[this.options.profile]));
      section
        .child(
          h_flex()
            .gap(6)
            .child(
              btn(
                "bind",
                (this.bind === "bind" ? "✓ " : "") + tr("Vincular al espacio", "Bind to space"),
                (cx) => {
                  this.bind = this.bind === "bind" ? "" : "bind";
                  cx.notify();
                },
              ),
            )
            .child(
              btn("unbind", (this.bind === "unbind" ? "✓ " : "") + tr("Quitar vínculo", "Unbind"), (cx) => {
                this.bind = this.bind === "unbind" ? "" : "unbind";
                cx.notify();
              }),
            ),
        )
        .child(
          help(
            tr(
              "Se usa el espacio activo al guardar. Rust también aplica su vocabulario al reconocimiento.",
              "Uses the active space on save. Rust also applies these terms during recognition.",
            ),
          ),
        )
        .child(caption(tr("Correcciones explícitas", "Explicit corrections")));
      this.ruleInputs.forEach((row, index) => {
        section.child(
          h_flex()
            .gap(6)
            .items_center()
            .child(div().flex_1().child(this.input(row.from)))
            .child(div().child("→"))
            .child(div().flex_1().child(this.input(row.to)))
            .child(
              this.button(`remove-${index}`, "×", !disabled, (cx) => {
                this.ruleInputs.splice(index, 1);
                cx.notify();
              }),
            ),
        );
      });
      section
        .child(
          this.button("add-rule", this.text("Añadir corrección", "Add correction"), !disabled, (cx) =>
            this.addRule("", "", cx),
          ),
        )
        .child(
          div()
            .text_size(11)
            .text_color(t.dim)
            .child(
              this.text(
                "Se reemplazan palabras o frases completas. Evita reglas ambiguas.",
                "Replaces whole words or phrases. Avoid ambiguous rules.",
              ),
            ),
        );
    }
    section
      .child(
        this.button("save-settings", this.text("Guardar ajustes", "Save settings"), !disabled, (cx) =>
          this.save(cx),
        ),
      )
      .child(
        div()
          .text_size(11)
          .text_color(t.dim)
          .child(
            this.text(
              "Los ajustes se aplican cuando no hay un dictado activo.",
              "Settings can be applied when no dictation is active.",
            ),
          ),
      );
    return section;
  }

  render(cx) {
    if (this.panel) return this.panelView(cx);
    const t = theme();
    const s = this.data.state;
    const canToggle = !this.busy && ["idle", "error", "recording", "paused"].includes(s);
    return h_flex()
      .size_full()
      .px(8)
      .gap(6)
      .items_center()
      .bg(t.chrome)
      .text_color(t.foreground)
      .text_size(12)
      .child(
        div()
          .flex_1()
          .tooltip(this.error || this.data.message || this.label())
          .child(
            this.button(
              "dictation-toggle",
              this.label(),
              canToggle,
              (cx) => this.action(["recording", "paused"].includes(s) ? "stop" : "start", cx),
              true,
            ).when(["transcribing", "delivering"].includes(s), (el) =>
              el.loop("opacity", { from: 0.5, to: 1, period: 1200 }),
            ),
          ),
      )
      .when(["recording", "paused"].includes(s) && this.data.engine_choice === "native", (el) =>
        el
          .child(
            div()
              .text_color(this.data.level >= 98 ? t.blocked : t.muted)
              .child("▁▂▃▄▅▆▇█".slice(0, Math.min(8, 1 + Math.floor(Math.sqrt(this.data.level || 0) * 0.7)))),
          )
          .child(
            this.button(
              "pause",
              s === "paused" ? "▶" : "Ⅱ",
              !this.busy,
              (cx) => this.action(s === "paused" ? "resume" : "pause", cx),
              true,
            ),
          ),
      )
      .when(active.includes(s) && !["updating", "sending"].includes(s), (el) =>
        el.child(
          this.button("dictation-cancel", "×", !this.busy, (cx) => this.action("cancel", cx), true).tooltip(
            this.text("Cancelar", "Cancel"),
          ),
        ),
      )
      .child(
        this.button(
          "dictation-menu",
          "⋯",
          true,
          () => openOverlay({ mod: "dictado", props: { panel: true }, kind: "popup", width: 520, height: 650 }),
          true,
        ).tooltip(this.text("Recuperar texto y ajustes", "Recover text and settings")),
      );
  }
}
