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

#[cfg(test)]
mod tests {
    use super::*;

    fn known(name: &str, agent: &str, mine: bool, busy: bool) -> Known {
        Known { name: name.into(), agent: agent.into(), mine, busy }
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
    fn a_name_never_reaches_the_agent_of_another_user() {
        let list = [known("Researcher", "job-1", false, false)];
        assert_eq!(choose("Researcher", &list, false), chosen("Researcher 2", None));
    }
}
