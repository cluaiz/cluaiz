//! What a spoken turn gave out of an answer. The voice hands out whole sentences and may be stopped in one,
//! so it has given out less than the model wrote. The chat asks here before it writes its log.
use tokio::sync::{
    mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender},
    watch,
};

#[derive(Default)]
struct Given {
    text: String,
    /// The voice has the whole answer: nothing is missing in what it gave out
    whole: bool,
}
/// The chat's end: `ExternalChatRequest::turn_text`
#[derive(Clone)]
pub struct TurnText {
    to: UnboundedSender<Option<String>>,
    given: watch::Receiver<Given>,
    /// Functions and tools the model knows: a line in which it writes a call of one is left out (`written_calls`)
    pub(super) names: Vec<String>,
    /// Functions whose call is made when the model writes it as text
    pub(super) made: Vec<String>,
}
/// The voice's end. Dropping it says that nothing more is given out
pub struct GivenOut(watch::Sender<Given>);

/// Both ends, and the text as the model writes it. `None` in the channel is the end of the answer
pub fn turn_text() -> (TurnText, UnboundedReceiver<Option<String>>, GivenOut) {
    let (to, written) = unbounded_channel();
    let (out, given) = watch::channel(Given::default());
    (TurnText { to, given, names: Vec::new(), made: Vec::new() }, written, GivenOut(out))
}
impl TurnText {
    pub fn knowing(mut self, names: Vec<String>, made: &[&str]) -> Self {
        self.names = names;
        self.made = made.iter().map(|name| name.to_string()).collect();
        self
    }
    pub fn send(&self, text: String) {
        let _ = self.to.send(Some(text));
    }
    /// The reply of a turn whose model wrote `answer`: all of it when the voice took it to its end, or what
    /// the voice had given out when it stopped. Waits until one of the two is known
    pub async fn reply(&self, answer: String) -> String {
        let _ = self.to.send(None);
        let mut given = self.given.clone();
        let whole = given.wait_for(|g| g.whole).await.is_ok();
        if whole {
            return answer;
        }
        let text = given.borrow().text.clone();
        text
    }
}
impl GivenOut {
    pub fn add(&self, text: &str) {
        self.0.send_modify(|g| g.text.push_str(text));
    }
    /// `text` was given out as the answer, in place of the sentences
    pub fn replace(&self, text: &str) {
        self.0.send_modify(|g| g.text = text.to_owned());
    }
    pub fn whole(&self) {
        self.0.send_modify(|g| g.whole = true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_stopped_turn_keeps_only_what_was_given_out() {
        let (chat, mut written, out) = turn_text();
        chat.send("One. Two. And th".into());
        assert_eq!(written.recv().await.flatten().unwrap(), "One. Two. And th");
        out.add("One. ");
        out.add("Two. ");
        drop(out);
        assert_eq!(chat.reply("One. Two. And th".into()).await, "One. Two. ");
    }
    #[tokio::test]
    async fn the_reply_waits_until_the_last_sentence_is_given_out() {
        for stopped in [true, false] {
            let (chat, mut written, out) = turn_text();
            let voice = async {
                assert_eq!(written.recv().await, Some(None), "the end of the answer");
                tokio::task::yield_now().await;
                out.add("One. ");
                if !stopped {
                    out.whole();
                }
                drop(out);
            };
            let (reply, ()) = tokio::join!(chat.reply("One. Two.".into()), voice);
            assert_eq!(reply, if stopped { "One. " } else { "One. Two." });
        }
    }
    #[tokio::test]
    async fn a_turn_at_its_deadline_keeps_the_text_of_its_last_event() {
        let (chat, _written, out) = turn_text();
        out.add("One. ");
        out.replace("One. And th");
        drop(out);
        assert_eq!(chat.reply("One. And then".into()).await, "One. And th");
    }
}
