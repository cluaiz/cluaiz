//! What the voice of a call can do besides talking: give out work, look at the jobs, stop one. It gets no
//! other function, so every task goes to a job and the call goes on.
use super::{super::sessions::user_of, access::refresh, work::{self, Ask, Desk, Spoken}};
use crate::{
    handlers::chat::{turn_tools::TurnTools, ExternalChatRequest},
    voice::{board::{board, short, Colleague}, policy, session::Owner},
};
use cluaiz_cep::{Call, CepError};
use cluaiz_core::prompts;
use serde_json::{json, Value};
use std::sync::{atomic::{AtomicBool, Ordering}, Arc, Mutex, OnceLock};
/// Characters of a result that the model reads: in a list of all jobs, and in one part of one job
const LISTED: usize = 400;
const PART: usize = 6000;
/// Jobs in a list
const JOBS: usize = 12;
/// Ended jobs in the note of a turn; the reports of all stand in the chat
const ENDED: usize = 3;
/// Agents in the note of a turn, and what each did last
const AGENTS: usize = 8;
const DID: usize = 3;
/// Installed tools the voice knows by name
const TOOLS: usize = 40;
/// Characters for what the tools are for: with many tools the later ones are only named, because an installed
/// model reads all of it before the first answer
const ABOUT: usize = 600;
/// The choice for a wish that no job can fulfil: nothing starts
const NO_TOOL: &str = "nothing here";
/// What a job can do without a tool: its report is the text
const TEXT: &str = "writing";
/// The choices for how clear the wish is. With the second one nothing starts
const CLEAR: &str = "clear";
const UNCLEAR: &str = "unclear";
/// In place of an ID: somebody who is not here yet
const NEW: &str = "new";

/// What is known of one turn
#[derive(Default)]
pub(super) struct Seen {
    /// The model called a function
    pub used: AtomicBool,
    /// The words of the user
    pub said: OnceLock<String>,
    started: Mutex<Vec<Started>>,
    /// It was told that a job from before this turn is at this work already
    told: AtomicBool,
}
/// A job this turn started
struct Started {
    job: String,
    /// What it has to do
    task: String,
    /// The model gave it out again and was told so
    told: bool,
}
impl Seen {
    /// A small model that is asked how far a job is gives the same work out again, and some give it out twice in
    /// one turn. It is told so once; when it then calls again, the user may really want it twice
    fn again(&self, chat: &str, given: &Value) -> bool {
        let (task, said) = (given["task"].as_str().unwrap_or_default(), self.said.get().map_or("", String::as_str));
        let mut started = self.started.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(twice) = started.iter_mut().find(|begun| same(&begun.task, task)) {
            return !std::mem::replace(&mut twice.told, true);
        }
        let begun: Vec<_> = started.iter().map(|begun| begun.job.clone()).collect();
        board().does(chat, said, task, &begun) && !self.told.swap(true, Ordering::AcqRel)
    }
}
/// In a turn the user did not ask for (`words` false) the model sees the same functions, so that its prompt
/// begins like the one before, but none of them is run
pub(super) fn functions(desk: &Desk, call: &Call, owner: &Owner, tools: &Tools, words: bool, seen: Arc<Seen>) -> TurnTools {
    let (desk, call, owner) = (desk.clone(), call.clone(), owner.clone());
    TurnTools {
        schemas: schemas(tools),
        only: true,
        // A job asks for what it does itself
        asks: |_, _| None,
        check: None,
        run: Box::new(move |function, given| {
            seen.used.store(true, Ordering::Release);
            let (desk, call, owner, seen) = (desk.clone(), call.clone(), owner.clone(), seen.clone());
            Box::pin(async move {
                if !words {
                    return json!({"done":false,"reason":"not_now","message":"The user has asked for nothing. Tell the report now"}).to_string();
                }
                if function == "start_job" && seen.again(&owner.chat, &given) {
                    let running = standing(&owner.chat, &user_of(&call)).unwrap_or_default();
                    return json!({"done":false,"reason":"already_running","message":"A colleague is at this work already, so nothing was started. Tell the user how it stands. Only if the user wants it a second time, call again","jobs":running}).to_string();
                }
                // The chat may have been moved, shared or closed since the question
                let done = match refresh(&call, &owner, &policy::WORK).await {
                    Ok(()) => run(&desk, &call, owner, &function, &given).await,
                    Err(e) => Err(e),
                };
                if let Ok(Some(task)) = done.as_ref().map(|d| d["task_id"].as_str().filter(|_| d["started"] == true)) {
                    seen.started.lock().unwrap_or_else(|e| e.into_inner()).push(Started { job: task.to_owned(), task: given["task"].as_str().unwrap_or_default().to_owned(), told: false });
                }
                let failed = |e: CepError| json!({"done":false,"reason":e.kind(),"message":e.message});
                done.unwrap_or_else(failed).to_string()
            })
        }),
    }
}
/// The request keeps its functions and its prompt, but a call of one comes back in the reply and nothing is
/// run. `None`: it has no functions
pub(super) fn give_back(req: &mut ExternalChatRequest) -> Option<()> {
    let own = req.turn_tools.take()?;
    req.tools = Some(own.schemas.clone());
    // No other function of the Engine comes in
    let none = TurnTools { schemas: Vec::new(), only: true, asks: |_, _| None, check: None, run: Box::new(|_, _| Box::pin(async { String::new() })) };
    req.turn_tools = Some(Arc::new(none));
    Some(())
}
/// The functions and the installed tools the model reads of in this turn
pub(super) fn names(req: &ExternalChatRequest) -> Vec<String> {
    let of = |schema: &Value| {
        let function = &schema["function"];
        let tools = function["parameters"]["properties"]["with"]["enum"].as_array().cloned().unwrap_or_default();
        tools.into_iter().chain([function["name"].clone()]).filter_map(|n| n.as_str().map(str::to_owned)).collect::<Vec<_>>()
    };
    req.turn_tools.iter().flat_map(|own| &own.schemas).flat_map(of).collect()
}
/// The installed tools that are switched on: names, and what each is for. With them the voice offers no work
/// that no job can do
#[derive(Default)]
pub(super) struct Tools {
    list: Vec<(String, String)>,
    /// More than the voice is told
    more: bool,
}
impl Tools {
    pub async fn installed() -> Self {
        let read = tokio::task::spawn_blocking(|| {
            let all = cluaiz_agents::ToolSearch::catalog(&[]);
            let list = all.iter().take(TOOLS).map(|t| (t.name.clone(), short(&t.summary()))).collect();
            Self { list, more: all.len() > TOOLS }
        });
        read.await.unwrap_or_default()
    }
    /// For the prompts of the voice
    pub fn text(&self) -> String {
        let mut room = ABOUT;
        let mut named: Vec<_> = self.list.iter().map(|(name, about)| {
            room = room.saturating_sub(about.chars().count());
            if room > 0 { format!("{name} ({about})") } else { name.clone() }
        }).collect();
        if self.more {
            named.push("and others".to_owned());
        }
        if named.is_empty() { "none".to_owned() } else { named.join("; ") }
    }
    /// What a job can be done with. A small model takes every wish for work; when it has to choose the tool
    /// first, it finds that there is none
    fn choices(&self) -> Vec<&str> {
        let own = [TEXT, "automations", "agents"];
        let installed = self.list.iter().map(|(name, _)| name.as_str()).filter(|name| !own.contains(name));
        let other = self.more.then_some("another installed tool");
        own.into_iter().chain(installed).chain(other).chain([NO_TOOL]).collect()
    }
}
/// How the jobs of the chat stand at this moment, for the note in front of the user's words. Read from memory,
/// so it costs the answer no time. Also the agents that work for `user`, with the ID that reaches each. `None`:
/// there is no job
pub(super) fn standing(chat: &str, user: &str) -> Option<String> {
    let (jobs, colleagues) = {
        let board = board();
        (board.listed(chat, &[]), board.colleagues(chat, user))
    };
    let (lines, agents) = (lines(&jobs), agents(&colleagues));
    (!lines.is_empty()).then(|| prompts::render("voice.jobs_now", &[("jobs", &lines.join("\n")), ("agents", &agents)]))
}
fn agents(colleagues: &[Colleague]) -> String {
    let line = |c: &Colleague| {
        let state = match c.open {
            0 => "free".to_owned(),
            1 => "at work".to_owned(),
            more => format!("at work, {} more waiting", more - 1),
        };
        let did: Vec<_> = c.titles.iter().take(DID).map(|t| format!("\"{t}\"")).collect();
        let with = if c.with.is_empty() { "any work".to_owned() } else { c.with.join(", ") };
        format!("- {}: {}, works with {with}, {state}; did {}", c.agent, c.name, did.join(", "))
    };
    let list: Vec<_> = colleagues.iter().take(AGENTS).map(line).collect();
    if list.is_empty() { "none".to_owned() } else { list.join("\n") }
}
fn lines(jobs: &[Value]) -> Vec<String> {
    let open = |j: &&Value| matches!(j["status"].as_str(), Some("working" | "input_required"));
    let ended = jobs.iter().filter(|j| !open(j)).take(ENDED);
    jobs.iter().filter(open).chain(ended).map(line).collect()
}
fn line(job: &Value) -> String {
    let field = |name: &str| job[name].as_str().unwrap_or_default();
    let status = if job["queued"] == true { "waits until the colleague has done the job before it" } else { field("status") };
    let mut line = format!("- {}, \"{}\" (task_id {}): {status}", field("agent_name"), field("title"), field("task_id"));
    let known = match job["step"].as_u64() {
        _ if job["result"].is_string() => Some(("result", field("text"))),
        _ if job["reason"].is_string() => Some(("reason", field("reason"))),
        Some(steps) if steps > 0 => Some(("last step", field("text"))),
        // Without a step the text is the task, not something that was done
        _ => None,
    };
    if let Some(tool) = job["approval"]["tool"].as_str() {
        line.push_str(&format!(", waits for the button on the screen: {tool}"));
    }
    if let Some((name, text)) = known.filter(|(_, text)| !text.is_empty()) {
        line.push_str(&format!("; {name}: {text}"));
    }
    line
}
fn schemas(tools: &Tools) -> Vec<Value> {
    let function = |name: &str, about: &str, properties: Value, required: Value| {
        json!({"type":"function","function":{"name":name,"description":about,
            "parameters":{"type":"object","properties":properties,"required":required}}})
    };
    vec![
        function(
            "start_job",
            "Give one task to a colleague, who works in the background. The result comes later by itself",
            json!({
                "with":{"type":"string","enum":tools.choices(),"description":"What it is done with, chosen first. `nothing here`: none of these reaches the wish, as with a call, an order, a payment, a message to somebody or a device"},
                "wish":{"type":"string","enum":[CLEAR,UNCLEAR],"description":"`clear`: the work is named, also when details are missing. `unclear`: what is to be done is not said, or the words make no sense here and may be misheard. Nothing starts then, and you ask"},
                "task":{"type":"string","description":"All the colleague needs: what to do, the facts from the talk, the result that is wanted. They did not hear the talk"},
                "title":{"type":"string","description":"Two to five words, in the user's language"},
                "agent":{"type":"string","description":"Who does it: the ID of a colleague from the note who does this kind of work, also while they work, or `new` for another kind of work"},
                "agent_name":{"type":"string","description":"The colleague's name from the note. For a new one: the role in one or two words, in the user's language"}
            }),
            json!(["with", "wish", "task", "title", "agent", "agent_name"]),
        ),
        function(
            "list_jobs",
            "The jobs of this chat: status, last step, result",
            json!({
                "task_id":{"type":"string","description":"Only this job, with its result in parts"},
                "part":{"type":"integer","description":"Part of a long result, from 1"}
            }),
            json!([]),
        ),
        function(
            "stop_job",
            "Stop a running job, when the user wants that",
            json!({"task_id":{"type":"string"}}),
            json!(["task_id"]),
        ),
    ]
}
/// The same words, whatever the capitals and marks
fn same(a: &str, b: &str) -> bool {
    let bare = |text: &str| text.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
    bare(a) == bare(b)
}
fn text(given: &Value, name: &str) -> Option<String> {
    given[name].as_str().map(str::trim).filter(|t| !t.is_empty()).map(str::to_owned)
}
pub(super) async fn start(desk: &Desk, call: &Call, owner: &Owner, given: &Value) -> Result<Value, CepError> {
    if text(given, "with").as_deref() == Some(NO_TOOL) {
        return Err(CepError::unavailable("no_tool", "Nothing was started, because nobody here has a tool for it. Tell the user so, and offer the nearest thing a colleague can really do"));
    }
    if text(given, "wish").as_deref() == Some(UNCLEAR) {
        return Err(CepError::unavailable("unclear", "Nothing was started. Ask the user one short question about what they want. When they have answered, start with the most likely meaning and do not ask again"));
    }
    if text(given, "task").is_none() {
        return Err(CepError::unavailable("no_task", "Nothing was started, because the call has no `task`. Call start_job again with all its fields, once for each separate task"));
    }
    let ask = Ask {
        owner: owner.clone(),
        request_id: uuid::Uuid::new_v4().to_string(),
        digest: [0; 32],
        message: text(given, "task").unwrap_or_default(),
        title: text(given, "title").map(|t| short(&t)),
        agent: None,
        agent_name: text(given, "agent_name").map(|n| n.chars().take(60).collect()),
        model: None,
        approval_mode: None,
        spoken: Some(Spoken { with: text(given, "with").unwrap_or_default(), agent: text(given, "agent").filter(|a| a != NEW) }),
    };
    let started = work::begin(desk, call, ask).await.map_err(|e| {
        tracing::info!("[Voice] A job was not started: {:?}", e.kind());
        e
    })?;
    let mut told = json!({"started":true,"task_id":started["task_id"],"title":started["title"],"agent":started["agent"],
        "agent_name":started["agent_name"],"result":"not there yet"});
    if started["session_id"].as_str().is_some_and(|session| board().ahead(session) > 1) {
        told["begins"] = json!("when this colleague has done the job before it");
    }
    Ok(told)
}
async fn run(desk: &Desk, call: &Call, owner: Owner, function: &str, given: &Value) -> Result<Value, CepError> {
    let text = |name: &str| text(given, name);
    match function {
        "start_job" => start(desk, call, &owner, given).await,
        "list_jobs" => {
            let jobs = work::list(&owner.chat).await?;
            let part = given["part"].as_u64().or_else(|| given["part"].as_str()?.trim().parse().ok());
            Ok(listed(&jobs, text("task_id").as_deref(), part.unwrap_or(1)))
        }
        "stop_job" => {
            let task = text("task_id").unwrap_or_default();
            work::stop(desk, call, &owner, &task).await?;
            Ok(json!({"stopped":true,"task_id":task}))
        }
        // `TurnTools::only` lets no other name through
        _ => Err(CepError::not_found("function_not_found", "There is no such function")),
    }
}
/// The jobs as the model needs them: what they are, how far, and what came out
fn listed(jobs: &[Value], one: Option<&str>, number: u64) -> Value {
    let chosen = jobs.iter().filter(|j| one.is_none_or(|task| j["task_id"] == task));
    let list: Vec<_> = chosen
        .take(JOBS)
        .map(|j| {
            let mut seen = json!({"task_id":j["task_id"],"title":j["title"],"status":j["status"],"steps":j["step"],
                "agent_name":j["agent_name"]});
            if let Some(result) = j["result"].as_str() {
                if one.is_some() {
                    let (text, number, parts) = part(result, number);
                    seen["result"] = json!(text);
                    (seen["part"], seen["parts"]) = (json!(number), json!(parts));
                } else {
                    seen["result"] = json!(cut(result, LISTED));
                }
            } else {
                seen["last"] = j["text"].clone();
            }
            if !j["reason"].is_null() {
                seen["reason"] = j["reason"].clone();
            }
            if !j["approval"].is_null() {
                seen["waits_for_approval_of"] = j["approval"]["tool"].clone();
            }
            seen
        })
        .collect();
    json!({ "jobs": list })
}
/// Part `number` of a text, its number and how many there are. The parts together are the whole text
fn part(text: &str, number: u64) -> (String, u64, u64) {
    let parts = (text.chars().count().div_ceil(PART) as u64).max(1);
    let number = number.clamp(1, parts);
    let part = text.chars().skip((number as usize - 1) * PART).take(PART).collect();
    (part, number, parts)
}
/// The beginning of a text, marked when it goes on
fn cut(text: &str, most: usize) -> String {
    match text.char_indices().nth(most) {
        Some((at, _)) => format!("{} (…)", text[..at].trim_end()),
        None => text.to_owned(),
    }
}

#[cfg(test)]
#[path = "hands_written_tests.rs"]
mod written_tests;
#[cfg(test)]
#[path = "hands_jobs_tests.rs"]
mod jobs_tests;
#[cfg(test)]
#[path = "hands_agents_tests.rs"]
mod agents_tests;
#[cfg(test)]
mod tests {
    use super::*;

    /// Each piece of work has its own notice: the second one that is repeated is not started because of the first
    #[test]
    fn every_job_of_a_turn_that_is_given_out_again_is_told_once() {
        let seen = Seen::default();
        for (job, task) in [("t_1", "Find a train"), ("t_2", "Write a plan")] {
            seen.started.lock().unwrap().push(Started { job: job.into(), task: task.into(), told: false });
        }
        let again = |task: &str| seen.again("no-such-chat", &json!({ "task": task }));
        assert_eq!([again("find a  train."), again("Write a plan"), again("Find a train"), again("Sing")], [true, true, false, false]);
    }

    #[test]
    fn the_list_has_what_a_question_about_a_job_needs() {
        let running = json!({"task_id":"t_2","title":"Rice","agent":"job-2","agent_name":"Researcher","session_id":"c/agents/job-2","status":"input_required",
            "text":"open the page","step":3,"reason":null,"result":null,"approval":{"tool":"terminal"}});
        let done = json!({"task_id":"t_1","title":"Wheat","session_id":"c/agents/job-1","status":"completed","text":"x",
            "step":1,"reason":null,"result":"क".repeat(5000),"approval":null});
        let jobs = [running, done];
        let all = listed(&jobs, None, 1);
        assert_eq!((&all["jobs"][0]["last"], &all["jobs"][0]["waits_for_approval_of"]), (&json!("open the page"), &json!("terminal")));
        assert_eq!(all["jobs"][0]["agent_name"], "Researcher");
        assert!(all["jobs"][1]["result"].as_str().unwrap().ends_with("(…)"));
        let one = listed(&jobs, Some("t_1"), 1);
        assert_eq!(one["jobs"].as_array().unwrap().len(), 1);
        assert_eq!(one["jobs"][0]["result"].as_str().unwrap().chars().count(), 5000);
    }
    #[test]
    fn the_note_tells_how_far_each_job_is_and_claims_no_more() {
        let job = |more: Value| {
            let mut job = json!({"task_id":"t_1","title":"Rice","agent_name":"Researcher","status":"working","text":"Find rice","step":0,"reason":null,"result":null,"approval":null});
            job.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            job
        };
        assert!(lines(&[]).is_empty());
        // The task is not a step that was done
        assert_eq!(lines(&[job(json!({}))]), ["- Researcher, \"Rice\" (task_id t_1): working"]);
        assert!(lines(&[job(json!({"queued":true}))])[0].contains("waits until the colleague has done the job before it"));
        assert!(lines(&[job(json!({"step":2,"text":"open the page"}))])[0].ends_with("working; last step: open the page"));
        assert!(lines(&[job(json!({"status":"input_required","step":1,"text":"ls","approval":{"tool":"terminal"}}))])[0].contains("button on the screen: terminal"));
        assert!(lines(&[job(json!({"status":"failed","text":"","reason":"deadline"}))])[0].ends_with("failed; reason: deadline"));
        // Running ones first, and only the newest of the ended ones
        let done = |n: u8| job(json!({"task_id":format!("t_{n}"),"status":"completed","result":"42","text":"42"}));
        let all = lines(&[done(5), done(4), job(json!({})), done(3), done(2)]);
        assert_eq!(all.len(), 1 + ENDED);
        assert!(all[0].contains("working") && all[1].contains("t_5") && all[1].ends_with("completed; result: 42"), "{all:?}");
    }
    #[test]
    fn the_note_names_each_agent_with_the_id_that_reaches_it() {
        let one = |agent: &str, with: &[&str], open, titles: &[&str]| Colleague {
            agent: agent.into(), name: "Researcher".into(), with: with.iter().map(|w| w.to_string()).collect(), open, titles: titles.iter().map(|t| t.to_string()).collect(),
        };
        assert_eq!(agents(&[]), "none");
        let list = [one("job-1", &["web-search", "writing"], 0, &["Rice", "Wheat"]), one("job-2", &[], 1, &["Oats"]), one("job-3", &["mail"], 3, &["A", "B", "C", "D"])];
        assert_eq!(agents(&list), "- job-1: Researcher, works with web-search, writing, free; did \"Rice\", \"Wheat\"\n\
            - job-2: Researcher, works with any work, at work; did \"Oats\"\n\
            - job-3: Researcher, works with mail, at work, 2 more waiting; did \"A\", \"B\", \"C\"");
        assert_eq!(agents(&vec![list[0].clone(); 20]).lines().count(), AGENTS);
    }
    /// The chat has only the beginning of a long result: what stands further down is found by its part
    #[test]
    fn every_part_of_a_long_result_can_be_read() {
        let whole = format!("{}The price is 42 rupees.{}", "क".repeat(20_000), "ख".repeat(9_000));
        let jobs = [json!({"task_id":"t_1","title":"Rice","status":"completed","result":whole})];
        let read = |number| listed(&jobs, Some("t_1"), number)["jobs"][0].clone();
        assert_eq!((&read(1)["part"], &read(1)["parts"]), (&json!(1), &json!(5)));
        assert!(!read(1)["result"].as_str().unwrap().contains("price"));
        assert!(read(4)["result"].as_str().unwrap().contains("The price is 42 rupees."));
        let all: String = (1..=5).map(|n| read(n)["result"].as_str().unwrap().to_owned()).collect();
        assert_eq!(all, whole);
        // A number that is not there gives the nearest part, and says which one it is
        assert_eq!((&read(0)["part"], &read(99)["part"]), (&json!(1), &json!(5)));
    }
    #[test]
    fn the_voice_has_three_functions_and_each_tells_what_it_needs() {
        let names: Vec<_> = schemas(&Tools::default()).iter().map(|s| s["function"]["name"].as_str().unwrap().to_owned()).collect();
        assert_eq!(names, ["start_job", "list_jobs", "stop_job"]);
    }
    /// The check after an answer has the prompt of the answer: the same functions, but none is run
    #[tokio::test]
    async fn the_check_gets_the_same_functions_and_runs_none() {
        let mut req: ExternalChatRequest = serde_json::from_value(json!({"model":"m","messages":[]})).unwrap();
        assert!(give_back(&mut req).is_none(), "a turn without functions");
        let own = |run: Box<dyn Fn(String, Value) -> crate::handlers::chat::turn_tools::Answer + Send + Sync>| TurnTools { schemas: schemas(&Tools::default()), only: true, asks: |_, _| None, check: None, run };
        req.turn_tools = Some(Arc::new(own(Box::new(|_, _| panic!("a function was run")))));
        give_back(&mut req).unwrap();
        assert_eq!(req.tools.unwrap(), schemas(&Tools::default()));
        let left = req.turn_tools.unwrap();
        assert!(left.only && left.schemas.is_empty() && left.refuses("terminal").is_some());
    }
    #[test]
    fn a_job_names_a_tool_that_is_here_or_none() {
        let choices = |tools: &Tools| schemas(tools)[0]["function"]["parameters"]["properties"]["with"]["enum"].clone();
        let mail = |more| Tools { list: vec![("mail".into(), "Sends mail".into()), ("agents".into(), "x".into())], more };
        assert_eq!(Tools::default().text(), "none");
        // Without a tool nobody can look at the web or a file, so it is not offered
        assert_eq!(choices(&Tools::default()), json!([TEXT, "automations", "agents", NO_TOOL]));
        assert_eq!(mail(false).text(), "mail (Sends mail); agents (x)");
        // A tool with the name of a choice is not named twice: a schema refuses that
        assert_eq!(choices(&mail(false)), json!([TEXT, "automations", "agents", "mail", NO_TOOL]));
        let many = Tools { list: (0..40).map(|n| (format!("tool-{n}"), "x".repeat(100))).collect(), more: false }.text();
        assert!(many.chars().count() < 1100 && many.starts_with("tool-0 (x") && many.ends_with("; tool-39"), "{many}");
        assert!(mail(true).text().ends_with("and others") && choices(&mail(true)).as_array().unwrap().len() == 6);
        // The choice comes before the task, and is required
        let start = schemas(&mail(false))[0]["function"]["parameters"].clone();
        assert_eq!(start["required"][0], "with");
        // Whether the wish is clear comes before the task too
        assert_eq!((&start["required"][1], &start["properties"]["wish"]["enum"]), (&json!("wish"), &json!([CLEAR, UNCLEAR])));
    }
}
