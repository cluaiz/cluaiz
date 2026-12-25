use super::{
    super::sessions,
    access::*,
    hands,
    hearing::Hearing,
    hub::Lane,
    media,
    models::{Models, Settings},
    recheck,
    report::{self, Telling},
    say,
    work::{self, Desk},
};
use crate::{
    handlers::chat::{
        self,
        given::{turn_text, GivenOut, TurnText},
        types::{ExternalChatRequest, ExternalMessage, MessageContent},
    },
    voice::{
        call::{Call as Live, Transcript},
        certainty::{garbled, speechless},
        failure::{from_chat, report, Role},
        leases::Lease,
        policy,
        sentences::{Piece, Sentences},
        session::{Owner, Turn},
        spoken::{opening, spoken},
        unsaid::Question,
    },
};
use axum::{extract::State, http::StatusCode, response::Response, Json};
use cluaiz_cep::{Call, CepError};
use cluaiz_core::prompts;
use serde_json::{json, Value};
use std::{
    future::Future,
    panic::{catch_unwind, AssertUnwindSafe},
    pin::Pin,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    task::Poll,
};
use tokio::{
    sync::{
        mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender},
        oneshot,
        OwnedMutexGuard,
    },
    task::JoinHandle,
    time::{Duration, Instant},
};

/// Answers and calls of functions in one spoken turn
const STEPS: usize = 8;
/// The most an answer may be, as the reply of a chat and as an event
const ANSWER: usize = 1 << 20;

/// Between two events with the unfinished text of an answer
const LIVE: Duration = Duration::from_millis(80);

/// How long the voice waits for the end of the first sentence, from its first word on. After that it begins
/// with the part up to a comma, if there is one
const PATIENCE: Duration = Duration::from_millis(250);

/// The answer of one turn while it is written
#[derive(Default)]
struct Answer {
    text: String,
    /// Bytes of it that sentences have, which were given out
    given: usize,
    /// When the unfinished rest may be told again. `None`: at once
    live: Option<Instant>,
    /// Sentences handed on, and their characters
    sentences: u32,
    characters: usize,
    /// The rest is not spoken: `max_spoken_characters` is reached
    full: bool,
    /// Closes when all sound of the answer is made
    made: Option<oneshot::Receiver<()>>,
}
impl Answer {
    /// What is written after the last sentence that was given out
    fn unfinished(&self) -> &str {
        self.text.get(self.given..).unwrap_or_default()
    }
}
/// Stops the chat model when nobody waits for its answer any more
struct Stop(Arc<AtomicBool>);
impl Drop for Stop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}
type Said = (u32, String);
/// Where the sentences of an answer go
struct Out {
    /// What the chat log holds when the turn is stopped
    given: GivenOut,
    voice: UnboundedSender<Said>,
    /// A voice reads the answer
    speaks: bool,
    /// The most characters that are spoken
    max: usize,
}

/// What starts a turn
pub(super) enum Heard {
    /// With it, what was transcribed while the user talked, and the samples of the last packet
    Samples(Vec<i16>, Option<(Hearing, usize)>),
    /// Nobody spoke: a job has something to tell
    Report(Telling),
    /// Nobody spoke: the call says something that is ready
    Ready(say::Ready),
}
/// What a turn asks the chat
enum Asked {
    /// The words of the user, which wait in the call until the chat takes them
    Words,
    Report(Telling),
}
pub(super) struct Job {
    pub desk: Desk,
    pub call: Call,
    pub lease: Lease,
    pub owner: Owner,
    pub turn: Turn,
}
impl Job {
    pub async fn change<T>(
        &self,
        f: impl FnOnce(&mut Live, &mut Lane) -> Result<T, CepError>,
    ) -> Result<T, CepError> {
        let mut lock = self.desk.hub.lock().await;
        let (c, v) = lock
            .as_mut()
            .ok_or_else(missing)?
            .worker(&self.owner, &self.lease)?;
        if !c.session().accepts(&self.turn) {
            return Err(over());
        }
        f(c, v)
    }
    pub async fn run(self, heard: Heard) {
        if let Err((role, error)) = self.respond(heard).await {
            // Nothing is reported for a turn that was interrupted: `change` refuses it
            let _ = self
                .change(|c, v| {
                    v.push("voice.error", report(role, &error));
                    v.words.over();
                    report::failed(v);
                    c.finish(&self.turn);
                    v.reset();
                    Ok(())
                })
                .await;
        }
    }
    /// Listens, thinks and makes the speech within one deadline. Each sentence is made while the next is
    /// written, and played while the next is made
    async fn respond(&self, heard: Heard) -> Result<(), (Role, CepError)> {
        let settings = cluaiz_core::Settings::current().voice;
        // For the three models together; playback comes after it
        let until = Instant::now() + Duration::from_secs(settings.turn_seconds);
        let (m, asked) = match heard {
            Heard::Samples(samples, ahead) => {
                match within(until, Role::Stt, self.listen(samples, ahead)).await? {
                    Some(m) => (m, Asked::Words),
                    None => return Ok(()),
                }
            }
            Heard::Report(telling) => {
                let models = self.change(|_, v| Ok(v.models.clone())).await;
                (models.map_err(|e| (Role::Chat, e))?, Asked::Report(telling))
            }
            Heard::Ready(ready) => return self.say(ready).await.map_err(|e| (Role::Tts, e)),
        };
        let (speech, parts) = media::Speech::new();
        let making = async {
            // Closes at the end of this block: what was made is played, and then the call listens
            let speech = speech;
            let (_made, made) = oneshot::channel();
            let mut a = Answer { made: Some(made), ..Answer::default() };
            let (voice, sentences) = unbounded_channel();
            let max = settings.max_spoken_characters;
            let (wrote, spoke) = tokio::join!(
                self.write(&m, asked, &mut a, (voice, max), until),
                within(until, Role::Tts, self.speak(&m, sentences, &speech)),
            );
            let (role, error) = match (wrote, spoke) {
                (Err(failed), _) if !speech.began() => return Err(failed),
                (Err(failed), _) | (Ok(()), Err(failed)) => failed,
                _ if !m.speak => return Ok(Some(silent("unsupported_language"))),
                _ if a.characters == 0 => return Ok(Some(silent("nothing_to_speak"))),
                _ if a.full => {
                    let (spoken, all) = (a.characters, length(&a.text));
                    let body =
                        json!({"reason":"too_long","spoken_characters":spoken,"characters":all});
                    let told = self.tell("voice.shortened", body).await;
                    return told.map(|()| None).map_err(|e| (Role::Tts, e));
                }
                _ => return Ok(None),
            };
            let mut why = report(role, &error);
            if speech.began() {
                why["spoken_ms"] = json!(speech.ms());
                // The parts of a voice do not say which words they hold
                why["spoken_characters"] = Value::Null;
                why["characters"] = json!(length(&a.text));
                self.tell("voice.shortened", why.clone())
                    .await
                    .map_err(|e| (role, e))?;
            }
            Ok(Some(why))
        };
        let playing = async {
            let played = guarded(self.stream(parts)).await;
            played.map_err(|e| (Role::Tts, e))
        };
        // A client that left or interrupted ends both
        let (silent, played) = tokio::try_join!(making, playing)?;
        // The written answer is there: a voice that made nothing does not fail the turn
        let Some(why) = silent.filter(|_| !played) else {
            return Ok(());
        };
        self.change(|c, v| {
            v.push("voice.text_only", why);
            v.telling = None;
            c.finish(&self.turn);
            v.reset();
            Ok(())
        })
        .await
        .map_err(|e| (Role::Tts, e))
    }
    /// Plays words that were made before the turn began
    async fn say(&self, ready: say::Ready) -> Result<(), CepError> {
        let (to, parts) = unbounded_channel();
        for part in ready.parts {
            let _ = to.send(part);
        }
        drop(to);
        let (kind, text, said) = (ready.kind, ready.text, ready.spoken);
        self.change(|_, v| {
            v.echo.says(1, &said);
            v.push("answer.delta", json!({"sentence":1,"text":text,"spoken":said}));
            v.push("answer.final", json!({ "text": text }));
            v.said.push(say::Said { kind, text });
            Ok(())
        })
        .await?;
        self.stream(parts).await.map(drop)
    }
    async fn tell(&self, kind: &str, body: Value) -> Result<(), CepError> {
        self.change(|_, v| {
            v.push(kind, body);
            Ok(())
        })
        .await
    }
    /// Lets the model write the answer and tells the client the whole of it. After a failure that is
    /// what was written until then, as in the chat. After an interrupt nothing is told, and the chat holds
    /// the sentences that were given out.
    async fn write(
        &self,
        m: &Models,
        asked: Asked,
        a: &mut Answer,
        (voice, max): (UnboundedSender<Said>, usize),
        until: Instant,
    ) -> Result<(), (Role, CepError)> {
        let (chat, written, given) = turn_text();
        // Dropped at the end of this function: the voice and the chat log wait for that
        let out = Out {
            given,
            voice,
            speaks: m.speak,
            max,
        };
        let answer = self.answer(m, asked, a, (chat, written), &out);
        let answer = media::until_stopped(&self.turn, answer);
        let wrote = within(until, Role::Chat, answer).await;
        let told = async {
            if !a.text.trim().is_empty() && a.text.len() < ANSWER {
                self.change(|_, v| {
                    v.forget("answer.partial");
                    v.push("answer.final", json!({"text":a.text}));
                    out.given.replace(&a.text);
                    Ok(())
                })
                .await?;
            }
            Ok(())
        };
        told.await.map_err(|e| (Role::Chat, e))?;
        wrote
    }
    /// Gives the next sentence to the client and to the voice
    async fn hand(&self, a: &mut Answer, piece: Piece, out: &Out) -> Result<(), CepError> {
        if a.full {
            return Ok(());
        }
        let mut said = piece.said;
        if a.characters + said.chars().count() > out.max {
            a.full = true;
            if a.sentences > 0 {
                return Ok(());
            }
            said = opening(&said, out.max).to_owned();
        }
        a.sentences += 1;
        a.characters += said.chars().count();
        a.given += piece.written.len();
        self.show(a.sentences, &piece.written, if out.speaks { &said } else { "" }, out).await?;
        if out.speaks {
            // A voice that failed takes no more; the answer goes on as text
            let _ = out.voice.send((a.sentences, said));
        }
        Ok(())
    }
    /// The client and the chat log get the same text or, when the turn is over, neither gets it
    async fn show(&self, sentence: u32, text: &str, said: &str, out: &Out) -> Result<(), CepError> {
        self.change(|_, v| {
            v.forget("answer.partial");
            if !said.is_empty() {
                v.echo.says(sentence, said);
            }
            v.push("answer.delta", json!({"sentence":sentence,"text":text,"spoken":said}));
            out.given.add(text);
            Ok(())
        })
        .await
    }
    /// The text after the last sentence, as far as the model has written it
    async fn show_unfinished(&self, a: &mut Answer) -> Result<(), CepError> {
        a.live = Some(Instant::now() + LIVE);
        if a.unfinished().trim().is_empty() {
            return Ok(());
        }
        let body = json!({"after":a.sentences,"text":a.unfinished()});
        self.change(|_, v| {
            v.push_latest("answer.partial", body);
            Ok(())
        })
        .await
    }
    async fn listen(&self, samples: Vec<i16>, ahead: Option<(Hearing, usize)>) -> Result<Option<Models>, CepError> {
        let t = &self.turn;
        refresh(&self.call, &self.owner, &policy::CALL).await?;
        let m = self.change(|_, v| Ok(v.models.clone())).await?;
        let read = async {
            if let Some((ahead, last)) = ahead {
                if let Some(text) = ahead.transcript(&samples, last).await {
                    return Ok(text);
                }
            }
            let input = media::encode(samples.clone()).await?;
            media::recognize(&self.desk.ctx, &self.call, &m, input, None).await
        };
        let text = media::until_stopped(t, read).await?;
        let sounding = self.change(|_, v| Ok(std::mem::take(&mut v.sounding))).await?;
        // Compared outside the lock: it takes a few milliseconds for a minute of speech
        let nothing = if speechless(&samples, &text) {
            Some("no_speech")
        } else {
            sounding.holds(&text).then_some("echo")
        };
        let unsure = nothing.is_some() || garbled(&samples, &text);
        let clear = self
            .change(|c, v| {
                v.forget("transcript.partial");
                if unsure && v.words.waits() {
                    // A cough stopped the turn before: its question is still to be answered
                    v.check.cancel();
                    c.transcript(t, "?", true, false);
                    v.words.over();
                    return Ok(true);
                }
                if !matches!(c.transcript(t, &text, true, unsure), Transcript::Chat(_)) {
                    match nothing {
                        Some(reason) => {
                            v.check.go_on();
                            v.push("voice.ignored", json!({ "reason": reason }));
                        }
                        None => {
                            v.check.cancel();
                            v.push("voice.repeat", Value::Null);
                        }
                    }
                    v.words.over();
                    v.reset();
                    return Ok(false);
                }
                v.check.cancel();
                v.push("transcript.final", json!({"text":text}));
                v.words.said(&text);
                v.news.heard_user();
                Ok(true)
            })
            .await?;
        Ok(clear.then_some(m))
    }
    async fn answer(
        &self,
        m: &Models,
        asked: Asked,
        a: &mut Answer,
        (chat, written): (TurnText, UnboundedReceiver<Option<String>>),
        out: &Out,
    ) -> Result<(), CepError> {
        let t = &self.turn;
        refresh(&self.call, &self.owner, &policy::CALL).await?;
        if t.cancelled() {
            return Err(over());
        }
        let words = matches!(asked, Asked::Words);
        let seen = Arc::<hands::Seen>::default();
        let mut req = request(&self.desk, &self.call, &self.owner, m, words, &seen).await?;
        let works = words && req.turn_tools.is_some();
        // Not the flag of the turn: at the deadline the chat model stops and the speech is still played
        let stop = Stop(Arc::default());
        req.turn_cancel = Some(stop.0.clone());
        req.turn = cluaiz_core::chat::Turn::Spoken;
        // Work the model gives out in plain text, in a turn the user asked for, is given out
        let made: &[&str] = if works { &["start_job"] } else { &[] };
        req.turn_text = Some(chat.knowing(hands::names(&req), made));
        req.caller_user = Some(sessions::user_of(&self.call));
        // One question of a call at a time: a stopped one is still written to the chat, and the next
        // must find it there
        let log = self.change(|_, v| Ok(v.log.clone())).await?;
        let turn = log.lock_owned().await;
        // What the call said by itself stands before this question
        let before = self.change(|_, v| Ok(std::mem::take(&mut v.said))).await?;
        say::log(&self.owner.chat, before, &m.settings.chat).await;
        let question = self.change(|_, v| Ok(words.then(|| v.words.take()))).await?;
        if works {
            req.turn_note = hands::standing(&self.owner.chat, &sessions::user_of(&self.call));
        }
        let said_now = question.as_ref().map(|q| q.text.clone());
        if let Some(said) = &said_now {
            let _ = seen.said.set(said.clone());
        }
        let after: After = match asked {
            Asked::Report(telling) => {
                req.messages = vec![telling.message];
                After::Report(telling.after)
            }
            Asked::Words => {
                let question = question.ok_or_else(over)?;
                req.messages = vec![said(&question.text)];
                After::Words(question)
            }
        };
        let asked = self.ask(req, after, (turn, stop.0.clone()));
        let mut s = Sentences::default();
        let mut writing = Writing {
            written,
            asked,
            reply: None,
        };
        // Text the client has not seen, because the last event with it is not long ago
        let mut unseen = false;
        // When the voice begins with a part of the first sentence, because the whole one takes long
        let mut begin: Option<Instant> = None;
        loop {
            let more = tokio::select! {
                biased;
                more = writing.next() => more,
                _ = tokio::time::sleep_until(begin.unwrap_or_else(Instant::now)), if a.sentences == 0 && begin.is_some_and(|at| at > Instant::now()) => Some(String::new()),
                _ = tokio::time::sleep_until(a.live.unwrap_or_else(Instant::now)), if unseen => {
                    self.show_unfinished(a).await?;
                    unseen = false;
                    continue;
                }
            };
            let Some(more) = more else { break };
            unseen |= !more.is_empty();
            a.text.push_str(&more);
            if !a.text.is_empty() {
                begin.get_or_insert(Instant::now() + PATIENCE);
            }
            if !a.full {
                let mut pieces = s.push(&more);
                if a.sentences == 0 && pieces.is_empty() && begin.is_some_and(|at| at <= Instant::now()) {
                    pieces = s.clause();
                }
                for piece in pieces {
                    self.hand(a, piece, out).await?;
                    // The rest follows its sentence at once
                    a.live = None;
                }
            }
        }
        if writing.reply.is_none() {
            if a.text.len() >= ANSWER {
                // Too long for an event, but the chat can hold it
                out.given.whole();
                return Err(too_long());
            }
            // The model wrote its answer to the end, and the chat waits with its log for the last sentence
            for piece in s.finish() {
                self.hand(a, piece, out).await?;
            }
            let rest = s.rest();
            if !a.full && !rest.is_empty() {
                // Nothing of it is spoken, but the deltas together are the whole answer
                a.sentences += 1;
                a.given += rest.len();
                self.show(a.sentences, &rest, "", out).await?;
            }
            out.given.whole();
        }
        let response = writing.reply().await.ok().ok_or_else(broken)?;
        let status = response.status();
        let bytes = axum::body::to_bytes(response.into_body(), ANSWER)
            .await
            .map_err(|_| too_long())?;
        let result: Value = serde_json::from_slice(&bytes).unwrap_or_default();
        if !status.is_success() {
            return Err(from_chat(status.as_u16(), &result));
        }
        let answer = result["choices"][0]["message"]["content"]
            .as_str()
            .filter(|a| !a.trim().is_empty())
            .ok_or_else(|| no_answer(&result))?;
        a.text = answer.to_owned();
        let promised = works && !seen.used.load(Ordering::Acquire) && !recheck::asks(answer);
        let settings = cluaiz_core::Settings::current();
        // With one slot no job can start, and the check would throw the talk out of it
        let room = m.cloud || policy::background(settings.serving.slots).is_ok();
        if let Some(made) = a.made.take().filter(|_| promised && room && settings.voice.check_promises) {
            let stand = self.change(|_, v| Ok(v.check.begin())).await?;
            let (desk, call, owner, lease) = (self.desk.clone(), self.call.clone(), self.owner.clone(), self.lease.clone());
            let question = said_now.unwrap_or_default();
            tokio::spawn(recheck::Turn { desk, call, owner, lease, models: m.clone(), question, stand, made }.run());
        }
        Ok(())
    }
    /// Asks the chat in a task of its own: when this turn stops waiting, the chat turn still ends in order.
    /// `turn` is the log of the chat, and it is let go when the log is right
    fn ask(&self, req: ExternalChatRequest, after: After, (turn, stop): (OwnedMutexGuard<()>, Arc<AtomicBool>)) -> JoinHandle<Response> {
        let (desk, owner, lease) = (self.desk.clone(), self.owner.clone(), self.lease.clone());
        tokio::spawn(async move {
            let _turn = turn;
            let reply = Box::pin(chat::chat_completions(State(desk.ctx.state.clone()), Json(req))).await;
            match after {
                After::Report(after) => after.await,
                // Stopped while it waited for the model: the chat has not written the question
                After::Words(question) if reply.status() == StatusCode::TOO_MANY_REQUESTS && stop.load(Ordering::Acquire) => {
                    let mut lock = desk.hub.lock().await;
                    if let Some(Ok((_, v))) = lock.as_mut().map(|pool| pool.worker(&owner, &lease)) {
                        v.words.put_back(question);
                    }
                }
                After::Words(_) => {}
            }
            reply
        })
    }
    /// Makes the sentences one after the other, until `sentences` closes
    async fn speak(
        &self,
        m: &Models,
        mut sentences: UnboundedReceiver<Said>,
        speech: &media::Speech,
    ) -> Result<(), CepError> {
        while let Some(said) = sentences.recv().await {
            refresh(&self.call, &self.owner, &policy::CALL).await?;
            media::speak(&self.desk.ctx, &self.call, &self.turn, m, said, speech).await?;
        }
        Ok(())
    }
}
/// The chat turn, without its message. The user's words may start jobs; a report starts nothing, and how to
/// tell it stands in front of it
pub(super) async fn request(desk: &Desk, call: &Call, owner: &Owner, m: &Models, words: bool, seen: &Arc<hands::Seen>) -> Result<ExternalChatRequest, CepError> {
    let s = &m.settings;
    let org = org_voice(&owner.organization).await;
    let (think_mode, effort) = cluaiz_core::Settings::current().voice.thinking(&org);
    let mut req: ExternalChatRequest = serde_json::from_value(json!({
        "model":s.chat,"session_id":owner.chat,"history":"engine","storage":"engine",
        "messages":[],"tool_search":false,"stream":false,
        "think_mode":think_mode,"reasoning_effort":effort
    }))
    .map_err(|_| CepError::internal("voice.answer"))?;
    // The same in every turn of the call: an installed model then reads only what is new in the talk
    let works = policy::allow(&call.principal, &policy::WORK).is_ok();
    // Where no job can start, the voice says so and why, and offers no function
    let room = work::room(&owner.chat, m.cloud).await;
    let mut last = String::new();
    let more = if let (true, Err(why)) = (works, &room) {
        last = prompts::text("voice.jobs_off_last");
        req.tool_choice = Some(json!("none"));
        prompts::render("voice.jobs_off", &[("reason", &why.message)])
    } else if works {
        last = prompts::text("voice.jobs_first");
        let tools = hands::Tools::installed().await;
        req.turn_tools = Some(Arc::new(hands::functions(desk, call, owner, &tools, words, seen.clone())));
        (req.parallel_tool_calls, req.max_steps) = (Some(true), Some(STEPS));
        prompts::render("voice.jobs", &[("tools", &tools.text())])
    } else {
        req.tool_choice = Some(json!("none"));
        String::new()
    };
    if !words {
        req.turn_note = Some(prompts::text("voice.report"));
    }
    // Part of this turn's system prompt, never a message: the chat log keeps only what was said
    let style = style(s);
    // What to do comes before how to talk. The other way round, a small model talks about the work and
    // does not hand it out. The last words say what comes first, a call or that no work can start: after
    // "react in a word or two" a model begins to talk, and then makes no call or promises one
    req.turn_instruction = Some(format!("{more}\n{style}\n{last}").trim().to_owned());
    Ok(req)
}
/// What is done when the chat turn is over
enum After {
    Words(Question),
    Report(Pin<Box<dyn Future<Output = ()> + Send>>),
}
fn said(text: &str) -> ExternalMessage {
    ExternalMessage {
        role: "user".into(),
        content: MessageContent::Text(text.to_owned()),
        ..Default::default()
    }
}
/// A chat turn at work: its text while it comes, then its reply
struct Writing<F: Future> {
    written: UnboundedReceiver<Option<String>>,
    asked: F,
    reply: Option<F::Output>,
}
impl<F: Future + Unpin> Writing<F> {
    /// The next text; `None` when the answer or the turn has ended and all text before it was given
    async fn next(&mut self) -> Option<String> {
        if self.reply.is_none() {
            tokio::select! {
                biased;
                Some(more) = self.written.recv() => return more,
                reply = &mut self.asked => self.reply = Some(reply),
            }
        }
        // The turn may have sent its last text between the two looks above
        self.written.try_recv().ok().flatten()
    }
    async fn reply(self) -> F::Output {
        match self.reply {
            Some(reply) => reply,
            None => self.asked.await,
        }
    }
}
/// Characters of an answer that a voice would say
fn length(answer: &str) -> usize {
    spoken(answer).map_or(0, |s| s.chars().count())
}
/// Why an answer is only written
fn silent(reason: &str) -> Value {
    json!({"role":"tts","reason":reason,"retryable":false})
}
fn too_long() -> CepError {
    CepError::conflict("answer_too_long", "The answer is over 1 MiB")
}
/// The user gets a word about an answer that has none: the model wrote nothing, or only its thinking
fn no_answer(reply: &Value) -> CepError {
    let thought = reply["choices"][0]["message"]["reasoning_content"].as_str();
    if thought.is_some_and(|t| !t.trim().is_empty()) {
        return CepError::unavailable("only_thought", "The chat model thought and gave no answer");
    }
    CepError::unavailable("empty_answer", "The chat model gave no answer")
}
/// How the voice talks in this call
pub(super) fn style(settings: &Settings) -> String {
    settings.spoken_instruction.clone().unwrap_or_else(|| prompts::text("voice.style"))
}
fn broken() -> CepError {
    CepError::unavailable("worker_failed", "The turn stopped with an error")
}
/// A panic becomes an error of the turn. Without this the call would stay in `processing`.
pub(super) async fn guarded<T>(work: impl Future<Output = Result<T, CepError>>) -> Result<T, CepError> {
    let mut work = std::pin::pin!(work);
    std::future::poll_fn(move |cx| {
        let step = catch_unwind(AssertUnwindSafe(|| work.as_mut().poll(cx)));
        step.unwrap_or_else(|_| Poll::Ready(Err(broken())))
    })
    .await
}
async fn within<T>(
    until: Instant,
    role: Role,
    work: impl Future<Output = Result<T, CepError>>,
) -> Result<T, (Role, CepError)> {
    tokio::time::timeout_at(until, guarded(work))
        .await
        .unwrap_or_else(|_| Err(CepError::timeout("The turn took too long")))
        .map_err(|e| (role, e))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_without_words_says_why() {
        let reply = |message: Value| json!({"choices":[{"message":message}]});
        let why = |message| report(Role::Chat, &no_answer(&reply(message)));
        assert_eq!(why(json!({"content":""})), json!({"role":"chat","reason":"empty_answer","retryable":true}));
        assert_eq!(why(json!({"content":" ","reasoning_content":"The user wants"}))["reason"], "only_thought");
    }

    #[tokio::test]
    async fn text_that_comes_together_with_the_end_is_not_lost() {
        let (to, written) = unbounded_channel();
        // Sends its last text and ends between two looks at the channel
        let asked = Box::pin(async move {
            for text in ["the last ", "words"] {
                to.send(Some(text.to_owned())).unwrap();
            }
            200
        });
        let mut writing = Writing {
            written,
            asked,
            reply: None,
        };
        let mut all = String::new();
        while let Some(more) = writing.next().await {
            all.push_str(&more);
        }
        assert_eq!((all.as_str(), writing.reply), ("the last words", Some(200)));
    }
}
