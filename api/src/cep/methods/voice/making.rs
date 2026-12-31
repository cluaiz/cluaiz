//! Runs the functions a background job has to make things (`voice::job_tools`). Each one goes through
//! the CEP methods as the person who started the job, in the chat and the project of the job.
use super::access;
use crate::{
    cep::CallCtx,
    handlers::chat::{authorize::APPROVAL_TIMEOUT_SECS, turn_tools::{Check, TurnTools}},
    voice::{job_tools::*, policy, session::Owner},
};
use cluaiz_cep::{approval::params_digest, envelope, error as code, ApprovalStore, Call, CepError, TaskStore};
use serde_json::{json, Map, Value};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, MutexGuard,
    },
    time::Duration,
};

/// The longest one question for the result of a draft waits; it is asked again until the draft ends
const POLL_MS: u64 = 30_000;
/// Two jobs of a chat never make the same agent at the same time: the second one sees the first one's
static AGENTS: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

struct Maker {
    ctx: CallCtx,
    call: Call,
    owner: Owner,
    model: String,
    /// The guide was given in this turn: it is long, and the conversation still has it
    guided: AtomicBool,
    desk: Mutex<Desk>,
}
/// What a job has written and made
#[derive(Default)]
struct Desk {
    /// The last valid draft, which is the only one that can be saved
    draft: Option<Arc<Drafted>>,
    /// Something was made in this job
    made: bool,
    /// The model began something, or tried it, and it is not made
    open: bool,
    /// The model has to correct its last call
    corrects: bool,
    /// The problems it was told last, and how often in a row
    told: (Vec<Value>, usize),
}
/// A valid automation. The user is shown this text and these permissions, and exactly these are saved
struct Drafted {
    id: String,
    name: String,
    text: String,
    permissions: Value,
}
impl Desk {
    fn wanted(&self, id: &str) -> Result<Arc<Drafted>, String> {
        match &self.draft {
            Some(d) if d.id == id.trim() => Ok(d.clone()),
            Some(d) => Err(failed("Not saved: this is not the last draft of this job", json!({"last_draft":{"draft":d.id,"name":d.name}}))),
            None => Err(failed("Not saved: this job has no draft of this id. Write it with draft_automation first", json!({}))),
        }
    }
}
/// How the makings of a job ended
pub struct Made(Arc<Maker>);
impl Made {
    /// The end of the job with what the model may have left out. A job that began to make something and made
    /// nothing has not done what it was asked for, whatever its text says
    pub fn end(&self, ended: Result<String, CepError>) -> Result<String, CepError> {
        let text = ended?;
        let desk = self.0.desk();
        match (&desk.draft, desk.open, desk.made) {
            (_, true, false) => Err(CepError::conflict("nothing_made", "The job could not make what was asked for")),
            (_, true, true) => Ok(format!("{text}\n\n(The last thing it tried to make was not made.)")),
            (Some(d), ..) => Ok(format!("{text}\n\n(The automation \"{}\" was written but not saved.)", d.name)),
            _ => Ok(text),
        }
    }
}

/// The functions of a job that answers with `model`, and what came of them. `call` is the call that started it.
pub async fn functions(ctx: &CallCtx, call: &Call, owner: &Owner, model: &str) -> (TurnTools, Made) {
    let registry = ctx.state.cep.registry();
    let allowed = |name: &str| {
        registry.get(name).is_some_and(|m| {
            call.principal.allow(m.meta.scope, m.meta.owner_only).is_ok() && call.principal.allows_method(name)
        })
    };
    let maker = Arc::new(Maker {
        ctx: ctx.clone(),
        call: call.clone(),
        owner: owner.clone(),
        model: model.to_owned(),
        guided: AtomicBool::new(false),
        desk: Mutex::default(),
    });
    // The grammar of an installed model follows it, so a step has the right form from the start. A provider's
    // own writer does that, and some providers refuse such a schema
    let flow = match maker.on_a_provider() {
        true => None,
        false => maker.invoke("automations.schema", json!({"short":true}), None).await.ok().map(|s| s["schema"].clone()),
    };
    let (checker, shower, thinker, made) = (maker.clone(), maker.clone(), maker.clone(), Made(maker.clone()));
    let effort = cluaiz_core::Settings::current().voice.correct_effort;
    let tools = TurnTools {
        schemas: schemas(allowed, flow),
        only: false,
        asks,
        check: Some(Check {
            refuses: Box::new(move |function, arguments| {
                let maker = checker.clone();
                Box::pin(async move {
                    let refused = maker.refuses(&function, arguments).await.err();
                    let mut desk = maker.desk();
                    desk.corrects = refused.is_some();
                    desk.open |= refused.is_some() && desk.draft.is_none();
                    drop(desk);
                    refused
                })
            }),
            shown: Box::new(move |function, given| shower.shown(function, given)),
            effort: Box::new(move || thinker.desk().corrects.then_some(effort)),
        }),
        run: Box::new(move |function, arguments| {
            let maker = maker.clone();
            Box::pin(async move {
                let done = maker.run(&function, arguments).await;
                let mut desk = maker.desk();
                desk.corrects = done.is_err();
                // A draft that was not saved is still there, and the end of the job tells of it
                desk.open |= done.is_err() && (function != SAVE || desk.draft.is_none());
                drop(desk);
                done.unwrap_or_else(|told| told)
            })
        }),
    };
    (tools, made)
}

/// Stops the task of a draft when its job is stopped
struct StopDraft<'a> {
    tasks: &'a TaskStore,
    principal: &'a str,
    id: &'a str,
}
impl Drop for StopDraft<'_> {
    fn drop(&mut self) {
        // An ended task answers with an error, and there is nothing to stop
        let _ = self.tasks.cancel(self.principal, self.id);
    }
}
/// Takes a question back that nobody waits for any more
struct Forget<'a>(&'a ApprovalStore, &'a str);
impl Drop for Forget<'_> {
    fn drop(&mut self) {
        self.0.forget(self.1);
    }
}

/// What the model is told of an error. `data` can name folders of this machine, so only the message goes on
fn told(error: CepError) -> String {
    failed(&error.message, json!({}))
}
fn object(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

impl Maker {
    fn desk(&self) -> MutexGuard<'_, Desk> {
        self.desk.lock().unwrap_or_else(|e| e.into_inner())
    }
    /// The user sees the automation an id stands for
    fn shown(&self, function: &str, given: &Value) -> Option<Value> {
        let draft = self.desk().wanted(given["draft"].as_str().filter(|_| function == SAVE)?).ok()?;
        Some(json!({"name": draft.name, "flow": draft.text, "permissions": draft.permissions}))
    }
    /// `Err` is an answer too: it tells the model that nothing was done and why
    async fn run(&self, function: &str, given: Value) -> Result<String, String> {
        // The chat may have been moved, shared or closed since the job started
        access::refresh(&self.call, &self.owner, &policy::WORK).await.map_err(told)?;
        match function {
            DRAFT => self.draft(arguments(DRAFT, given)?).await,
            SAVE => self.save(arguments(SAVE, given)?).await,
            AGENT => self.agent(arguments(AGENT, given)?).await,
            other => Err(failed(&format!("There is no function '{other}'"), json!({}))),
        }
    }
    async fn invoke(&self, method: &str, params: Value, approval: Option<String>) -> Result<Value, CepError> {
        // Only `save_with_approval` asks the user here, and it asks with the whole text
        let meta = envelope::Meta { approval, stop_with_caller: true, asks_itself: method == "automations.save", ..Default::default() };
        let principal = self.call.principal.clone();
        self.ctx.state.cep.invoke(self.ctx.clone(), principal, method, object(params), meta).await
    }
    /// `params` for the project of the chat; without one the methods use the current folder
    fn in_project(&self, mut params: Value) -> Value {
        if let Some(project) = &self.owner.project {
            params["project"] = json!(project);
        }
        params
    }

    async fn draft(&self, p: Draft) -> Result<String, String> {
        let request = p.request.as_deref().map(str::trim).filter(|r| !r.is_empty());
        let flow = p.flow.filter(|f| !f.is_null() && !text_of(f).is_empty());
        match (request, flow) {
            (None, None) => Err(failed("Send `request` with what the automation should do", json!({}))),
            (None, Some(flow)) => self.check(&flow).await,
            // The writer of `automations.draft` is a turn of its own. On an installed model it would take
            // the slot that is kept for the call, so there the job writes the text itself
            (Some(_), None) if !self.on_a_provider() => {
                let next = "Write the automation yourself as `guide` says, and call draft_automation with it as the object `flow`";
                self.desk().open = true;
                Ok(json!({"valid": false, "next": next, "guide": self.guide().await}).to_string())
            }
            (Some(_), Some(flow)) if !self.on_a_provider() => self.check(&flow).await,
            (Some(request), flow) => self.write(request, flow.as_ref()).await,
        }
    }
    fn on_a_provider(&self) -> bool {
        crate::providers::target_for_model(Some(&self.model)).is_some()
    }
    async fn write(&self, request: &str, flow: Option<&Value>) -> Result<String, String> {
        // Its test run would read the user's files before anybody agreed to that
        let mut params = json!({"request": request, "model": self.model, "test": false, "format": "yaml"});
        if let Some(flow) = flow {
            match serde_yaml::from_str::<Value>(&text_of(flow)) {
                Ok(automation @ Value::Object(_)) => params["automation"] = automation,
                // The check names the line that cannot be read
                _ => return self.check(flow).await,
            }
        }
        let started = self.invoke("automations.draft", self.in_project(params), None).await.map_err(told)?;
        let id = started["task"]["task_id"].as_str().unwrap_or_default();
        let (tasks, principal) = (&self.call.shared.tasks, &self.call.principal.id);
        let _stop = StopDraft { tasks, principal, id };
        let written = loop {
            match tasks.result(principal, id, POLL_MS).await {
                Err(e) if e.code == code::TIMEOUT => continue,
                other => break other,
            }
        };
        match written {
            Ok(d) => {
                let (text, explained) = (d["text"].as_str().unwrap_or_default(), &d["explanation"]);
                let mut answer = json!({"flow": text, "summary": explained["summary"], "starts": explained["triggers"]});
                if d["missing"].as_array().is_some_and(|m| !m.is_empty()) {
                    answer["not_installed"] = d["missing"].clone();
                    let message = "It needs what `not_installed` names, so it cannot be saved. Tell the user, or ask for one without it";
                    return Err(failed(message, answer));
                }
                self.keep(text.to_owned(), d["permissions_needed"].clone(), answer).await
            }
            Err(e) if e.kind() == Some("draft_failed") => {
                let data = e.data.clone().unwrap_or_default();
                let flow = match data.get("automation") {
                    Some(automation) => serde_yaml::to_string(automation).unwrap_or_default(),
                    None => data["text"].as_str().unwrap_or_default().to_owned(),
                };
                Err(self.to_repair(&e.message, &data, Some(flow)).await)
            }
            Err(e) => Err(told(e)),
        }
    }
    async fn check(&self, flow: &Value) -> Result<String, String> {
        let text = text_of(flow);
        let params = self.in_project(json!({"text": text, "format": format(&text)}));
        let mut report = self.invoke("automations.validate", params, None).await.map_err(told)?;
        if report["valid"] != true {
            for problem in report["problems"].as_array_mut().into_iter().flatten() {
                match (flow, near(&text, problem["message"].as_str().unwrap_or_default())) {
                    (Value::String(_), Some(near)) => problem["near"] = json!(near),
                    // The model wrote an object and has never seen the lines of its text
                    _ => problem["line"] = Value::Null,
                }
            }
            return Err(self.to_repair("The automation has problems", &report, None).await);
        }
        self.keep(text, report["permissions_needed"].clone(), json!({})).await
    }
    /// Keeps a valid automation as the draft of this job, unless its name is taken: then it could not be saved
    async fn keep(&self, text: String, permissions: Value, mut answer: Value) -> Result<String, String> {
        let name = serde_yaml::from_str::<Value>(&text).ok().and_then(|a| a["name"].as_str().map(str::to_owned)).unwrap_or_default();
        self.name_is_free(&name).await?;
        let id = uuid::Uuid::new_v4().simple().to_string()[..6].to_owned();
        answer["valid"] = json!(true);
        answer["saved"] = json!(false);
        answer["draft"] = json!(id);
        answer["name"] = json!(name);
        answer["permissions"] = permissions.clone();
        answer["next"] = json!("It is not saved yet. When the order is to make or save it, call save_automation with this `draft` now: that shows it to the user and asks for their yes");
        let mut desk = self.desk();
        desk.draft = Some(Arc::new(Drafted { id, name, text, permissions }));
        desk.told = Default::default();
        desk.open = false;
        Ok(answer.to_string())
    }
    async fn name_is_free(&self, name: &str) -> Result<(), String> {
        match self.invoke("automations.get", self.in_project(json!({"name": name})), None).await {
            Ok(_) => Err(exists()),
            // The method that saves tells of everything else
            Err(_) => Ok(()),
        }
    }
    /// What the model needs to correct the text: the places, the text when it has not seen it, and how
    /// an automation is written
    async fn to_repair(&self, message: &str, report: &Value, flow: Option<String>) -> String {
        let problems = problems(report);
        let times = {
            let told = &mut self.desk().told;
            told.1 = if told.0 == problems { told.1 + 1 } else { 1 };
            told.0 = problems.clone();
            told.1
        };
        let next = match times {
            1 => "Correct only these places and call draft_automation again with the whole automation as the object `flow`",
            2 => "This is the same problem as before. Write this place like `example`, and leave out what is not needed",
            _ => "It is the same problem again. Stop here and tell the user what could not be written",
        };
        let place = problems.first().and_then(|p| p["path"].as_str()).unwrap_or_default();
        let mut more = json!({"valid": false, "problems": problems, "example": example(place), "next": next});
        if let Some(flow) = flow {
            more["flow"] = json!(flow);
        }
        if let Some(guide) = self.guide().await {
            more["guide"] = guide;
        }
        failed(message, more)
    }
    /// How an automation is written, with what is installed here: the text `automations.draft` gives its
    /// own writer. Only for a job that needs it, and once in a turn.
    async fn guide(&self) -> Option<Value> {
        if self.guided.swap(true, Ordering::AcqRel) {
            return None;
        }
        let params = json!({"guide": true, "schemas": false, "catalog": false});
        self.invoke("automations.nodes", params, None).await.ok().map(|n| n["guide"].clone())
    }

    /// What the model must correct before the user is asked. `run` and the methods check all of it again
    async fn refuses(&self, function: &str, given: Value) -> Result<(), String> {
        access::refresh(&self.call, &self.owner, &policy::WORK).await.map_err(told)?;
        if function != SAVE {
            return Ok(());
        }
        let p: Save = arguments(SAVE, given)?;
        let draft = self.desk().wanted(&p.draft)?;
        self.name_is_free(&draft.name).await
    }
    async fn save(&self, p: Save) -> Result<String, String> {
        let draft = self.desk().wanted(&p.draft)?;
        let (flow, shown) = (draft.text.as_str(), &draft.permissions);
        // Never `overwrite`: the method refuses a name that exists
        let mut params = self.in_project(json!({"text": flow, "format": format(flow), "enable": false}));
        let mut saved = self.invoke("automations.save", params.clone(), None).await;
        if let Some(e) = saved.as_ref().err().filter(|e| e.kind() == Some("permissions_unconfirmed")) {
            let data = e.data.clone().unwrap_or_default();
            let needed = data["permissions_needed"].clone();
            // Only the user agrees to a link: with its place in the text they see what they agree to
            if data["folders_lead_to"].as_object().is_some_and(|l| !l.is_empty()) {
                let message = "Not saved: these paths lead to other places than they say. Write the place each one leads to in the text instead, and check it with draft_automation";
                return Err(failed(message, json!({"links": data["folders_lead_to"]})));
            }
            // The user agreed to what the card showed, so nothing else is confirmed for them
            if !same_permissions(shown, &needed) {
                return Err(other_permissions(&needed));
            }
            params["permissions_confirmed"] = json!(true);
            saved = self.invoke("automations.save", params.clone(), None).await;
        }
        if let Some(e) = saved.as_ref().err().filter(|e| e.code == code::APPROVAL_REQUIRED) {
            let what = e.data.as_ref().and_then(|d| d["target"].as_str()).unwrap_or_default().to_owned();
            saved = self.save_with_approval(&what, params, flow).await;
        }
        match saved {
            Ok(done) => {
                let mut desk = self.desk();
                desk.made = true;
                desk.draft = None;
                Ok(saved_answer(&done))
            }
            Err(e) if e.kind() == Some("invalid_automation") => {
                let report = e.data.clone().unwrap_or_default();
                Err(self.to_repair("Not saved: the automation has problems", &report, None).await)
            }
            Err(e) if e.kind() == Some("automation_exists") => Err(exists()),
            Err(e) => Err(told(e)),
        }
    }
    /// A caller who is not the user of this machine needs the approval of that user for this exact call.
    /// The method says what it needs a yes for, with the permissions and where links lead (`what`). The user is
    /// asked once, with the whole text too.
    async fn save_with_approval(&self, what: &str, params: Value, flow: &str) -> Result<Value, CepError> {
        let approvals = &self.call.shared.approvals;
        let text = format!("Save a new automation: {what}\n\n{flow}");
        let approval = approvals.request(&self.call.principal.id, "automations.save", params_digest(&params), &text);
        let _forget = Forget(approvals, &approval.id);
        let answer = tokio::time::timeout(Duration::from_secs(APPROVAL_TIMEOUT_SECS), approvals.wait(&approval.id)).await;
        let refused = |message: String| Err(CepError::new(code::APPROVAL_REQUIRED, message, None));
        match answer {
            Ok(Ok(d)) if d.approved => self.invoke("automations.save", params, Some(approval.id.clone())).await,
            Ok(Ok(d)) => refused(format!("Not saved: the user refused. {}", d.feedback.unwrap_or_default())),
            _ => refused("Not saved: nobody answered the approval".into()),
        }
    }

    async fn agent(&self, p: Agent) -> Result<String, String> {
        let _one = AGENTS.lock().await;
        let chat = &self.owner.chat;
        match self.invoke("agents.get", json!({"session_id": chat, "name": p.name}), None).await {
            Ok(_) => {
                let message = "Not made: this chat has an agent of this name, and it was left as it is. Use another `name`, or ask the user";
                return Err(failed(message, json!({})));
            }
            Err(e) if e.kind() == Some("agent_not_found") => {}
            Err(e) => return Err(told(e)),
        }
        let params = json!({"session_id": chat, "name": p.name, "description": p.description, "instructions": p.instructions});
        let made = self.invoke("agents.set", params, None).await.map_err(told)?;
        let mut desk = self.desk();
        (desk.made, desk.open) = (true, false);
        let next = "It is in this chat and has not worked yet";
        Ok(json!({"created": true, "name": made["name"], "description": made["description"], "next": next}).to_string())
    }
}

fn other_permissions(needed: &Value) -> String {
    let message = "Not saved: this automation needs other permissions now than when it was written. Call draft_automation with it again";
    failed(message, json!({"permissions": needed}))
}
fn exists() -> String {
    let message = "Not saved: this project has an automation of this name, and it was left as it is. Use another `name` in the text, or ask the user";
    failed(message, json!({}))
}
/// What was saved, that it does not start by itself, and how it is run
fn saved_answer(done: &Value) -> String {
    let automation = &done["automation"];
    let name = automation["name"].as_str().unwrap_or_default();
    let kinds = automation["triggers"].as_array().into_iter().flatten().filter_map(|t| t["kind"].as_str());
    let kinds: Vec<_> = kinds.filter(|k| *k != "manual").collect();
    let triggers = match kinds.is_empty() {
        true => "It has none, so it runs only by hand".to_owned(),
        false => format!("Off ({}): it does not start by itself until the user turns it on in the App, or with `cluaiz automation enable {name}`", kinds.join(", ")),
    };
    let run = format!("It has not run yet. The user runs it by hand from the automations of this project in the App, or with `cluaiz automation run {name}`");
    json!({"saved": true, "name": name, "enabled": automation["enabled"], "permissions": done["permissions"], "triggers": triggers, "how_to_run": run}).to_string()
}
