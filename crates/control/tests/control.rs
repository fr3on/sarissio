//! The server helper against a made-up home, a pretend systemctl and a pretend engine.
use std::io::{Read, Write};
use std::net::TcpListener;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::{env, fs};

/// Answers like the model server with two models loaded, so stats need a model named:
/// healthy unless the settings file asks for 16 slots.
fn engine(yaml: std::path::PathBuf) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut request = [0; 4096];
            let len = stream.read(&mut request).unwrap();
            let chat = request[..len].starts_with(b"POST");
            let file = fs::read_to_string(&yaml).unwrap();
            // A pair that hangs: no answer until the first model is loaded ahead.
            if chat && file.contains("hang.rad") && !file.contains("preload: true") {
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_secs(5));
                    drop(stream);
                });
                continue;
            }
            let broken = file.contains("max-num-seqs: 16");
            let health = request[..len].starts_with(b"GET /health ");
            let unnamed = !chat && !health && !request[..len].starts_with(b"GET /stats?model=qwen4 ");
            let status = if unnamed { "400 Bad Request" } else { "200 OK" };
            // One and a half chats of room pushes the second model off the card; less fits.
            let second = if file.contains("min-tokens: 393216") {
                "unloaded"
            } else {
                "resident"
            };
            let health_body = format!(r#"{{"models":{{"d1":"{second}"}}}}"#);
            let total = if file.contains("# set by Sarissio") { 2000 } else { 1000 };
            let stats = format!(r#"{{"running":0,"version":"t","kv_tokens_total":{total}}}"#);
            let body = match (chat, broken) {
                (false, _) if health => &health_body,
                (false, _) => &stats,
                (true, false) => r#"{"choices":[{"message":{"content":"Ready."}}]}"#,
                (true, true) => r#"{"choices":[{"message":{"content":""}}]}"#,
            };
            let _ = write!(
                stream,
                "HTTP/1.0 {status}\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            );
        }
    });
    address
}

fn call(home: &Path, engine: &str, action: &str, input: &str) -> String {
    let path = format!("{}:{}", home.join("bin").display(), env::var("PATH").unwrap());
    let mut child = Command::new(env!("CARGO_BIN_EXE_sarissio-control"))
        .arg(action)
        .envs([
            ("STUDIO_CARDS", "2"),
            ("STUDIO_LOAD_LIMIT", "2"),
            ("STUDIO_VRAM", "1000"),
            ("HOME", home.to_str().unwrap()),
            ("PATH", &path),
            ("STUDIO_ENGINE", engine),
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
    String::from_utf8(child.wait_with_output().unwrap().stdout).unwrap()
}

#[test]
fn settings_are_checked_applied_and_restored() {
    let home = env::temp_dir().join(format!("studio-test-{}", std::process::id()));
    for folder in ["bin", ".local/share/sarissio/engine", ".config/sarissio"] {
        fs::create_dir_all(home.join(folder)).unwrap();
    }
    let systemctl = home.join("bin/systemctl");
    fs::write(
        &systemctl,
        "#!/bin/sh\necho \"$@\" >>\"$HOME/calls\"\necho ActiveState=active\n",
    )
    .unwrap();
    fs::set_permissions(&systemctl, fs::Permissions::from_mode(0o755)).unwrap();
    let yaml = home.join(".config/sarissio/sarissio-engine.yaml");
    let env_file = home.join(".config/sarissio/sarissio-gateway.env");
    let start = "server:\n  model: /x/a.rad\n  max-num-seqs: 8\n  max-model-len: 262144\n  gpu-headroom-mib:  384\n";
    fs::write(&yaml, start).unwrap();
    fs::write(&env_file, "LISTEN=127.0.0.1:1\nTHRESHOLD=0.6\n").unwrap();
    for model in ["a.rad", "b.rad"] {
        fs::write(home.join(".local/share/sarissio/engine").join(model), "x").unwrap();
    }
    let engine = engine(yaml.clone());
    let run = |action: &str, input: &str| call(&home, &engine, action, input);
    let calls = || fs::read_to_string(home.join("calls")).unwrap_or_default();

    for bad in [
        r#"{"seqs":33}"#,
        r#"{"context":1000}"#,
        r#"{"headroom":95}"#,
        r#"{"threshold":0.1}"#,
        r#"{"model":"../a.rad"}"#,
    ] {
        assert!(
            run("apply", &format!(r#"{{"settings":{bad}}}"#)).contains("error"),
            "{bad}"
        );
    }
    assert!(run("nonsense", "").contains("unknown action"));
    assert!(run("control", r#"{"service":"sshd","verb":"stop"}"#).contains("unknown service"));
    assert_eq!(fs::read_to_string(&yaml).unwrap(), start);
    assert_eq!(calls(), "");

    // HTTPS needs a certificate and no restart; turning it off takes the certificate away.
    let done = run("apply", r#"{"settings":{"https":true}}"#);
    assert!(done.contains(r#""restarted_engine":false"#), "{done}");
    assert!(run("status", "").contains(r#""https":true"#));
    assert!(!calls().contains("restart"));
    run("apply", r#"{"settings":{"https":false}}"#);
    assert!(run("status", "").contains(r#""https":false"#));

    // Only the threshold: the engine is left running.
    let done = run("apply", r#"{"settings":{"threshold":0.7}}"#);
    assert!(done.contains(r#""restarted_engine":false"#), "{done}");
    assert!(fs::read_to_string(&env_file).unwrap().contains("THRESHOLD=0.7\n"));
    assert!(!calls().contains("restart sarissio-engine"));

    let done = run("apply", r#"{"settings":{"model":"b.rad","context":131072}}"#);
    assert!(done.contains(r#""restarted_engine":true"#), "{done}");
    for call in [
        "--user reset-failed sarissio-engine\n",
        "--user restart sarissio-engine\n",
        "--user restart sarissio-gateway\n",
    ] {
        assert!(calls().contains(call), "{call}");
    }
    let now = fs::read_to_string(&yaml).unwrap();
    assert!(
        now.contains("max-model-len: 131072\n") && now.contains(".local/share/sarissio/engine/b.rad\n"),
        "{now}"
    );
    // How long that took is kept for the next time this is loaded.
    let status = run("status", "");
    assert!(status.contains(r#""loads":{"b.rad|":"#), "{status}");

    // A setting the engine cannot answer with is undone.
    let done = run("apply", r#"{"settings":{"seqs":16}}"#);
    assert!(
        done.contains(r#""restored":true"#) && done.contains(r#""ok":true"#),
        "{done}"
    );
    assert_eq!(fs::read_to_string(&yaml).unwrap(), now);

    // The heartbeat is the engine's; the timeout and key are the gateway's.
    let done = run("apply", r#"{"settings":{"keepalive":5}}"#);
    assert!(done.contains(r#""restarted_engine":true"#), "{done}");
    assert!(fs::read_to_string(&yaml)
        .unwrap()
        .contains("scheduler:\n  keepalive: 5s"));
    let done = run("apply", r#"{"settings":{"timeout":300}}"#);
    assert!(done.contains(r#""restarted_engine":false"#), "{done}");
    assert!(fs::read_to_string(&env_file)
        .unwrap()
        .contains("GATEWAY_EXTRA=--timeout 300\n"));
    assert!(run("key", "").contains("error"), "no key while it is off");
    for bad in [
        r#"{"listen":"0.0.0.0:9000"}"#,
        r#"{"listen":"127.0.0.1:25603"}"#,
        r#"{"listen":"203.0.113.7:9000"}"#,
        r#"{"keepalive":0}"#,
        r#"{"timeout":5}"#,
    ] {
        assert!(
            run("apply", &format!(r#"{{"settings":{bad}}}"#)).contains("error"),
            "{bad}"
        );
    }
    // Nothing answers at the pretend address with a key, so the change is undone.
    let before = fs::read_to_string(&env_file).unwrap();
    let done = run("apply", r#"{"settings":{"auth":true}}"#);
    assert!(done.contains(r#""restored":true"#), "{done}");
    assert_eq!(fs::read_to_string(&env_file).unwrap(), before);
    // With an engine change too, both files and both services go back.
    let done = run("apply", r#"{"settings":{"seqs":12,"auth":true}}"#);
    assert!(done.contains(r#""restored":true"#), "{done}");
    assert_eq!(fs::read_to_string(&env_file).unwrap(), before);
    assert!(fs::read_to_string(&yaml).unwrap().contains("max-num-seqs: 8"));
    let kept = fs::read_to_string(&yaml).unwrap();
    let done = run("apply", r#"{"rehearse":true,"settings":{}}"#);
    assert!(done.contains(r#""restored":true"#), "{done}");
    assert_eq!(fs::read_to_string(&yaml).unwrap(), kept);

    assert!(run("status", "").contains(r#""seqs":8"#));
    assert!(run("config", "").contains("max-num-seqs: 8"));
    // A decision model is added beside the first and taken out again.
    let folder = home.join(".local/share/sarissio/engine");
    fs::write(folder.join("d.rad"), "x").unwrap();
    fs::write(folder.join("d.json"), r#"{"task":"decision"}"#).unwrap();
    for bad in [r#"{"second":"a.rad"}"#, r#"{"model":"d.rad"}"#] {
        assert!(
            run("apply", &format!(r#"{{"settings":{bad}}}"#)).contains("error"),
            "{bad}"
        );
    }
    let listed = run("models", "");
    assert!(!listed.contains("d.rad"));
    assert!(
        listed.contains(r#""abilities":{"#) && listed.contains(r#""vision":"#),
        "{listed}"
    );
    let alone = fs::read_to_string(&yaml).unwrap();
    let listed = "memory:\n  gpu-headroom-mib: 384\nmodels:\n  qwen4:\n    model: /x/a.rad\n    max-model-len: 262144\n    max-num-seqs: 8\n";
    fs::write(
        &yaml,
        listed.replace("/x/a.rad", &folder.join("a.rad").display().to_string()),
    )
    .unwrap();
    let before = fs::read_to_string(&yaml).unwrap();
    let done = run("apply", r#"{"settings":{"second":"d.rad"}}"#);
    assert!(done.contains(r#""restarted_engine":true"#), "{done}");
    let now = fs::read_to_string(&yaml).unwrap();
    assert!(now.contains("  d1:\n") && now.contains("engine/d.rad\n"), "{now}");
    // It is given a minimum of its own cache, or long prompts are refused.
    assert!(
        now.contains("max-num-seqs: 4\n    flex: {kv: {min-tokens: 8192}}\n"),
        "{now}"
    );
    // The first model asks for more room: the bigger try lost the second, so the smaller holds.
    assert!(
        now.contains("    flex: {kv: {min-tokens: 327680}}  # set by Sarissio"),
        "{now}"
    );
    assert!(run("status", "").contains(r#""second":"d.rad""#));
    // An amount of chat memory can be chosen, and handed back to automatic.
    assert!(run("apply", r#"{"settings":{"room":70000}}"#).contains("at least one full chat"));
    run("apply", r#"{"settings":{"room":900000}}"#);
    assert!(run("status", "").contains(r#""room":900000"#));
    run("apply", r#"{"settings":{"room":0}}"#);
    assert!(run("status", "").contains(r#""room":0"#));

    // The spare memory can be left alone, and taken again.
    run("apply", r#"{"settings":{"spare":false}}"#);
    let left = fs::read_to_string(&yaml).unwrap();
    assert!(
        left.starts_with("# Sarissio: spare memory left unused") && !left.contains("# set by Sarissio"),
        "{left}"
    );
    assert!(run("status", "").contains(r#""spare":false"#));
    run("apply", r#"{"settings":{"spare":true}}"#);
    assert!(!fs::read_to_string(&yaml).unwrap().contains("left unused"));
    // Two cards: a model on each, then one model over both.
    run("apply", r#"{"settings":{"split":"each"}}"#);
    let each = fs::read_to_string(&yaml).unwrap();
    assert!(
        each.contains("cards: [0]  # Sarissio split: each") && each.contains("cards: [1]  # Sarissio split: each"),
        "{each}"
    );
    assert!(!each.contains("# set by Sarissio"), "{each}");
    assert!(run("status", "").contains(r#""split":"each""#));
    run("apply", r#"{"settings":{"split":"pool"}}"#);
    let pool = fs::read_to_string(&yaml).unwrap();
    assert!(
        pool.contains("tp: 2  # Sarissio split: pool") && !pool.contains("cards:"),
        "{pool}"
    );
    run("apply", r#"{"settings":{"split":""}}"#);
    // A model too big for the card beside the second is loaded alone, and the second is
    // not added to it.
    fs::write(folder.join("big.rad"), [0; 2000]).unwrap();
    run("apply", r#"{"settings":{"split":"one","model":"big.rad"}}"#);
    let status = run("status", "");
    assert!(
        status.contains(r#""model":"big.rad""#) && status.contains(r#""second":"""#),
        "{status}"
    );
    assert!(run("apply", r#"{"settings":{"second":"d.rad"}}"#).contains("does not fit"));
    run("apply", r#"{"settings":{"split":"","model":"a.rad","second":"d.rad"}}"#);

    run("apply", r#"{"settings":{"second":""}}"#);
    assert_eq!(fs::read_to_string(&yaml).unwrap(), before);
    fs::write(&yaml, alone).unwrap();

    // What was done is in the history.
    let past = run("history", r#"{"minutes":60}"#);
    assert!(
        past.contains("settings ") && past.contains("failed, the old settings are back"),
        "{past}"
    );
    // A second model listed after the first keeps its own settings.
    let listed = "memory:\n  gpu-headroom-mib: 384\nmodels:\n  qwen4:\n    model: /x/a.rad\n    max-model-len: 262144\n    max-num-seqs: 8\n  d1:\n    model: /x/d1.rad\n    max-model-len: 4096\n    max-num-seqs: 4\n";
    fs::write(&yaml, listed).unwrap();
    let done = run("apply", r#"{"settings":{"context":131072,"seqs":2,"headroom":512}}"#);
    assert!(done.contains(r#""ok":true"#), "{done}");
    let now = fs::read_to_string(&yaml).unwrap();
    assert!(
        now.contains("gpu-headroom-mib: 512\n") && now.contains("max-model-len: 131072\n    max-num-seqs: 2\n  d1:"),
        "{now}"
    );
    assert!(
        now.ends_with("  d1:\n    model: /x/d1.rad\n    max-model-len: 4096\n    max-num-seqs: 4\n"),
        "{now}"
    );
    fs::remove_dir_all(&home).unwrap();
}

#[test]
fn what_was_added_to_the_gateway_by_hand_is_kept() {
    let home = env::temp_dir().join(format!("studio-extra-{}", std::process::id()));
    for folder in ["bin", ".local/share/sarissio/engine", ".config/sarissio"] {
        fs::create_dir_all(home.join(folder)).unwrap();
    }
    let systemctl = home.join("bin/systemctl");
    fs::write(&systemctl, "#!/bin/sh\necho ActiveState=active\n").unwrap();
    fs::set_permissions(&systemctl, fs::Permissions::from_mode(0o755)).unwrap();
    let yaml = home.join(".config/sarissio/sarissio-engine.yaml");
    let env_file = home.join(".config/sarissio/sarissio-gateway.env");
    let own = home.join("my-key");
    fs::write(&own, "my-own-key\n").unwrap();
    fs::write(
        &yaml,
        "server:\n  model: /x/a.rad\n  max-num-seqs: 8\n  max-model-len: 262144\n  gpu-headroom-mib: 384\n",
    )
    .unwrap();
    let extra = format!("--key-file {} --model-name mine", own.display());
    fs::write(&env_file, format!("LISTEN=127.0.0.1:1\nGATEWAY_EXTRA={extra}\n")).unwrap();
    fs::write(home.join(".local/share/sarissio/engine/a.rad"), "x").unwrap();
    let engine = engine(yaml.clone());
    let run = |action: &str, input: &str| call(&home, &engine, action, input);

    let done = run("apply", r#"{"settings":{"threshold":0.7}}"#);
    assert!(done.contains(r#""ok":true"#), "{done}");
    let written = fs::read_to_string(&env_file).unwrap();
    let line = written.lines().find(|l| l.starts_with("GATEWAY_EXTRA=")).unwrap();
    assert!(line.contains(&format!("--key-file {}", own.display())), "{line}");
    assert!(
        line.contains("--model-name mine") && line.contains("--timeout 120"),
        "{line}"
    );
    assert!(run("key", "").contains("my-own-key"), "the key shown is the one in use");
    assert!(!home.join(".config/sarissio/api-key").exists(), "no second key");
    fs::remove_dir_all(&home).unwrap();
}

#[test]
fn a_restart_that_fails_is_not_taken_for_success() {
    let home = env::temp_dir().join(format!("studio-restart-{}", std::process::id()));
    for folder in ["bin", ".local/share/sarissio/engine", ".config/sarissio"] {
        fs::create_dir_all(home.join(folder)).unwrap();
    }
    let systemctl = home.join("bin/systemctl");
    let yaml = home.join(".config/sarissio/sarissio-engine.yaml");
    let env_file = home.join(".config/sarissio/sarissio-gateway.env");
    let start = "server:\n  model: /x/a.rad\n  max-num-seqs: 8\n  max-model-len: 262144\n  gpu-headroom-mib: 384\n";
    let gateway = "LISTEN=127.0.0.1:1\nTHRESHOLD=0.6\n";
    fs::write(home.join(".local/share/sarissio/engine/a.rad"), "x").unwrap();
    let engine = engine(yaml.clone());
    // The old engine keeps answering, so only the exit code tells.
    for (unit, change) in [("engine", r#"{"seqs":12}"#), ("gateway", r#"{"threshold":0.7}"#)] {
        fs::write(
            &systemctl,
            format!("#!/bin/sh\ncase \"$*\" in *'restart sarissio-{unit}'*) echo no >&2; exit 1;; esac\necho ActiveState=active\n"),
        )
        .unwrap();
        fs::set_permissions(&systemctl, fs::Permissions::from_mode(0o755)).unwrap();
        fs::write(&yaml, start).unwrap();
        fs::write(&env_file, gateway).unwrap();
        let done = call(&home, &engine, "apply", &format!(r#"{{"settings":{change}}}"#));
        assert!(done.contains("error"), "{unit}: {done}");
        assert_eq!(fs::read_to_string(&yaml).unwrap(), start, "{unit}");
        assert_eq!(fs::read_to_string(&env_file).unwrap(), gateway, "{unit}");
    }
    fs::remove_dir_all(&home).unwrap();
}

#[test]
fn start_at_boot_names_both_services() {
    let home = env::temp_dir().join(format!("studio-boot-{}", std::process::id()));
    fs::create_dir_all(home.join("bin")).unwrap();
    let systemctl = home.join("bin/systemctl");
    fs::write(&systemctl, "#!/bin/sh\necho \"$@\" >>\"$HOME/calls\"\n").unwrap();
    fs::set_permissions(&systemctl, fs::Permissions::from_mode(0o755)).unwrap();
    call(&home, "127.0.0.1:1", "boot", r#"{"on":true}"#);
    call(&home, "127.0.0.1:1", "boot", "{}");
    let calls = fs::read_to_string(home.join("calls")).unwrap();
    assert_eq!(
        calls,
        "--user enable sarissio-engine sarissio-gateway\n--user disable sarissio-engine sarissio-gateway\n"
    );
    fs::remove_dir_all(home).unwrap();
}

#[test]
fn updates_are_listed_and_started_from_the_checkout_only() {
    let home = env::temp_dir().join(format!("studio-update-{}", std::process::id()));
    let data = home.join(".local/share/sarissio");
    fs::create_dir_all(home.join("bin")).unwrap();
    fs::create_dir_all(home.join(".config/sarissio")).unwrap();
    fs::create_dir_all(&data).unwrap();
    for (name, script) in [
        ("systemctl", "echo inactive\n"),
        ("systemd-run", "echo \"$@\" >>\"$HOME/started\"\n"),
        ("npm", "exit 0\n"),
    ] {
        let path = home.join("bin").join(name);
        fs::write(&path, format!("#!/bin/sh\n{script}")).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    }
    let git = |folder: &Path, args: &[&str]| {
        let done = Command::new("git")
            .args([
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(["-c", "init.defaultBranch=main", "-C"])
            .arg(folder)
            .args(args)
            .output()
            .unwrap();
        assert!(
            done.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&done.stderr)
        );
        String::from_utf8(done.stdout).unwrap()
    };
    let (origin, source) = (home.join("origin"), home.join("source"));
    fs::create_dir_all(&origin).unwrap();
    git(&origin, &["init", "-q"]);
    git(&origin, &["commit", "-q", "--allow-empty", "-m", "first"]);
    git(&home, &["clone", "-q", "origin", "source"]);
    fs::write(data.join("version"), git(&source, &["rev-parse", "HEAD"])).unwrap();
    let run = |input: &str| call(&home, "127.0.0.1:1", "update", input);

    // Without a checkout, the releases are followed.
    let curl = home.join("bin/curl");
    fs::write(
        &curl,
        "#!/bin/sh\necho '{\"tag_name\":\"v0.10.0\",\"body\":\"Faster.\\nSafer.\"}'\n",
    )
    .unwrap();
    fs::set_permissions(&curl, fs::Permissions::from_mode(0o755)).unwrap();
    let found = run(r#"{"do":"check"}"#);
    assert!(found.contains(r#""behind":1"#) && found.contains("Safer."), "{found}");
    assert!(run(r#"{"do":"run"}"#).contains("by hand once"));
    let script = data.join("update-release.sh");
    fs::write(&script, "").unwrap();
    let version = fs::read_to_string(data.join("version")).unwrap();
    for (here, behind) in [("v0.9.9", 1), ("v0.10.0", 0), ("v1.0.0", 0)] {
        fs::write(data.join("version"), here).unwrap();
        let found = run(r#"{"do":"check"}"#);
        assert!(found.contains(&format!(r#""behind":{behind}"#)), "{here}: {found}");
    }
    assert!(run(r#"{"do":"run"}"#).contains("nothing to install"));
    fs::write(data.join("version"), "v0.9.9").unwrap();
    assert!(run(r#"{"do":"run","latest":"v6.6.6"}"#).contains(r#""started":true"#));
    let command = fs::read_to_string(home.join("started")).unwrap();
    assert!(
        command.ends_with(&format!("bash {} v0.10.0\n", script.display())),
        "{command}"
    );
    fs::remove_file(home.join("started")).unwrap();
    fs::write(data.join("version"), version).unwrap();
    fs::write(data.join("checkout"), source.display().to_string()).unwrap();
    assert!(run(r#"{"do":"check"}"#).contains(r#""behind":0"#));
    assert!(run(r#"{"do":"run"}"#).contains("nothing to install"));

    git(&origin, &["commit", "-q", "--allow-empty", "-m", "second change"]);
    let found = run(r#"{"do":"check"}"#);
    assert!(
        found.contains(r#""behind":1"#) && found.contains("second change"),
        "{found}"
    );
    assert!(!home.join("started").exists());
    let started = run(r#"{"do":"run","source":"/tmp/elsewhere"}"#);
    assert!(started.contains(r#""started":true"#), "{started}");
    let command = fs::read_to_string(home.join("started")).unwrap();
    assert_eq!(
        command,
        format!(
            "--user --collect --quiet --unit=sarissio-update bash {}/deploy/update.sh\n",
            source.display()
        )
    );
    // The unit is gone and no result was written: it was cut off.
    assert!(run("{}").contains(r#""last":"failed""#));
    assert!(run(r#"{"do":"delete"}"#).contains("unknown action"));
    fs::remove_dir_all(home).unwrap();
}

#[test]
fn models_come_from_one_account_and_are_checked() {
    let home = env::temp_dir().join(format!("studio-hub-{}", std::process::id()));
    let engine = home.join(".local/share/sarissio/engine");
    fs::create_dir_all(home.join("bin")).unwrap();
    fs::create_dir_all(&engine).unwrap();
    let sha = "a".repeat(64);
    let hub = format!(
        r#"#!/bin/sh
case "$*" in
  *author=sarissio*) echo '[{{"id":"sarissio/coder","pipeline_tag":"image-text-to-text","tags":["reasoning","base_model:Qwen/Qwen4-35B-A3B","base_model:quantized:Qwen/Qwen4-35B-A3B"]}},{{"id":"someone/else","tags":[]}}]' ;;
  *sarissio/coder/tree*) echo '[{{"path":"coder.rad","lfs":{{"oid":"{sha}","size":1000}}}},{{"path":"../evil.rad","lfs":{{"oid":"{sha}","size":1}}}},{{"path":"loose.rad","size":5}},{{"path":"README.md","size":5}}]' ;;
  *) exit 22 ;;
esac
"#
    );
    for (name, script) in [
        ("curl", hub.as_str()),
        ("systemctl", "#!/bin/sh\necho inactive\n"),
        ("systemd-run", "#!/bin/sh\nprintf '%s\\n' \"$@\" >\"$HOME/started\"\n"),
    ] {
        let path = home.join("bin").join(name);
        fs::write(&path, script).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    }
    let run = |input: &str| call(&home, "127.0.0.1:1", "hub", input);

    let found = run(r#"{"do":"list"}"#);
    assert!(
        found.contains(r#""repo":"sarissio/coder""#) && found.contains(r#""file":"coder.rad""#),
        "{found}"
    );
    assert!(
        found.contains(r#""base":"Qwen/Qwen4-35B-A3B""#) && found.contains(r#""vision":true"#),
        "{found}"
    );
    for hidden in ["someone", "evil", "loose", "README"] {
        assert!(!found.contains(hidden), "{found}");
    }
    for bad in [
        r#"{"do":"download","repo":"someone/else","file":"coder.rad"}"#,
        r#"{"do":"download","repo":"sarissio/../x","file":"coder.rad"}"#,
        r#"{"do":"download","repo":"sarissio/coder","file":"../evil.rad"}"#,
        r#"{"do":"download","repo":"sarissio/coder","file":"loose.rad"}"#,
    ] {
        assert!(run(bad).contains("error"), "{bad}");
    }
    assert!(!home.join("started").exists());
    let started = run(r#"{"do":"download","repo":"sarissio/coder","file":"coder.rad","url":"http://elsewhere"}"#);
    assert!(started.contains(r#""started":true"#), "{started}");
    let command = fs::read_to_string(home.join("started")).unwrap();
    assert!(
        command.contains("https://huggingface.co/sarissio/coder/resolve/main/coder.rad"),
        "{command}"
    );
    assert!(command.contains(&sha) && !command.contains("elsewhere"), "{command}");
    assert!(engine.join("coder.json").exists());
    assert!(
        run("{}").contains(r#""state":"failed""#),
        "the unit is gone without a result"
    );

    // Removing: only a model file in the engine's folder, and never the one in use.
    for file in ["coder.rad", "used.rad", "notes.txt"] {
        fs::write(engine.join(file), "x").unwrap();
    }
    let remove = |file: &str| run(&format!(r#"{{"do":"remove","file":"{file}"}}"#));
    assert!(
        remove("coder.rad").contains("error"),
        "nothing says which model is loaded"
    );
    let yaml = home.join(".config/sarissio/sarissio-engine.yaml");
    fs::create_dir_all(yaml.parent().unwrap()).unwrap();
    fs::write(&yaml, "models:\n  m:\n    model: /anywhere/used.rad\n").unwrap();
    for kept in ["used.rad", "notes.txt", "../engine/coder.rad", "none.rad"] {
        assert!(remove(kept).contains("error"), "{kept}");
    }
    assert!(remove("coder.rad").contains(r#""removed":true"#));
    assert!(!engine.join("coder.rad").exists() && !engine.join("coder.json").exists());
    assert!(engine.join("used.rad").exists() && engine.join("notes.txt").exists());
    fs::remove_dir_all(home).unwrap();
}

#[test]
fn a_pair_that_hangs_is_loaded_with_the_first_model_ahead() {
    let home = env::temp_dir().join(format!("studio-hang-{}", std::process::id()));
    let folder = home.join(".local/share/sarissio/engine");
    for made in [&home.join("bin"), &folder, &home.join(".config/sarissio")] {
        fs::create_dir_all(made).unwrap();
    }
    let systemctl = home.join("bin/systemctl");
    fs::write(
        &systemctl,
        "#!/bin/sh\necho \"$@\" >>\"$HOME/calls\"\necho ActiveState=active\n",
    )
    .unwrap();
    fs::set_permissions(&systemctl, fs::Permissions::from_mode(0o755)).unwrap();
    for model in ["a.rad", "hang.rad", "d.rad"] {
        fs::write(folder.join(model), "x").unwrap();
    }
    fs::write(folder.join("d.json"), r#"{"task":"decision"}"#).unwrap();
    let yaml = home.join(".config/sarissio/sarissio-engine.yaml");
    let listed = "memory:\n  gpu-headroom-mib: 384\nmodels:\n  qwen4:\n    model: /x/a.rad\n    max-model-len: 262144\n    max-num-seqs: 8\n  d1:\n    model: /x/d.rad\n    max-model-len: 4096\n    max-num-seqs: 4\n";
    fs::write(&yaml, listed.replace("/x", &folder.display().to_string())).unwrap();
    fs::write(
        home.join(".config/sarissio/sarissio-gateway.env"),
        "LISTEN=127.0.0.1:1\n",
    )
    .unwrap();
    let engine = engine(yaml.clone());
    let restarts = || {
        let calls = fs::read_to_string(home.join("calls")).unwrap_or_default();
        calls.matches("--user restart sarissio-engine\n").count()
    };
    let switch = |model: &str| {
        let before = restarts();
        let done = call(
            &home,
            &engine,
            "apply",
            &format!(r#"{{"settings":{{"model":"{model}"}}}}"#),
        );
        assert!(done.contains(r#""ok":true"#) && !done.contains("restored"), "{done}");
        (restarts() - before, fs::read_to_string(&yaml).unwrap())
    };

    let (tries, now) = switch("hang.rad");
    assert_eq!(tries, 2);
    assert!(now.contains("preload: true"), "{now}");
    let kept = fs::read_to_string(home.join(".local/share/sarissio/hangs.json")).unwrap();
    assert!(kept.contains("hang.rad|d.rad|"), "{kept}");
    // No chat memory can be chosen for it, and saying so changes nothing.
    let refused = call(&home, &engine, "apply", r#"{"settings":{"room":900000}}"#);
    assert!(refused.contains("cannot be chosen"), "{refused}");
    assert_eq!(fs::read_to_string(&yaml).unwrap(), now);
    // Another pair loads as before, and the one that hung needs no second try again.
    assert!(!switch("a.rad").1.contains("preload"));
    let (tries, now) = switch("hang.rad");
    assert_eq!(tries, 1);
    assert!(now.contains("preload: true"), "{now}");
    fs::remove_dir_all(home).unwrap();
}
