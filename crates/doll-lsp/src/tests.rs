//! The server driven the way an editor drives it, over an in-memory connection.

use super::*;
use serde_json::{Value, json};
use std::time::Duration;

struct Editor {
    client: Connection,
    server: Option<std::thread::JoinHandle<Result<(), String>>>,
    next_id: i32,
}

impl Editor {
    fn start() -> Editor {
        let (server_side, client) = Connection::memory();
        let server = std::thread::spawn(move || serve(&server_side));
        let mut editor = Editor {
            client,
            server: Some(server),
            next_id: 0,
        };
        let init = editor.request("initialize", json!({ "capabilities": {} }));
        assert!(
            init["capabilities"]["hoverProvider"]
                .as_bool()
                .unwrap_or(false)
        );
        editor.notify("initialized", json!({}));
        editor
    }

    fn notify(&self, method: &str, params: Value) {
        self.client
            .sender
            .send(Message::Notification(Notification::new(
                method.into(),
                params,
            )))
            .expect("send");
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        self.next_id += 1;
        let id = RequestId::from(self.next_id);
        self.client
            .sender
            .send(Message::Request(Request::new(
                id.clone(),
                method.into(),
                params,
            )))
            .expect("send");
        loop {
            match self.receive() {
                Message::Response(r) if r.id == id => {
                    assert!(r.error.is_none(), "{:?}", r.error);
                    return r.result.unwrap_or(Value::Null);
                }
                _ => {}
            }
        }
    }

    fn receive(&self) -> Message {
        self.client
            .receiver
            .recv_timeout(Duration::from_secs(20))
            .expect("the server answers")
    }

    /// The next problems published for `uri`.
    fn problems(&self, uri: &Url) -> Vec<Value> {
        loop {
            if let Message::Notification(n) = self.receive()
                && n.method == "textDocument/publishDiagnostics"
                && n.params["uri"] == json!(uri)
            {
                return n.params["diagnostics"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default();
            }
        }
    }

    fn open(&self, uri: &Url, text: &str) {
        self.notify(
            "textDocument/didOpen",
            json!({ "textDocument": { "uri": uri, "languageId": "doll", "version": 1, "text": text } }),
        );
    }

    fn change(&self, uri: &Url, text: &str) {
        self.notify(
            "textDocument/didChange",
            json!({ "textDocument": { "uri": uri, "version": 2 }, "contentChanges": [{ "text": text }] }),
        );
    }

    fn at(&mut self, method: &str, uri: &Url, line: u32, character: u32) -> Value {
        self.request(
            method,
            json!({ "textDocument": { "uri": uri }, "position": { "line": line, "character": character } }),
        )
    }
}

impl Drop for Editor {
    fn drop(&mut self) {
        if std::thread::panicking() {
            return;
        }
        let _ = self.request("shutdown", Value::Null);
        self.notify("exit", Value::Null);
        if let Some(server) = self.server.take() {
            let _ = server.join();
        }
    }
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("doll-lsp-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("scratch folder");
    dir
}

#[test]
fn problems_appear_and_go_as_you_type() {
    let dir = scratch("problems");
    let uri = Url::from_file_path(dir.join("shop.doll")).unwrap();
    let mut editor = Editor::start();

    editor.open(&uri, "price is 10 USD;\ntotal is price + 5 EUR;\n");
    let problems = editor.problems(&uri);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(
        problems[0]["message"]
            .as_str()
            .unwrap()
            .contains("USD and EUR")
    );
    assert_eq!(problems[0]["range"]["start"]["line"], 1);

    editor.change(&uri, "price is 10 USD;\ntotal is price + 5 USD;\n");
    assert!(editor.problems(&uri).is_empty());

    // Hover says what a name is; definition goes where it was named.
    let hover = editor.at("textDocument/hover", &uri, 1, 11);
    assert_eq!(hover["contents"]["value"], "`price`: an amount in USD");
    let def = editor.at("textDocument/definition", &uri, 1, 11);
    assert_eq!(def["range"]["start"], json!({ "line": 0, "character": 0 }));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn grammar_problems_and_library_help() {
    let dir = scratch("grammar");
    let uri = Url::from_file_path(dir.join("a.doll")).unwrap();
    let mut editor = Editor::start();
    editor.open(&uri, "use maths;\nshow sin(pi / 6);\nx = 5;\n");
    let problems = editor.problems(&uri);
    assert!(
        problems[0]["message"].as_str().unwrap().contains("`=`"),
        "{problems:?}"
    );
    let hover = editor.at("textDocument/hover", &uri, 1, 6);
    assert!(
        hover["contents"]["value"]
            .as_str()
            .unwrap()
            .contains("module `maths`")
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn completion_offers_names_keywords_and_library() {
    let dir = scratch("completion");
    let uri = Url::from_file_path(dir.join("a.doll")).unwrap();
    let mut editor = Editor::start();
    editor.open(
        &uri,
        "formula double(x as whole) { answer x * 2; }\nsavings is 5 USD;\n",
    );
    editor.problems(&uri);
    let items = editor.at("textDocument/completion", &uri, 2, 0);
    let labels: Vec<&str> = items
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["label"].as_str().unwrap())
        .collect();
    for wanted in ["double", "savings", "formula", "npv", "finance"] {
        assert!(labels.contains(&wanted), "no {wanted} in {labels:?}");
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn problems_in_used_files_and_definitions_across_files() {
    let dir = scratch("files");
    std::fs::write(
        dir.join("loans.doll"),
        "shared formula fee(amount as money) {\n    answer amount * 2%;\n}\n",
    )
    .unwrap();
    let uri = Url::from_file_path(dir.join("main.doll")).unwrap();
    let mut editor = Editor::start();
    editor.open(&uri, "use \"loans.doll\";\nshow fee(100 USD);\n");
    assert!(editor.problems(&uri).is_empty());
    let hover = editor.at("textDocument/hover", &uri, 1, 6);
    assert_eq!(
        hover["contents"]["value"],
        "`fee`: a formula that gives an amount in USD"
    );
    let def = editor.at("textDocument/definition", &uri, 1, 6);
    assert!(
        def["uri"].as_str().unwrap().ends_with("loans.doll"),
        "{def}"
    );
    assert_eq!(def["range"]["start"]["line"], 0);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn formatting_returns_one_edit() {
    let dir = scratch("format");
    let uri = Url::from_file_path(dir.join("a.doll")).unwrap();
    let mut editor = Editor::start();
    editor.open(&uri, "show  1+1 ;\n");
    editor.problems(&uri);
    let edits = editor.request(
        "textDocument/formatting",
        json!({ "textDocument": { "uri": uri }, "options": { "tabSize": 4, "insertSpaces": true } }),
    );
    assert_eq!(edits[0]["newText"], "show 1 + 1;\n");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn problems_land_on_the_editors_own_address() {
    let dir = scratch("address");
    let plain = Url::from_file_path(dir.join("shop.doll")).unwrap();
    // VS Code on Windows writes the drive as `c%3A`.
    let uri = Url::parse(
        &plain
            .as_str()
            .replacen(":/", "%3A/", 2)
            .replacen("file%3A", "file:", 1),
    )
    .unwrap_or(plain);
    let mut editor = Editor::start();
    editor.open(
        &uri,
        "price is 10 USD;
total is price + 5 EUR;
",
    );
    assert_eq!(editor.problems(&uri).len(), 1);
    let hover = editor.at("textDocument/hover", &uri, 1, 11);
    assert_eq!(hover["contents"]["value"], "`price`: an amount in USD");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn positions_count_utf16_units() {
    let text = "show \"€x\";\nab";
    let p = position(text, text.find('x').unwrap());
    assert_eq!((p.line, p.character), (0, 7));
    assert_eq!(offset(text, p), text.find('x').unwrap());
    assert_eq!(offset(text, Position::new(1, 1)), text.len() - 1);
}
