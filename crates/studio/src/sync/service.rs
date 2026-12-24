//! `sarissio sync --install`: run it in the background from login on. A launch agent on
//! macOS, a user unit on Linux. The program is copied to a folder of its own first, so
//! that emptying Downloads does not stop it.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

const LABEL: &str = "com.sarissio.sync";
const UNIT: &str = "sarissio-sync.service";

fn home() -> Result<PathBuf, String> {
    std::env::var("HOME")
        .map(PathBuf::from)
        .map_err(|_| "HOME is not set".into())
}

fn folder() -> Result<PathBuf, String> {
    Ok(home()?.join(".local/share/sarissio"))
}

fn file() -> Result<PathBuf, String> {
    Ok(home()?.join(if cfg!(target_os = "macos") {
        format!("Library/LaunchAgents/{LABEL}.plist")
    } else {
        format!(".config/systemd/user/{UNIT}")
    }))
}

fn run(program: &str, args: &[&str]) -> Result<String, String> {
    let out = Command::new(program)
        .args(args)
        .output()
        .map_err(|e| format!("{program}: {e}"))?;
    if out.status.success() {
        return Ok(String::from_utf8_lossy(&out.stdout).into_owned());
    }
    Err(format!("{program}: {}", String::from_utf8_lossy(&out.stderr).trim()))
}

/// The user's own launchd domain.
fn domain() -> Result<String, String> {
    Ok(format!("gui/{}", run("id", &["-u"])?.trim()))
}

fn xml(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

fn plist(program: &Path, server: &str, log: &Path) -> String {
    let (program, server, log) = (
        xml(&program.display().to_string()),
        xml(server),
        xml(&log.display().to_string()),
    );
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>Label</key><string>{LABEL}</string>
  <key>ProgramArguments</key><array>
    <string>{program}</string><string>sync</string><string>--server</string><string>http://{server}</string>
  </array>
  <key>RunAtLoad</key><true/>
  <key>KeepAlive</key><true/>
  <key>StandardOutPath</key><string>{log}</string>
  <key>StandardErrorPath</key><string>{log}</string>
</dict></plist>
"#
    )
}

fn unit(program: &Path, server: &str) -> String {
    format!(
        "[Unit]\nDescription=Send chats to Sarissio\n\n[Service]\nExecStart=\"{}\" sync --server http://{server}\n\
         Restart=always\nRestartSec=30\n\n[Install]\nWantedBy=default.target\n",
        program.display()
    )
}

/// The key must already be saved: the background program cannot ask for it.
pub fn install(server: &str) -> Result<(), String> {
    let folder = folder()?;
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let program = folder.join("sarissio-sync");
    let this = std::env::current_exe().map_err(|e| e.to_string())?;
    if this != program {
        // A running copy cannot be written over; take it away first.
        let _ = std::fs::remove_file(&program);
        std::fs::copy(&this, &program).map_err(|e| format!("Could not copy the program: {e}"))?;
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?;
    }
    let file = file()?;
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    if cfg!(target_os = "macos") {
        let text = plist(&program, server, &folder.join("sync.log"));
        std::fs::write(&file, text).map_err(|e| e.to_string())?;
        let domain = domain()?;
        // Not there the first time: that is fine.
        let _ = run("launchctl", &["bootout", &format!("{domain}/{LABEL}")]);
        run("launchctl", &["bootstrap", &domain, &file.display().to_string()])?;
    } else {
        std::fs::write(&file, unit(&program, server)).map_err(|e| e.to_string())?;
        run("systemctl", &["--user", "daemon-reload"])?;
        run("systemctl", &["--user", "enable", UNIT])?;
        run("systemctl", &["--user", "restart", UNIT])?;
    }
    println!("Sync now starts when you log in, and is running.");
    println!("  See it:   sarissio sync --status");
    println!("  Stop it:  sarissio sync --uninstall");
    println!("Stop any other copy still running in a terminal (Ctrl+C).");
    Ok(())
}

pub fn uninstall() -> Result<(), String> {
    let file = file()?;
    if !file.exists() {
        println!("Sync is not installed to run in the background.");
        return Ok(());
    }
    if cfg!(target_os = "macos") {
        let _ = run("launchctl", &["bootout", &format!("{}/{LABEL}", domain()?)]);
    } else {
        run("systemctl", &["--user", "disable", "--now", UNIT])?;
    }
    std::fs::remove_file(&file).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(folder()?.join("sarissio-sync"));
    println!("Sync no longer runs in the background. Your sync key and chats are kept.");
    Ok(())
}

pub fn status() -> Result<(), String> {
    if !file()?.exists() {
        println!("Sync is not installed to run in the background.");
        return Ok(());
    }
    let running = if cfg!(target_os = "macos") {
        run("launchctl", &["print", &format!("{}/{LABEL}", domain()?)]).is_ok_and(|out| out.contains("state = running"))
    } else {
        run("systemctl", &["--user", "is-active", UNIT]).is_ok()
    };
    println!(
        "Sync is installed and {}.",
        if running { "running" } else { "not running" }
    );
    let recent = if cfg!(target_os = "macos") {
        std::fs::read_to_string(folder()?.join("sync.log")).unwrap_or_default()
    } else {
        run(
            "journalctl",
            &["--user", "-u", UNIT, "-n", "8", "-o", "cat", "--no-pager"],
        )
        .unwrap_or_default()
    };
    let lines: Vec<&str> = recent.lines().collect();
    for line in &lines[lines.len().saturating_sub(8)..] {
        println!("  {}", line.replace(char::is_control, " "));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_service_files_name_the_program_and_the_server() {
        let program = Path::new("/home/a&b/sarissio-sync");
        let mac = plist(program, "box:25600", Path::new("/tmp/sync.log"));
        assert!(mac.contains("<string>/home/a&amp;b/sarissio-sync</string>"));
        assert!(mac.contains("<string>http://box:25600</string>"));
        assert!(unit(program, "box:25600")
            .contains("ExecStart=\"/home/a&b/sarissio-sync\" sync --server http://box:25600\n"));
    }
}
