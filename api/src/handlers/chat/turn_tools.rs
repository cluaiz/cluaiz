//! Functions that Engine code gives to one chat turn: a call gets the ones that give out work, a
//! background job the ones that save automations and make agents (`cep/methods/voice`). They are run by
//! the turn like the Engine's other functions, with the same approval card, and never come from the body
//! of a request.
use serde_json::Value;
use std::{future::Future, pin::Pin};

pub type Answer = Pin<Box<dyn Future<Output = String> + Send>>;
pub type Refusal = Pin<Box<dyn Future<Output = Option<String>> + Send>>;

pub struct TurnTools {
    /// OpenAI function definitions
    pub schemas: Vec<Value>,
    /// The turn gets no other function, and a call to another one is not run
    pub only: bool,
    /// The capability the user is asked for before a call of this function in this approval mode;
    /// `None`: it runs without asking
    pub asks: fn(function: &str, mode: &str) -> Option<&'static str>,
    /// What the turn asks about its calls
    pub check: Option<Check>,
    pub run: Box<dyn Fn(String, Value) -> Answer + Send + Sync>,
}
pub struct Check {
    /// Looks at a call the user would be asked for. An answer goes to the model instead of a question to
    /// the user: the call cannot be done as it is
    pub refuses: Box<dyn Fn(String, Value) -> Refusal + Send + Sync>,
    /// What the user sees of a call whose arguments say too little, such as an id
    pub shown: Box<dyn Fn(&str, &Value) -> Option<Value> + Send + Sync>,
    /// How much an installed model may think in the next step; `None`: as the request says
    pub effort: Box<dyn Fn() -> Option<cluaiz_core::ThinkingBudget> + Send + Sync>,
}
impl TurnTools {
    pub fn has(&self, function: &str) -> bool {
        self.schemas.iter().any(|s| s["function"]["name"] == function)
    }
    /// Whether the user is asked for this call, and the answer to one that cannot be done
    pub async fn before(&self, function: &str, mode: &str, arguments: &str) -> (Option<&'static str>, Option<String>) {
        let asks = (self.asks)(function, mode);
        let (Some(_), Some(check)) = (asks, &self.check) else {
            return (asks, None);
        };
        let refused = (check.refuses)(function.to_owned(), serde_json::from_str(arguments).unwrap_or(Value::Null)).await;
        (asks.filter(|_| refused.is_none()), refused)
    }
    /// The arguments of a call as the user sees them
    pub fn shown(&self, function: &str, arguments: &str) -> Option<String> {
        let given = serde_json::from_str(arguments).ok()?;
        self.check.as_ref().and_then(|c| (c.shown)(function, &given)).map(|v| v.to_string())
    }
    /// The prompt of the next step of an installed model, with the thinking the functions allow it
    pub fn with_effort(&self, prompt: String) -> String {
        let Some(effort) = self.check.as_ref().and_then(|c| (c.effort)()) else {
            return prompt;
        };
        let Ok(mut envelope) = serde_json::from_str::<Value>(&prompt) else {
            return prompt;
        };
        envelope["reasoning_effort"] = serde_json::to_value(effort).unwrap_or_default();
        envelope.to_string()
    }
    /// The model called a function this turn does not have
    pub fn refuses(&self, function: &str) -> Option<String> {
        if !self.only || self.has(function) {
            return None;
        }
        let names: Vec<_> = self.schemas.iter().filter_map(|s| s["function"]["name"].as_str()).collect();
        Some(format!("There is no function '{function}' here, so nothing was done. The functions are: {}.", names.join(", ")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn tools(only: bool) -> TurnTools {
        TurnTools {
            schemas: vec![json!({"type":"function","function":{"name":"start_job"}})],
            only,
            asks: |_, mode| (mode == "strict").then_some("job:start"),
            check: Some(Check {
                refuses: Box::new(|_, given| Box::pin(async move { given["bad"].as_bool().map(|_| "no".to_owned()) })),
                shown: Box::new(|_, given| given.get("id").map(|id| json!({"whole":id}))),
                effort: Box::new(|| Some(cluaiz_core::ThinkingBudget::Tokens(256))),
            }),
            run: Box::new(|_, _| Box::pin(async { String::new() })),
        }
    }
    #[test]
    fn a_turn_that_only_gives_out_work_runs_no_other_function() {
        assert!(tools(true).refuses("start_job").is_none());
        assert!(tools(true).refuses("terminal").unwrap().contains("start_job"));
        assert!(tools(false).refuses("terminal").is_none());
    }
    #[tokio::test]
    async fn the_user_is_not_asked_for_a_call_that_cannot_be_done() {
        let own = tools(false);
        assert_eq!(own.before("start_job", "strict", "{}").await, (Some("job:start"), None));
        assert_eq!(own.before("start_job", "strict", r#"{"bad":true}"#).await, (None, Some("no".into())));
        // Without a question the function itself answers
        assert_eq!(own.before("start_job", "full_access", r#"{"bad":true}"#).await, (None, None));
    }
    #[test]
    fn the_functions_say_what_the_user_sees_and_how_much_the_next_step_thinks() {
        let own = tools(false);
        assert_eq!(own.shown("start_job", r#"{"id":"a1"}"#).as_deref(), Some(r#"{"whole":"a1"}"#));
        assert_eq!((own.shown("start_job", "{}"), own.shown("start_job", "no JSON")), (None, None));
        let next: Value = serde_json::from_str(&own.with_effort(json!({"messages":[],"reasoning_effort":"auto"}).to_string())).unwrap();
        assert_eq!(next, json!({"messages":[],"reasoning_effort":256}));
        assert_eq!(own.with_effort("[PIVOT_CONTINUE]{}".into()), "[PIVOT_CONTINUE]{}");
    }
}
