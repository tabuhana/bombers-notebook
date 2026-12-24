//! Talking to an AI, the way most of them understand: OpenAI's chat completions.

use std::net::IpAddr;
use std::time::Duration;

use reqwest::redirect::Policy;
use reqwest::{Client, RequestBuilder, Response, StatusCode, Url};
use serde_json::{Value, json};
use shared::{Question, Secret, Speaker};

const CONNECTS_WITHIN: Duration = Duration::from_secs(10);
const LISTS_WITHIN: Duration = Duration::from_secs(20);
/// Some think for minutes before the first word.
const SILENT_FOR: Duration = Duration::from_mins(5);
const LONGEST_REASON: usize = 200;

/// In plain words.
type Trouble = String;

pub struct Ai {
    address: String,
    key: Option<Secret>,
}

/// The way it is kept. Only this PC can be talked to without a lock on the line.
pub fn address(typed: &str) -> Result<String, Trouble> {
    let wrong = "The address has to look like https://name.com/v1";
    let address = Url::parse(typed.trim()).map_err(|_| wrong)?;
    let host = address.host_str().ok_or(wrong)?;
    let ip = host.trim_matches(['[', ']']).parse::<IpAddr>();
    let is_here = host == "localhost" || ip.is_ok_and(|ip| ip.is_loopback());
    match address.scheme() {
        "https" => {}
        "http" if is_here => {}
        "http" => return Err("Only an AI on this PC can do without https".into()),
        _ => return Err(wrong.into()),
    }
    let has_more = !address.username().is_empty()
        || address.password().is_some()
        || address.query().is_some()
        || address.fragment().is_some();
    if has_more {
        return Err("A key goes in its own place, not in the address".into());
    }
    Ok(address.as_str().trim_end_matches('/').into())
}

impl Ai {
    pub fn new(address: String, key: Option<Secret>) -> Self {
        Self { address, key }
    }

    /// Asking which models it has costs nothing, and shows whether the key is right.
    pub async fn models(&self) -> Result<Vec<String>, Trouble> {
        let asked = self.client()?.get(format!("{}/models", self.address));
        let answer = self.send(asked.timeout(LISTS_WITHIN)).await?;
        let list: Value = answer.json().await.map_err(|why| broken(&why))?;
        let models = list["data"].as_array().ok_or("That isn't an AI")?;
        let models = models.iter().filter_map(|model| model["id"].as_str());
        let models: Vec<String> = models.map(Into::into).collect();
        if models.is_empty() {
            return Err("It is there, but has no model yet".into());
        }
        Ok(models)
    }

    pub async fn answer(
        &self,
        model: &str,
        question: &Question,
        mut say: impl FnMut(String),
    ) -> Result<(), Trouble> {
        let rules = question.rules.iter();
        let rules = rules.map(|rules| json!({ "role": "system", "content": rules }));
        let turns = question.turns.iter().map(|turn| {
            let role = match turn.by {
                Speaker::Person => "user",
                Speaker::Ai => "assistant",
            };
            json!({ "role": role, "content": turn.words })
        });
        let messages: Vec<Value> = rules.chain(turns).collect();
        let body = json!({ "model": model, "messages": messages, "stream": true });
        let asked = self
            .client()?
            .post(format!("{}/chat/completions", self.address));
        let mut answer = self.send(asked.json(&body)).await?;
        let mut reader = Reader::default();
        while let Some(part) = answer.chunk().await.map_err(|why| broken(&why))? {
            let read = reader.read(&part, &mut say);
            read.map_err(|why| self.plain(&why))?;
        }
        reader.end(&mut say).map_err(|why| self.plain(&why))
    }

    // Followed, it could take the key and the words somewhere the user never chose.
    fn client(&self) -> Result<Client, Trouble> {
        let client = Client::builder()
            .redirect(Policy::none())
            .no_proxy()
            .connect_timeout(CONNECTS_WITHIN)
            .read_timeout(SILENT_FOR);
        client.build().map_err(|why| broken(&why))
    }

    async fn send(&self, asked: RequestBuilder) -> Result<Response, Trouble> {
        let asked = match &self.key {
            Some(key) => asked.bearer_auth(key.reveal()),
            None => asked,
        };
        let answer = asked.send().await.map_err(|why| broken(&why))?;
        let status = answer.status();
        if status.is_success() {
            return Ok(answer);
        }
        Err(match status {
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN if self.key.is_none() => {
                "This AI needs a key".into()
            }
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => {
                "The AI doesn't accept this key".into()
            }
            StatusCode::NOT_FOUND => "There is no such AI or model at this address".into(),
            StatusCode::TOO_MANY_REQUESTS => {
                "The AI says it is too much for now, or your credit is used up".into()
            }
            status if status.is_redirection() => {
                "This address sends you to another one. Use that one instead".into()
            }
            _ => {
                let said = answer.text().await.unwrap_or_default();
                let said: Option<Value> = serde_json::from_str(&said).ok();
                match said.as_ref().and_then(reason) {
                    Some(said) => self.plain(&format!("The AI says: {said}")),
                    None => format!("The AI couldn't answer ({})", status.as_u16()),
                }
            }
        })
    }

    // Some repeat the key in what they say is wrong with it.
    fn plain(&self, said: &str) -> Trouble {
        let said = match &self.key {
            Some(key) if !key.reveal().is_empty() => said.replace(key.reveal(), "…"),
            _ => said.into(),
        };
        said.chars().take(LONGEST_REASON).collect()
    }
}

fn reason(said: &Value) -> Option<&str> {
    let error = said.get("error")?;
    error["message"].as_str().or_else(|| error.as_str())
}

fn broken(why: &reqwest::Error) -> Trouble {
    let why = if why.is_timeout() {
        "The AI took too long"
    } else if why.is_connect() {
        "The AI can't be reached"
    } else {
        "The AI stopped halfway, or isn't an AI"
    };
    why.into()
}

/// The answer comes in pieces that can end anywhere, even in the middle of a letter.
#[derive(Default)]
struct Reader {
    unread: Vec<u8>,
    is_whole: bool,
}

impl Reader {
    fn read(&mut self, part: &[u8], say: &mut impl FnMut(String)) -> Result<(), Trouble> {
        self.unread.extend_from_slice(part);
        while let Some(end) = self.unread.iter().position(|byte| *byte == b'\n') {
            let line: Vec<u8> = self.unread.drain(..=end).collect();
            self.line(&String::from_utf8_lossy(&line), say)?;
        }
        Ok(())
    }

    fn end(mut self, say: &mut impl FnMut(String)) -> Result<(), Trouble> {
        self.read(b"\n", say)?;
        match self.is_whole {
            true => Ok(()),
            false => Err("The AI stopped halfway".into()),
        }
    }

    fn line(&mut self, line: &str, say: &mut impl FnMut(String)) -> Result<(), Trouble> {
        let Some(said) = line.strip_prefix("data:").map(str::trim) else {
            return Ok(());
        };
        if said == "[DONE]" {
            self.is_whole = true;
            return Ok(());
        }
        let said: Value =
            serde_json::from_str(said).map_err(|_| "The AI said something Bombers can't read")?;
        if let Some(why) = reason(&said) {
            return Err(format!("The AI says: {why}"));
        }
        let choice = &said["choices"][0];
        if let Some(words) = choice["delta"]["content"]
            .as_str()
            .filter(|it| !it.is_empty())
        {
            say(words.into());
        }
        match choice["finish_reason"].as_str() {
            Some("length") => Err("The answer got too long, so the end is missing".into()),
            Some("content_filter") => Err("The AI wouldn't answer this".into()),
            Some(_) => {
                self.is_whole = true;
                Ok(())
            }
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_this_pc_goes_without_a_lock() {
        for (typed, kept) in [
            (" https://ai.example/v1/ ", "https://ai.example/v1"),
            ("http://localhost:11434/v1", "http://localhost:11434/v1"),
            ("http://127.0.0.1:1234/v1", "http://127.0.0.1:1234/v1"),
            ("http://[::1]:1234/v1", "http://[::1]:1234/v1"),
        ] {
            assert_eq!(address(typed).as_deref(), Ok(kept));
        }
        for typed in [
            "",
            "ai.example",
            "http://ai.example/v1",
            "http://localhost.ai.example/v1",
            "http://192.168.1.5/v1",
            "file:///c:/ai",
            "https://key@ai.example/v1",
            "https://ai.example/v1?key=1",
        ] {
            assert!(address(typed).is_err(), "{typed}");
        }
    }

    fn read(said: &[u8], step: usize) -> (String, Result<(), Trouble>) {
        let (mut heard, mut reader) = (String::new(), Reader::default());
        let mut say = |words: String| heard.push_str(&words);
        for part in said.chunks(step) {
            if let Err(why) = reader.read(part, &mut say) {
                return (heard, Err(why));
            }
        }
        let end = reader.end(&mut say);
        (heard, end)
    }

    #[test]
    fn an_answer_is_whole_however_it_is_cut() {
        let said = ": hello\r\n\r\ndata: {\"choices\":[{\"delta\":{\"role\":\"assistant\",\"content\":\"\"}}]}\r\n\r\n\
            data: {\"choices\":[{\"delta\":{\"content\":\"Caf\u{e9} \"}}]}\n\n\
            data: {\"choices\":[{\"delta\":{\"content\":\"\u{1f36a}\"},\"finish_reason\":\"stop\"}]}\n\n\
            data: {\"choices\":[]}\n\ndata: [DONE]";
        for step in 1..said.len() {
            assert_eq!(
                read(said.as_bytes(), step),
                ("Caf\u{e9} \u{1f36a}".into(), Ok(()))
            );
        }
    }

    #[test]
    fn half_an_answer_isnt_passed_off_as_one() {
        let start = "data: {\"choices\":[{\"delta\":{\"content\":\"Yes\"}}]}\n\n";
        for (rest, why) in [
            ("", "halfway"),
            (
                "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"length\"}]}\n",
                "too long",
            ),
            (
                "data: {\"error\":{\"message\":\"overloaded\"}}\n",
                "overloaded",
            ),
            ("data: <html>\n", "can't read"),
        ] {
            let (heard, end) = read(format!("{start}{rest}").as_bytes(), 7);
            assert_eq!(heard, "Yes");
            assert!(end.unwrap_err().contains(why), "{why}");
        }
    }
}
