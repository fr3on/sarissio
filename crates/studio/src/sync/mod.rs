//! Chats from your computers, kept by the web app.
//!
//! `sarissio sync` runs on a computer (`agent`): it tells the server which projects it
//! has, and sends the chats of the ones you switched on there, secrets removed, to the
//! web app's API with a sync key made in the app. `store` is the server's side.

mod agent;
mod fetch;
mod full;
mod screen;
mod service;
mod sources;
mod store;
mod upload;

pub use agent::run;
pub use fetch::run as import;
pub use full::{list as full_chats, read as full_chat};
pub use store::{choose, options, overview, receive};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::claude::Store;
    use crate::jv::Json;

    #[test]
    fn only_switched_on_projects_are_kept_and_off_removes_them() {
        let folder = std::env::temp_dir().join(format!("sync-{}", std::process::id()));
        let store = Store {
            projects: folder.join("none"),
            db: folder.join("history.db"),
        };
        let say = |text: &str| receive(&store, &Json::parse(text).unwrap()).unwrap();
        let chat = r#"{"computer":"mac","chats":[{"tool":"opencode","project":"/w","key":"s1","title":"Fix","folder":"/w","stamp":"1:a","rows":[{"uid":"m.0","date":"2026-12-22 10:00","who":"user","body":"tokenizer bug"}]}]}"#;
        say(r#"{"computer":"mac","sources":[{"tool":"opencode","project":"/w","chats":1,"bytes":13}]}"#);
        say(chat);
        assert!(store.chats().unwrap().is_empty(), "not switched on yet");
        let pick = |on: bool| {
            Json::parse(&format!(
                r#"{{"computer":"mac","tool":"opencode","project":"/w","enabled":{on}}}"#
            ))
            .unwrap()
        };
        choose(&store, &pick(true)).unwrap();
        say(chat);
        let answer = say(chat); // sending again changes nothing
        assert_eq!(
            answer
                .get("stamps")
                .and_then(|s| s.get("opencode/s1"))
                .and_then(Json::as_str),
            Some("1:a")
        );
        let chats = store.chats().unwrap();
        assert_eq!((chats.len(), chats[0].source, chats[0].records), (1, "opencode", 1));
        assert_eq!(store.search("\"tokenizer\"", "", ("", "9999"), 5).unwrap().len(), 1);
        // What an older sync program sends with a password in it is stored without.
        let secret = "q7Zk".repeat(2); // made up
        say(&chat.replace("tokenizer bug", &format!("sshpass -p {secret} ssh h")));
        assert!(store
            .search(&format!("\"{secret}\""), "", ("", "9999"), 5)
            .unwrap()
            .is_empty());
        assert_eq!(store.search("\"sshpass\"", "", ("", "9999"), 5).unwrap().len(), 1);
        say(chat);
        choose(&store, &pick(false)).unwrap();
        assert!(
            store.chats().unwrap().is_empty() && store.search("\"tokenizer\"", "", ("", "9999"), 5).unwrap().is_empty()
        );
        std::fs::remove_dir_all(folder).unwrap();
    }
}
