//! The readable names of the agents that do background jobs. A name is unique in its chat, and the same name
//! again means the same agent, but only for the user it works for: in a shared chat nobody's agent does the
//! work of another member.

/// An agent of the chat that has done a job
#[derive(Clone, Debug, PartialEq)]
pub struct Known {
    pub name: String,
    /// Its technical ID, the last part of its session
    pub agent: String,
    /// It works for the user who asks now
    pub mine: bool,
    pub busy: bool,
    /// The kinds of work it has done (`with` of `start_job`)
    pub with: Vec<String>,
}
impl Known {
    pub fn new(name: &str, agent: &str) -> Self {
        Self { name: name.to_owned(), agent: agent.to_owned(), mine: false, busy: false, with: Vec::new() }
    }
    pub fn did(&mut self, with: &str) {
        if !with.is_empty() && !self.with.iter().any(|w| w == with) {
            self.with.push(with.to_owned());
        }
    }
}
/// Who does a new job
#[derive(Debug, PartialEq)]
pub struct Chosen {
    pub name: String,
    /// `None`: a new agent
    pub agent: Option<String>,
}
fn same(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}
/// The agent called `wanted` when it is free, else the next one: "Researcher", "Researcher 2", ... With
/// `fresh` always a new one
pub fn choose(wanted: &str, known: &[Known], fresh: bool) -> Chosen {
    let mut number = 1;
    loop {
        let name = if number == 1 { wanted.to_owned() } else { format!("{wanted} {number}") };
        match known.iter().find(|k| same(&k.name, &name)) {
            None => return Chosen { name, agent: None },
            Some(k) if k.mine && !k.busy && !fresh => {
                return Chosen { name: k.name.clone(), agent: Some(k.agent.clone()) }
            }
            Some(_) => number += 1,
        }
    }
}

/// The agent for work of a kind that comes from the voice of a call, which may wait behind another job of it.
/// `named`: the ID or the name the model gave. That agent goes on, whatever it did before. Else one that does this
/// kind of work already, when the chat has `most` of them: a free one first. `None`: a new agent
pub fn colleague(named: &[&str], with: &str, known: &[Known], most: usize) -> Option<Chosen> {
    let chosen = |k: &Known| Chosen { name: k.name.clone(), agent: Some(k.agent.clone()) };
    let mut mine: Vec<_> = known.iter().filter(|k| k.mine).collect();
    mine.sort_by(|a, b| (a.busy, &a.name, &a.agent).cmp(&(b.busy, &b.name, &b.agent)));
    let called = |name: &&str| mine.iter().find(|k| same(&k.agent, name) || same(&k.name, name)).copied();
    if let Some(k) = named.iter().find_map(called) {
        return Some(chosen(k));
    }
    let alike: Vec<_> = mine.into_iter().filter(|k| !with.is_empty() && k.with.iter().any(|w| w == with)).collect();
    alike.first().filter(|_| alike.len() >= most).map(|k| chosen(k))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known(name: &str, agent: &str, mine: bool, busy: bool) -> Known {
        Known { mine, busy, ..Known::new(name, agent) }
    }
    fn chosen(name: &str, agent: Option<&str>) -> Chosen {
        Chosen { name: name.into(), agent: agent.map(str::to_owned) }
    }
    #[test]
    fn the_same_name_is_the_same_agent_while_it_is_free() {
        let list = [known("Researcher", "job-1", true, false), known("शोधकर्ता", "job-2", true, false)];
        assert_eq!(choose("researcher", &list, false), chosen("Researcher", Some("job-1")));
        assert_eq!(choose("शोधकर्ता", &list, false), chosen("शोधकर्ता", Some("job-2")));
        assert_eq!(choose("Writer", &list, false), chosen("Writer", None));
        assert_eq!(choose("Researcher", &list, true), chosen("Researcher 2", None));
    }
    #[test]
    fn a_busy_agent_gets_a_second_one_with_a_name_of_its_own() {
        let mut list = vec![known("Researcher", "job-1", true, true)];
        assert_eq!(choose("Researcher", &list, false), chosen("Researcher 2", None));
        list.push(known("Researcher 2", "job-2", true, false));
        assert_eq!(choose("Researcher", &list, false), chosen("Researcher 2", Some("job-2")));
    }
    #[test]
    fn one_agent_does_one_kind_of_work_until_the_chat_may_have_more() {
        let of = |name: &str, agent: &str, busy, with: &str| Known { with: vec![with.into()], ..known(name, agent, true, busy) };
        let list = [of("Researcher", "job-1", true, "web-search"), of("शोधकर्ता", "job-2", false, "files")];
        let who = |named: &[&str], with: &str, most| colleague(named, with, &list, most).and_then(|c| c.agent);
        // Another name for the same kind of work is the same agent, also while it works
        assert_eq!(who(&["new", "Web Expert"], "web-search", 1).as_deref(), Some("job-1"));
        // Its ID or its name reach it for any work
        assert_eq!(who(&["job-1", "Writer"], "writing", 1).as_deref(), Some("job-1"));
        assert_eq!(who(&["", "शोधकर्ता"], "web-search", 1).as_deref(), Some("job-2"));
        // Another kind of work, or room for one more: a new one
        assert_eq!(who(&["new", "Writer"], "writing", 1), None);
        assert_eq!(who(&["new", "Web Expert"], "web-search", 2), None);
        // Nobody knows the kind, so nobody is taken for it
        assert_eq!(who(&["new", "Writer"], "", 1), None);
        // With two of a kind the free one goes on
        let two = [of("A", "job-1", true, "mail"), of("B", "job-2", false, "mail")];
        assert_eq!(colleague(&[], "mail", &two, 2).unwrap(), chosen("B", Some("job-2")));
        let theirs = [Known { mine: false, ..of("A", "job-1", false, "mail") }];
        assert_eq!(colleague(&["job-1", "A"], "mail", &theirs, 1), None, "the agent of another user");
    }
    #[test]
    fn a_name_never_reaches_the_agent_of_another_user() {
        let list = [known("Researcher", "job-1", false, false)];
        assert_eq!(choose("Researcher", &list, false), chosen("Researcher 2", None));
    }
}
