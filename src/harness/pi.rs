//! Pi. Its extension (harness/pi/chan.ts) passes events here, and the answer back into the session.

use super::{Event, Harness, Moment, moment};
use serde_json::Value;
use std::process::Command;

pub struct Pi;

impl Harness for Pi {
    fn name(&self) -> &'static str {
        "pi"
    }
    fn moment(&self, event: &str, input: &Value) -> Option<Moment> {
        let event = match event {
            "opened" => Event::Opened,
            "started" => Event::Started,
            "step" => Event::Step,
            "ended" => Event::Ended,
            "closed" => Event::Closed,
            _ => return None,
        };
        moment(event, input)
    }
    fn during(&self, _: Event, text: &str) -> String {
        text.into()
    }
    fn resume(&self, session: &str, prompt: &str) -> Command {
        let mut c = Command::new("pi");
        c.args(["-p", "--session", session, prompt]);
        c
    }
}
