//! Pannello dell'assistente: spento finché non lo si accende, e non manda nulla senza una domanda.
use futures::StreamExt as _;
use gpui_kit::assets::IconName as I;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{ActiveTheme as _, Icon, Selectable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use turbopdf_ai::{Chat, Context as Material, cited};
use turbopdf_core::Job;

use crate::commands::Cmd;
use crate::doc::Doc;
use crate::engine::{self, settings, update_settings};
use crate::form::{self, Kind, check, choice, field, info, text};
use crate::i18n::t;
use crate::workspace::Workspace;

/// Nome della voce nell'archivio credenziali; le copie di prova ne hanno una propria.
pub fn key_name() -> String {
    if std::env::var_os("TURBOPDF_CONFIG_DIR").is_some() { "turboPDF/assistente (prova)".into() } else { "turboPDF/assistente".into() }
}

#[derive(Default)]
struct Turn {
    question: String,
    answer: String,
    note: String,
    failed: bool,
}

enum Part {
    Text(String),
    End(Result<(Chat, turbopdf_ai::Answer), String>),
}

pub struct Assistant {
    doc: Entity<Doc>,
    chat: Chat,
    turns: Vec<Turn>,
    whole: bool,
    input: Entity<InputState>,
    job: Option<Job>,
    scroll: ScrollHandle,
    _sub: Subscription,
}

impl Assistant {
    pub fn new(doc: Entity<Doc>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(t("Chiedi qualcosa su questo documento", "Ask something about this document")));
        let sub = cx.subscribe_in(&input, window, |a: &mut Self, i, e: &InputEvent, window, cx| if matches!(e, InputEvent::PressEnter { .. }) && a.job.is_none() {
            let q = i.read(cx).value().trim().to_string();
            if !q.is_empty() {
                i.update(cx, |i, cx| i.set_value("", window, cx));
                a.ask(q, cx);
            }
        });
        Self { doc, chat: Chat::default(), turns: Vec::new(), whole: true, input, job: None, scroll: ScrollHandle::new(), _sub: sub }
    }
    pub fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.read(cx).focus_handle(cx)
    }
    fn ask(&mut self, question: String, cx: &mut Context<Self>) {
        let (pages, selection) = {
            let d = self.doc.read(cx);
            let now = d.current_page();
            let l: Vec<_> = d.pages.iter().enumerate().filter(|(i, _)| self.whole || *i == now).map(|(i, p)| (i + 1, p.doc, p.index)).collect();
            (l, d.selected_text())
        };
        let (pool, model, mut chat, job) = (engine::pool(cx), settings(cx).ai_model.clone(), self.chat.clone(), Job::default());
        self.job = Some(job.clone());
        self.turns.push(Turn { question: question.clone(), ..Default::default() });
        self.scroll.scroll_to_bottom();
        let (tx, mut rx) = futures::channel::mpsc::unbounded();
        // la risposta può durare minuti: un thread suo, non quelli dell'interfaccia
        std::thread::spawn(move || {
            let r = (|| {
                let key = turbopdf_win::secret::load(&key_name()).ok_or_else(|| anyhow::anyhow!(t("Manca la chiave: aprila dalle impostazioni dell'assistente.", "The key is missing: add it in the assistant settings.")))?;
                let mut l = Vec::new();
                for (n, doc, index) in pages {
                    job.check()?;
                    let p = pool.text(doc, index)?;
                    let s = p.text(0..p.chars.len());
                    if !s.trim().is_empty() { l.push((n, s)) }
                }
                anyhow::ensure!(!l.is_empty(), "{}", t("Queste pagine sono immagini, senza testo: riconoscilo prima con l'OCR.", "These pages are pictures without text: recognise it first with OCR."));
                let client = turbopdf_ai::client(&key)?;
                let a = chat.ask(&client, &model, &Material { pages: l, selection }, &question, &job, |s| { let _ = tx.unbounded_send(Part::Text(s.into())); })?;
                anyhow::Ok((chat, a))
            })();
            let r = r.map_err(|e| if e.is::<turbopdf_core::job::Cancelled>() { t("Interrotta.", "Stopped.").to_string() } else { format!("{e:#}") });
            let _ = tx.unbounded_send(Part::End(r));
        });
        cx.spawn(async move |this, cx| {
            while let Some(p) = rx.next().await {
                let r = this.update(cx, |a, cx| {
                    let Some(turn) = a.turns.last_mut() else { return };
                    match p {
                        Part::Text(s) => turn.answer += &s,
                        Part::End(Ok((chat, r))) => {
                            a.chat = chat;
                            turn.answer = r.text;
                            turn.note = format!("{} {} · {} {}{}", r.input_tokens, t("token letti", "tokens read"), r.output_tokens, t("scritti", "written"), if r.cut { t(" · risposta troncata", " · answer cut short") } else { "" });
                            a.job = None;
                        }
                        Part::End(Err(e)) => { (turn.note, turn.failed) = (e, true); a.job = None; }
                    }
                    a.scroll.scroll_to_bottom();
                    cx.notify();
                });
                if r.is_err() { break }
            }
        })
        .detach();
        cx.notify();
    }
}

impl Drop for Assistant {
    /// Chiusa la scheda, la risposta non serve più a nessuno.
    fn drop(&mut self) {
        if let Some(j) = &self.job { j.cancel() }
    }
}

impl Render for Assistant {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let th = cx.theme();
        let (muted, border, danger, card) = (th.muted_foreground, th.border, th.danger, th.muted);
        let (n, now, selected) = { let d = self.doc.read(cx); (d.pages.len(), d.current_page() + 1, d.selected_text().is_some()) };
        let busy = self.job.is_some();
        let last = self.turns.len().saturating_sub(1);
        let quick: Vec<(&'static str, String)> = vec![
            (t("Riassumi", "Summarise"), t("Riassumi in italiano queste pagine: prima l'idea centrale in due frasi, poi i punti importanti.", "Summarise these pages in English: first the main idea in two sentences, then the important points.").into()),
            (if selected { t("Spiega la selezione", "Explain selection") } else { t("Punti chiave", "Key points") }, if selected { t("Spiega in parole semplici il testo selezionato.", "Explain the selected text in simple words.") } else { t("Elenca date, scadenze, importi, obblighi e decisioni che trovi in queste pagine.", "List the dates, deadlines, amounts, obligations and decisions in these pages.") }.into()),
            (t("Traduci in italiano", "Translate to English"), format!("{} {}", if selected { t("Traduci in italiano il testo selezionato.", "Translate the selected text into English.") } else { t("Traduci in italiano queste pagine, per intero.", "Translate these pages into English, in full.") }, t("Scrivi solo la traduzione.", "Write only the translation."))),
        ];
        v_flex().size_full()
            .child(div().id("conversazione").flex_1().min_h_0().overflow_y_scroll().track_scroll(&self.scroll).child(v_flex().p_3().gap_4()
                .when(self.turns.is_empty(), |v| v.child(div().text_sm().text_color(muted).child(t("Fai una domanda o parti da qui sotto. Le risposte possono contenere errori: controlla le pagine citate.", "Ask a question or start below. Answers may contain mistakes: check the cited pages."))))
                .children(self.turns.iter().enumerate().map(|(i, x)| {
                    let pages: Vec<usize> = cited(&x.answer).into_iter().filter(|p| *p <= n).take(12).collect();
                    let copy = x.answer.clone();
                    v_flex().gap_2()
                        .child(div().px_3().py_2().rounded(px(10.)).bg(card).text_sm().child(x.question.clone()))
                        .when(!x.answer.is_empty(), |v| v.child(div().text_sm().child(x.answer.clone())))
                        .when(!pages.is_empty(), |v| v.child(h_flex().flex_wrap().gap_1().children(pages.into_iter().map(|p| {
                            let d = self.doc.clone();
                            Button::new(("pagina", i * 10_000 + p)).outline().xsmall().label(format!("{} {p}", t("p.", "p."))).on_click(move |_, _, cx| d.update(cx, |d, cx| d.jump(p - 1, None, cx)))
                        }))))
                        .when(i == last && busy, |v| v.child(h_flex().gap_2().child(Spinner::new().small()).child(div().text_xs().text_color(muted).child(if x.answer.is_empty() { t("Leggo e penso…", "Reading and thinking…") } else { t("Scrivo…", "Writing…") }))))
                        .when(!x.note.is_empty(), |v| v.child(h_flex().gap_2().child(div().flex_1().text_xs().text_color(if x.failed { danger } else { muted }).child(x.note.clone()))
                            .when(!x.failed, |h| h.child(Button::new(("copia", i)).ghost().xsmall().icon(Icon::new(I::Copy)).tooltip(t("Copia", "Copy")).on_click(move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(copy.clone())))))))
                }))))
            .child(v_flex().p_3().gap_2().border_t_1().border_color(border)
                .when(!busy, |v| v.child(h_flex().flex_wrap().gap_1().children(quick.into_iter().enumerate().map(|(i, (label, q))| Button::new(("rapida", i)).outline().xsmall().label(label).on_click(cx.listener(move |a, _, _, cx| a.ask(q.clone(), cx)))))))
                .child(h_flex().gap_1()
                    .child(Button::new("tutto").ghost().xsmall().label(format!("{} ({n})", t("Tutto il documento", "Whole document"))).selected(self.whole).on_click(cx.listener(|a, _, _, cx| { a.whole = true; cx.notify() })))
                    .child(Button::new("una").ghost().xsmall().label(format!("{} {now}", t("Pagina", "Page"))).selected(!self.whole).on_click(cx.listener(|a, _, _, cx| { a.whole = false; cx.notify() }))))
                .child(h_flex().gap_1().child(div().flex_1().child(Input::new(&self.input)))
                    .when(busy, |h| h.child(Button::new("ferma").ghost().small().icon(Icon::new(I::Square)).tooltip(t("Ferma", "Stop")).on_click(cx.listener(|a, _, _, _| if let Some(j) = &a.job { j.cancel() })))))
                .child(h_flex().gap_1().child(div().flex_1().min_w_0().text_xs().text_color(muted).child(t("Ogni domanda invia ad Anthropic il testo di queste pagine.", "Each question sends the text of these pages to Anthropic.")))
                    .when(!self.chat.is_empty() && !busy, |h| h.child(Button::new("nuova").ghost().xsmall().icon(Icon::new(I::MessageSquarePlus)).tooltip(t("Nuova conversazione", "New conversation")).on_click(cx.listener(|a, _, _, cx| { a.chat = Chat::default(); a.turns.clear(); cx.notify() }))))
                    .child(Button::new("opzioni").ghost().xsmall().icon(Icon::new(I::Settings)).tooltip(t("Impostazioni dell'assistente", "Assistant settings")).on_click(|_, window, cx| window.dispatch_action(Box::new(crate::commands::Run(Cmd::AssistantSettings)), cx)))))
    }
}

impl Workspace {
    /// Ciò che si vede finché l'assistente è spento.
    pub fn assistant_off(cx: &mut Context<Self>) -> AnyElement {
        v_flex().p_4().gap_3()
            .child(div().text_sm().child(t("L'assistente è spento.", "The assistant is off.")))
            .child(div().text_sm().text_color(cx.theme().muted_foreground).child(t("Risponde a domande sul documento, lo riassume e lo traduce con Claude, il modello di Anthropic. Serve una tua chiave. Finché è spento turboPDF non usa la rete.", "It answers questions about the document, summarises and translates it with Claude, Anthropic's model. It needs a key of your own. While it is off turboPDF does not use the network.")))
            .child(Button::new("accendi").primary().small().label(t("Accendi…", "Turn on…")).on_click(cx.listener(|w, _, window, cx| w.assistant_settings(window, cx))))
            .into_any_element()
    }
    pub fn assistant_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (on, model) = { let s = settings(cx); (s.ai_enabled, s.ai_model.clone()) };
        let has = turbopdf_win::secret::load(&key_name()).is_some();
        let ws = cx.entity();
        form::show(t("Assistente", "Assistant"), t("Salva", "Save"), vec![
            choice("", &[t("Spento: la chiave viene cancellata", "Off: the key is deleted"), t("Acceso", "On")], if on || !has { 1 } else { 0 }),
            info(t("A ogni domanda turboPDF invia ad Anthropic il testo delle pagine scelte e la domanda. Non invia il file, il suo nome o il percorso. Con questo modello Anthropic conserva le richieste per 30 giorni. Il costo va sul tuo conto Anthropic: un documento lungo costa di più.", "With each question turboPDF sends Anthropic the text of the chosen pages and the question. It does not send the file, its name or its path. With this model Anthropic keeps requests for 30 days. The cost goes to your Anthropic account: a long document costs more.")),
            check(t("Ho capito e posso condividere questi documenti", "I understand and am allowed to share these documents"), on),
            field(if has { t("Chiave (vuoto: resta quella salvata)", "Key (empty: keep the saved one)") } else { t("Chiave API, creata su platform.claude.com", "API key, created at platform.claude.com") }, Kind::Password),
            text(t("Modello", "Model"), model, "claude-opus-5-6"),
            info(t("La chiave resta nell'archivio credenziali di Windows, solo per il tuo utente.", "The key stays in the Windows credential store, for your user only.")),
        ], window, cx, move |v, _, cx| {
            let on = v.index(0) == 1;
            if on {
                if !v.on(2) { return Err(t("Per accenderlo serve la conferma.", "To turn it on, tick the confirmation.").into()) }
                let key = v.text(3);
                if key.is_empty() && !has { return Err(t("Serve una chiave.", "A key is needed.").into()) }
                if !key.is_empty() { turbopdf_win::secret::save(&key_name(), &key).map_err(|e| format!("{e:#}"))? }
            } else {
                turbopdf_win::secret::remove(&key_name()).map_err(|e| format!("{e:#}"))?;
            }
            let model = Some(v.text(4)).filter(|m| !m.is_empty()).unwrap_or_else(|| "claude-opus-5-6".into());
            update_settings(cx, |s| (s.ai_enabled, s.ai_model) = (on, model));
            ws.update(cx, |_, cx| cx.notify());
            Ok(())
        });
    }
}
