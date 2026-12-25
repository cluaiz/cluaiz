//! A function call that the model wrote as ordinary text (`call web-search`, `start_job({"task":…})`) in a
//! spoken turn. The user must not hear or read it: such a line is left out. Only a line that begins with the
//! name of a function or a tool, or has it as its second word, and then ends or goes on with arguments. A
//! sentence about a tool stays, and so does a block of code.
//!
//! Small and large models write whole calls this way and then tell the user that the work is running. So the
//! call of a function the turn names for it (`TurnText::knowing`, a voice call: `start_job`) is made, like a
//! call the model made properly, and the text after it is left out as well, because the model goes on with
//! the result. `read` says when: a sign that the text is an example or a quotation is enough to leave it alone.
use super::tool_parser::ExtractedToolCall;
use serde_json::{json, Map, Value};

pub struct WrittenCalls {
    names: Vec<String>,
    /// Functions whose written call is made. Empty when the turn has made a call
    made: Vec<String>,
    /// The start of a line that may still be a call. When a call that may be made was `seen`: it and all
    /// after it, until the end of the answer
    held: String,
    seen: bool,
    /// The line before was given out or left out as a whole
    at_start: bool,
    /// Inside a block of code
    code: bool,
}
enum Line {
    /// `first`: the line begins with it, or is the call as a JSON object
    Call { name: usize, first: bool },
    Text,
    /// More text is needed
    Open,
}
impl WrittenCalls {
    /// Names that are also ordinary words (`calculator`) are not looked for
    pub fn new(names: &[String], made: &[String]) -> Self {
        let names = names.iter().filter(|n| n.contains(['-', '_'])).cloned().collect();
        Self { names, made: made.to_vec(), held: String::new(), seen: false, at_start: true, code: false }
    }
    /// The turn makes a call. From now on a written one is only left out. `written`: it is the one that was
    /// held, and nothing after it is given out
    pub fn called(&mut self, written: bool) {
        self.made.clear();
        if written {
            (self.held, self.seen, self.at_start, self.code) = (String::new(), false, true, false);
        }
    }
    /// The calls in a whole answer that are to be made, each once. A call counts only when
    /// - it is one of `made`, the turn has made no call yet, and `schemas`, the functions of this turn, has it,
    /// - it stands alone at the start of a line, in no block of code, after no line that ends with a colon,
    /// - its arguments are whole and fit the schema,
    /// - it stands nowhere in `prompt`, the JSON of all the model has read, also not with other marks and
    ///   capitals: then it is a quotation.
    pub fn read(&self, answer: &str, schemas: &[Value], prompt: &str) -> Vec<ExtractedToolCall> {
        let mut calls: Vec<ExtractedToolCall> = Vec::new();
        let (mut at, mut code, mut shown) = (0, false, false);
        for line in answer.split_inclusive('\n').take_while(|_| !self.made.is_empty()) {
            let (from, found) = (at, self.line(line, true, code));
            at += line.len();
            code ^= fence(line);
            let after = shown;
            shown = line.trim_end().ends_with([':', '：']) || (shown && line.trim().is_empty());
            let Line::Call { name, first: true } = found else { continue };
            let name = &self.names[name];
            let schema = schemas.iter().find(|s| s["function"]["name"] == name.as_str()).filter(|_| self.made.contains(name) && !after);
            let Some(schema) = schema.map(|s| &s["function"]["parameters"]) else { continue };
            let Some((given, text)) = arguments(&answer[from..], name, schema).filter(|(given, _)| fits(given, schema)) else { continue };
            let quoted = words(prompt).contains(&words(&json!(text).to_string()));
            let payload_str = Value::Object(given).to_string();
            if !quoted && !calls.iter().any(|c| c.raw_fn_name == *name && c.payload_str == payload_str) {
                calls.push(ExtractedToolCall { raw_json: String::new(), raw_fn_name: name.clone(), payload_str });
            }
        }
        calls
    }
    /// Takes the next text and returns what is certain to be no call
    pub fn push(&mut self, text: &str) -> String {
        if self.names.is_empty() {
            return text.to_owned();
        }
        self.held.push_str(text);
        let mut out = String::new();
        while !self.seen {
            let end = self.held.find('\n').map(|at| at + 1);
            let line = &self.held[..end.unwrap_or(self.held.len())];
            if !self.at_start {
                out.extend(self.held.drain(..end.unwrap_or(self.held.len())));
                self.at_start = end.is_some();
            } else {
                match (self.line(line, end.is_some(), self.code), end) {
                    (Line::Open, _) => return out,
                    (Line::Call { name, first: true }, _) if self.made.contains(&self.names[name]) => self.seen = true,
                    (Line::Call { .. }, Some(end)) => drop(self.held.drain(..end)),
                    (Line::Call { .. }, None) => return out,
                    (Line::Text, _) => {
                        self.code ^= fence(line);
                        self.at_start = false;
                        continue;
                    }
                }
            }
            if end.is_none() {
                return out;
            }
        }
        out
    }
    /// The text has ended, and nothing of it is made
    pub fn finish(&mut self) -> String {
        self.made.clear();
        let mut out = String::new();
        if std::mem::take(&mut self.seen) {
            let held = std::mem::take(&mut self.held);
            out = self.push(&held);
        }
        let held = std::mem::take(&mut self.held);
        let call = self.at_start && matches!(self.line(&held, true, self.code), Line::Call { .. });
        (self.at_start, self.code) = (true, false);
        if call { out } else { out + &held }
    }
    fn line(&self, line: &str, whole: bool, code: bool) -> Line {
        if FENCES.iter().any(|f| line.trim_start().starts_with(f)) {
            // How it ends tells whether the block is closed again
            return if whole { Line::Text } else { Line::Open };
        }
        let mark = |c: char| !c.is_alphanumeric() && c != '\n';
        let mut rest = line.trim_start_matches(mark);
        if code {
            return if rest.is_empty() && !whole { Line::Open } else { Line::Text };
        }
        // `- ` and `> ` begin an example or a quotation
        let alone = !line[..line.len() - rest.len()].contains(['>', '-', '#']);
        let object = line.trim_start().starts_with('{');
        for word in 0..2 {
            let end = rest.find(|c: char| !(c.is_alphanumeric() || c == '-' || c == '_'));
            let (name, after) = rest.split_at(end.unwrap_or(rest.len()));
            if end.is_none() && !whole {
                // The first word is short to wait for; the second only when it may become a name
                let may = word == 0 || self.names.iter().any(|n| n.starts_with(name));
                return if may { Line::Open } else { Line::Text };
            }
            if let Some(name) = self.names.iter().position(|n| n == name) {
                let after = after.trim_start_matches(|c: char| c.is_whitespace() || matches!(c, '`' | '*' | ']' | '.' | '!' | '…'));
                let call = Line::Call { name, first: alone && (word == 0 || object) };
                return match after.chars().next() {
                    None if whole => call,
                    None => Line::Open,
                    Some('(' | '{' | '[' | '"' | ':' | '=') => call,
                    // `{"name":"start_job","arguments":{…}}`
                    Some(',') if object => call,
                    Some(_) => Line::Text,
                };
            }
            // The second word follows the first one directly
            let next = after.trim_start_matches([' ', '`', '*', ':', '"', '(', '[']);
            if !after.starts_with([' ', ':', '(', '[', '"']) || next.starts_with('\n') {
                return if after.is_empty() && !whole { Line::Open } else { Line::Text };
            }
            rest = next;
        }
        Line::Text
    }
}
const FENCES: [&str; 2] = ["```", "~~~"];
/// A line that begins or ends a block of code, and not both
fn fence(line: &str) -> bool {
    let line = line.trim();
    FENCES.iter().any(|f| line.strip_prefix(f).is_some_and(|rest| !rest.contains(f)))
}
/// The arguments of the call of `name` at the start of `text`, and the text of the call: a JSON object, or
/// names and values as a programming language writes them (`with="web-search", task='…'`). `None` when they
/// are not whole or when more than marks follows on the line
fn arguments<'a>(text: &'a str, name: &str, schema: &Value) -> Option<(Map<String, Value>, &'a str)> {
    let object = |from: usize| {
        let mut read = serde_json::Deserializer::from_str(&text[from..]).into_iter::<Value>();
        let given = read.next()?.ok()?;
        Some((given.as_object()?.clone(), from + read.byte_offset()))
    };
    let after = text.find(name)? + name.len();
    let (given, end) = if text.trim_start().starts_with('{') {
        let (call, end) = object(text.find('{')?)?;
        (call.get("arguments")?.as_object()?.clone(), end)
    } else {
        let open = after + text[after..].find(['(', '{', '['])?;
        if text[after..open].contains(char::is_alphanumeric) {
            return None;
        }
        let inside = open + 1;
        match text[open..].starts_with('{').then(|| object(open)).flatten() {
            Some(whole) => whole,
            None if text[inside..].trim_start().starts_with('{') => {
                let (given, end) = object(inside + text[inside..].find('{')?)?;
                let close = text[end..].trim_start();
                (given, text.len() - close.strip_prefix([')', ']'])?.len())
            }
            None => {
                let (given, rest) = pairs(&text[inside..], &schema["properties"])?;
                (given, text.len() - rest.len())
            }
        }
    };
    let line = text[end..].split('\n').next().unwrap_or_default();
    (!line.contains(char::is_alphanumeric)).then(|| (given, &text[..end]))
}
/// Whether the arguments are the ones the function has: all it needs, none it does not know, each of its
/// type and, where there is a list, from the list
fn fits(given: &Map<String, Value>, schema: &Value) -> bool {
    let known = &schema["properties"];
    let needs = schema["required"].as_array().into_iter().flatten().filter_map(Value::as_str);
    needs.into_iter().all(|name| given.get(name).is_some_and(|v| v.as_str().is_none_or(|t| !t.trim().is_empty())))
        && given.iter().all(|(name, value)| {
            let one = &known[name];
            let kind = match one["type"].as_str() {
                Some("string") => value.is_string(),
                Some("integer") => value.is_i64() || value.is_u64(),
                _ => false,
            };
            kind && one["enum"].as_array().is_none_or(|list| list.contains(value))
        })
}
/// The letters and digits alone
fn words(text: &str) -> String {
    text.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}
/// The marks around a text value; the first is how Gemma writes one
const QUOTES: [(&str, &str); 6] = [("<|\"|>", "<|\"|>"), ("\"", "\""), ("'", "'"), ("`", "`"), ("“", "”"), ("‘", "’")];
const CLOSE: [char; 3] = [')', '}', ']'];
/// The pairs until the closing bracket, and what stands after it
fn pairs<'a>(text: &'a str, known: &Value) -> Option<(Map<String, Value>, &'a str)> {
    let mut rest = text.trim_start();
    let mut given = Map::new();
    loop {
        if let Some(after) = rest.strip_prefix(CLOSE) {
            return Some((given, after));
        }
        let (key, value) = key(rest, known)?;
        let (value, after) = match QUOTES.iter().find(|(open, _)| value.starts_with(open)) {
            Some((open, close)) => {
                let value = &value[open.len()..];
                // An apostrophe in the text is not its end: after the end comes a bracket or the next name
                let end = value.match_indices(close).map(|(at, _)| at).find(|&at| {
                    let next = value[at + close.len()..].trim_start();
                    let more = |n: &str| n.starts_with(CLOSE) || self::key(n, known).is_some();
                    !value[..at].ends_with('\\') && (next.starts_with(CLOSE) || next.strip_prefix(',').is_some_and(|n| more(n.trim_start())))
                })?;
                let text = value[..end].replace("\\n", "\n").replace(&format!("\\{close}"), close);
                (Value::String(text), &value[end + close.len()..])
            }
            None => {
                let end = value.find([',', ')', '}', ']', '\n'])?;
                (serde_json::from_str(value[..end].trim()).ok()?, &value[end..])
            }
        };
        if given.insert(key.to_owned(), value).is_some() {
            return None;
        }
        let after = after.trim_start();
        rest = after.strip_prefix(',').unwrap_or(after).trim_start();
    }
}
/// The name of an argument the function has, at the start of `text`, and what stands after its `=` or `:`
fn key<'a>(text: &'a str, known: &Value) -> Option<(&'a str, &'a str)> {
    let at = text.find(['=', ':'])?;
    let key = text[..at].trim().trim_matches(['"', '\'', '`']);
    known.get(key).map(|_| (key, text[at + 1..].trim_start()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What is left of `raw`, the same in pieces of any size
    #[track_caller]
    fn leaves(raw: &str, text: &str) {
        let names = ["start_job", "list_jobs", "web-search", "calculator"].map(str::to_owned);
        let letters: Vec<char> = raw.chars().collect();
        // Also when a call could be made and is not: nothing of the text is lost then
        for made in [&[][..], &names[..1]] {
            for step in 1..=letters.len().max(1) {
                let mut calls = WrittenCalls::new(&names, made);
                let mut all: String = letters.chunks(step).map(|part| calls.push(&part.iter().collect::<String>())).collect();
                all.push_str(&calls.finish());
                assert_eq!(all, text, "{step} characters at a time: {raw}");
            }
        }
    }
    #[test]
    fn a_call_written_as_text_is_left_out() {
        for call in ["call web-search", "Call `web-search`.", "web-search", "**web-search**", "start_job({\"task\":\"Find a train\"})", "call: start_job {\"task\":\"x\"}",
            "[web-search]", "web-search(\"trains\")", "कॉल web-search"] {
            leaves(call, "");
            leaves(&format!("I look for it.\n{call}\nOne moment."), "I look for it.\nOne moment.");
            leaves(&format!("{call}\n\nOne moment."), "\nOne moment.");
        }
    }
    #[test]
    fn a_sentence_about_a_tool_stays() {
        for text in ["web-search is a tool that reads pages.", "The web-search tool is off.", "I can use web-search for that.", "Call me tomorrow.", "Call\nme", "calculator", "Hi", "",
            "Well-known things.\nweb-based", "start_job is its name", "मैं web-search से देखूँ?", "One\n\nTwo\n",
            "```\nstart_job(task='x')\n```\nThat is code.", "```start_job()```\nYes."] {
            leaves(text, text);
        }
    }
    #[test]
    fn text_does_not_wait() {
        let mut calls = WrittenCalls::new(&["web-search".to_owned()], &[]);
        assert_eq!(calls.push("It is"), "It is");
        assert_eq!(calls.push(" noon"), " noon");
        assert_eq!(WrittenCalls::new(&[], &[]).push("web-search"), "web-search");
    }
    fn schemas() -> [Value; 2] {
        let text = json!({"type":"string"});
        [
            json!({"function":{"name":"start_job","parameters":{"properties":{"with":{"type":"string","enum":["writing","web-search"]},"task":text,"title":text,"agent_name":text},"required":["with","task","title"]}}}),
            json!({"function":{"name":"list_jobs","parameters":{"properties":{"task_id":text,"part":{"type":"integer"}},"required":[]}}}),
        ]
    }
    fn reads(answer: &str, prompt: &str) -> Vec<Value> {
        let names = ["start_job", "list_jobs", "web-search"].map(str::to_owned);
        let calls = WrittenCalls::new(&names, &names[..1]).read(answer, &schemas(), prompt);
        calls.into_iter().map(|c| { assert_eq!(c.raw_fn_name, "start_job"); serde_json::from_str(&c.payload_str).unwrap() }).collect()
    }
    const WHOLE: &str = "start_job(with=\"web-search\", task=\"Find a train\", title=\"Train\")";

    #[test]
    fn a_written_call_is_read_with_its_arguments() {
        let job = |task: &str, title: &str| json!({"with":"web-search","task":task,"title":title});
        for (answer, wanted) in [
            (WHOLE, vec![job("Find a train", "Train")]),
            ("start_job(with=\"web-search\",task=\"Find a train, a fast one\",title=\"Train\")", vec![job("Find a train, a fast one", "Train")]),
            ("One moment.\nstart_job(with='web-search', task='The user\\'s train, say it\\'s fast', title='Train')\nSomeone is on it.", vec![job("The user's train, say it's fast", "Train")]),
            ("start_job(with='web-search', task='The user's train', title='Train')", vec![job("The user's train", "Train")]),
            ("start_job{task:<|\"|>ट्रेन ढूँढो<|\"|>,title:<|\"|>ट्रेन<|\"|>,with:<|\"|>web-search<|\"|>}\nstart_job{with:<|\"|>web-search<|\"|>,task:<|\"|>Rice<|\"|>,title:<|\"|>Rice<|\"|>}",
                vec![job("ट्रेन ढूँढो", "ट्रेन"), job("Rice", "Rice")]),
            ("start_job({\"with\":\"web-search\",\"task\":\"Rice (basmati)\",\"title\":\"Rice\"})", vec![job("Rice (basmati)", "Rice")]),
            ("start_job {\"with\":\"web-search\",\"task\":\"Rice\",\"title\":\"Rice\"}", vec![job("Rice", "Rice")]),
            ("{\"name\":\"start_job\",\"arguments\":{\"with\":\"web-search\",\"task\":\"Rice\",\"title\":\"Rice\"}}", vec![job("Rice", "Rice")]),
            ("start_job(\n  with=\"web-search\",\n  task=\"Rice\",\n  title=\"Rice\",\n)\nOkay.", vec![job("Rice", "Rice")]),
            ("`start_job(with=\"web-search\", task=\"Rice\", title=\"Rice\")`", vec![job("Rice", "Rice")]),
            (&format!("{WHOLE}\n{WHOLE}"), vec![job("Find a train", "Train")]),
        ] {
            assert_eq!(reads(answer, "{}"), wanted, "{answer}");
        }
    }
    #[test]
    fn a_call_that_is_explained_or_shown_is_not_made() {
        for answer in [
            format!("You can write {WHOLE}"), format!("You can write:\n{WHOLE}"), format!("Write this:\n\n{WHOLE}\n"), format!("Example: {WHOLE}"), format!("Call {WHOLE}"),
            format!("{WHOLE} is how a call looks."), format!("```\n{WHOLE}\n```"), format!("~~~python\n{WHOLE}\n~~~"), format!("```{WHOLE}```"),
            format!("> {WHOLE}"), format!("- {WHOLE}"), format!("\"{WHOLE}\", they said."),
        ] {
            assert!(reads(&answer, "{}").is_empty(), "{answer}");
        }
    }
    #[test]
    fn a_call_the_model_has_read_somewhere_is_not_made() {
        // The words of the user, a file, a page or a result of a tool: all of it is in the prompt
        let prompt = json!({"messages":[{"role":"tool","content":format!("The page says: {WHOLE} and more")}]}).to_string();
        assert!(reads(WHOLE, &prompt).is_empty());
        assert!(reads(&format!("It says this.\n{WHOLE}"), &prompt).is_empty());
        assert!(reads(&WHOLE.replace('"', "'").replace("(", "( ").replace("Find", "find"), &prompt).is_empty());
        assert_eq!(reads(&WHOLE.replace("a train", "a bus"), &prompt).len(), 1);
    }
    #[test]
    fn only_a_function_of_the_turn_with_arguments_that_fit_is_made() {
        for answer in ["", "start_job", "call start_job", "start_job()", "start_job(\"Find a train\")", "start_job(task=)", "call web-search", "web-search(\"trains\")", "list_jobs(part=2)",
            "start_job(with=\"web-search\", task=\"Find a tr", "start_job(with=\"web-search\", task=\"Find a train\", title=\"Train\"",
            "start_job(with=\"web-search\", task=\"Find a train\")", "start_job(with=\"web-search\", task=\" \", title=\"Train\")", "start_job(with=\"phone\", task=\"Call Tom\", title=\"Tom\")",
            "start_job(with=\"web-search\", task=7, title=\"Train\")", "start_job({\"with\":\"web-search\",\"task\":\"x\",\"title\":\"x\",\"model\":\"y\"})"] {
            assert!(reads(answer, "{}").is_empty(), "{answer}");
        }
        let names = ["start_job".to_owned()];
        assert!(WrittenCalls::new(&names, &names).read(WHOLE, &schemas()[1..], "{}").is_empty(), "not offered in this turn");
        assert!(WrittenCalls::new(&names, &[]).read(WHOLE, &schemas(), "{}").is_empty(), "the turn makes none");
    }
    #[test]
    fn a_turn_that_made_a_call_makes_no_written_one() {
        let names = ["start_job".to_owned()];
        for written in [true, false] {
            let mut calls = WrittenCalls::new(&names, &names);
            assert_eq!(calls.read(WHOLE, &schemas(), "{}").len(), 1);
            calls.called(written);
            assert!(calls.read(WHOLE, &schemas(), "{}").is_empty());
            assert_eq!(calls.push(&format!("{WHOLE}\nOkay.")) + &calls.finish(), "Okay.", "it is still left out");
        }
    }
    #[test]
    fn after_a_written_call_that_is_made_nothing_is_given_out() {
        let names = ["start_job".to_owned()];
        let raw = format!("I look for it.\n{WHOLE}\nIt is running.");
        for step in 1..raw.len() {
            let mut calls = WrittenCalls::new(&names, &names);
            let all: String = raw.as_bytes().chunks(step).map(|p| calls.push(std::str::from_utf8(p).unwrap())).collect();
            assert_eq!(all, "I look for it.\n", "{step}");
            calls.called(true);
            assert_eq!(calls.push("Someone is on it.") + &calls.finish(), "Someone is on it.");
        }
    }
}
