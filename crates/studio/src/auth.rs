//! One username and password for the web app, and the sessions of who signed in.
//! Nothing is open without them. Passwords are kept as PBKDF2-SHA256 from the system's
//! own library.
use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::net::IpAddr;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::sqlite::Db;

const ROUNDS: u32 = 600_000;
/// A session ends this long after it began, or after this long unused.
pub const LASTS: Duration = Duration::from_secs(7 * 24 * 3600);
const IDLE: Duration = Duration::from_secs(12 * 3600);
const SESSIONS: usize = 32;
const TRIES: usize = 8;
const WAIT: Duration = Duration::from_secs(300);

#[cfg(target_os = "linux")]
fn derive(password: &[u8], salt: &[u8], rounds: u32) -> Option<[u8; 32]> {
    use std::ffi::{c_char, c_int, c_void};
    #[link(name = "libcrypto.so.3", modifiers = "+verbatim")]
    extern "C" {
        fn EVP_sha256() -> *const c_void;
        fn PKCS5_PBKDF2_HMAC(
            pass: *const c_char,
            passlen: c_int,
            salt: *const u8,
            saltlen: c_int,
            iter: c_int,
            digest: *const c_void,
            keylen: c_int,
            out: *mut u8,
        ) -> c_int;
    }
    let mut out = [0u8; 32];
    // SAFETY: the lengths are those of the slices and of `out`.
    let ok = unsafe {
        PKCS5_PBKDF2_HMAC(
            password.as_ptr().cast(),
            password.len() as c_int,
            salt.as_ptr(),
            salt.len() as c_int,
            rounds as c_int,
            EVP_sha256(),
            32,
            out.as_mut_ptr(),
        )
    };
    (ok == 1).then_some(out)
}

#[cfg(target_os = "macos")]
fn derive(password: &[u8], salt: &[u8], rounds: u32) -> Option<[u8; 32]> {
    use std::ffi::{c_char, c_int};
    extern "C" {
        fn CCKeyDerivationPBKDF(
            algorithm: u32,
            pass: *const c_char,
            passlen: usize,
            salt: *const u8,
            saltlen: usize,
            prf: u32,
            rounds: u32,
            out: *mut u8,
            outlen: usize,
        ) -> c_int;
    }
    let mut out = [0u8; 32];
    // SAFETY: the lengths are those of the slices and of `out`. 2 is PBKDF2, 3 is HMAC-SHA256.
    let code = unsafe {
        CCKeyDerivationPBKDF(
            2,
            password.as_ptr().cast(),
            password.len(),
            salt.as_ptr(),
            salt.len(),
            3,
            rounds,
            out.as_mut_ptr(),
            32,
        )
    };
    (code == 0).then_some(out)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn random_hex(bytes: usize) -> Result<String, String> {
    let mut buffer = vec![0u8; bytes];
    fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut buffer))
        .map_err(|e| format!("no random numbers: {e}"))?;
    Ok(hex(&buffer))
}

/// Compare without giving away how much matched.
pub fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0, |seen, (a, b)| seen | (a ^ b)) == 0
}

struct Session {
    began: Instant,
    used: Instant,
    /// The salt of the account it was made for: a reset or a new account ends it.
    account: String,
    /// Names the session to the page, which never sees the token.
    id: String,
    /// The browser, the address, and when it signed in and was last used (seconds).
    agent: String,
    from: String,
    since: u64,
    seen: u64,
}

fn clock() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// One signed-in browser, as shown to the person signed in.
pub struct Device {
    pub id: String,
    pub agent: String,
    pub from: String,
    pub since: u64,
    pub seen: u64,
    pub current: bool,
}

impl Session {
    fn live(&self) -> bool {
        self.began.elapsed() < LASTS && self.used.elapsed() < IDLE
    }
}

pub struct Auth {
    folder: PathBuf,
    sessions: Mutex<HashMap<String, Session>>,
    /// Wrong or unfinished tries, by the address they came from.
    tries: Mutex<Vec<(IpAddr, Instant)>>,
    /// One password is worked on at a time, so guessing cannot take every core.
    hashing: Mutex<()>,
}

fn held<T>(lock: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(|e| e.into_inner())
}

impl Auth {
    pub fn new(folder: PathBuf) -> Result<Auth, String> {
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&folder)
            .map_err(|e| e.to_string())?;
        let auth = Auth {
            folder,
            sessions: Mutex::default(),
            tries: Mutex::default(),
            hashing: Mutex::default(),
        };
        // The first account needs a code only someone on the machine can read.
        if auth.name()?.is_none() && !auth.code_file().exists() {
            let code = random_hex(6)?;
            fs::OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .mode(0o600)
                .open(auth.code_file())
                .and_then(|mut f| writeln!(f, "{code}"))
                .map_err(|e| e.to_string())?;
        }
        Ok(auth)
    }

    /// The first setup was gone through to the end.
    pub fn set_up(&self) -> bool {
        self.folder.join("set-up").exists()
    }

    pub fn finish_setup(&self) -> Result<(), String> {
        fs::write(self.folder.join("set-up"), "").map_err(|e| e.to_string())
    }

    /// A new key for the sync program; any older one stops working.
    pub fn new_sync_key(&self) -> Result<String, String> {
        let key = random_hex(32)?;
        fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(self.folder.join("sync-key"))
            .and_then(|mut f| writeln!(f, "{}", Self::stored(&key)?))
            .map_err(|e| e.to_string())?;
        Ok(key)
    }

    pub fn sync_key_is(&self, key: &str) -> bool {
        let kept = fs::read_to_string(self.folder.join("sync-key")).unwrap_or_default();
        !kept.trim().is_empty() && Self::stored(key).is_ok_and(|h| same(h.as_bytes(), kept.trim().as_bytes()))
    }

    /// A new key for agents to read the chat history over the network; any older one stops
    /// working. It is not the sync key: that one writes chats, this one only reads them.
    pub fn new_history_key(&self) -> Result<String, String> {
        let key = random_hex(32)?;
        fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(self.folder.join("history-key"))
            .and_then(|mut f| writeln!(f, "{}", Self::stored(&key)?))
            .map_err(|e| e.to_string())?;
        Ok(key)
    }

    pub fn history_key_is(&self, key: &str) -> bool {
        let kept = fs::read_to_string(self.folder.join("history-key")).unwrap_or_default();
        !kept.trim().is_empty() && Self::stored(key).is_ok_and(|h| same(h.as_bytes(), kept.trim().as_bytes()))
    }

    pub fn has_history_key(&self) -> bool {
        self.folder.join("history-key").exists()
    }

    pub fn remove_history_key(&self) -> Result<(), String> {
        match fs::remove_file(self.folder.join("history-key")) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
            _ => Ok(()),
        }
    }

    /// Only a hash is kept. One round is enough: the key is long and random.
    fn stored(key: &str) -> std::io::Result<String> {
        derive(key.as_bytes(), b"sarissio-sync", 1)
            .map(|h| hex(&h))
            .ok_or_else(|| std::io::Error::other("cannot hash"))
    }

    /// Forgotten password, from the machine itself: the account goes, chats stay.
    pub fn reset(folder: &std::path::Path) -> Result<PathBuf, String> {
        for name in ["account.db", "set-up", "setup-code", "sync-key", "history-key"] {
            let _ = fs::remove_file(folder.join(name));
        }
        Ok(Auth::new(folder.to_owned())?.code_file())
    }

    pub fn code_file(&self) -> PathBuf {
        self.folder.join("setup-code")
    }

    fn db(&self) -> Result<Db, String> {
        let path = self.folder.join("account.db");
        if !path.exists() {
            fs::OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(false)
                .mode(0o600)
                .open(&path)
                .map_err(|e| e.to_string())?;
        }
        let db = Db::open(&path)?;
        db.wait(3000);
        db.batch("create table if not exists account(one integer primary key check(one = 1), name text, salt text, hash text, rounds integer)")?;
        db.batch(
            "create table if not exists profile(one integer primary key check(one = 1), display text, email text)",
        )?;
        Ok(db)
    }

    /// The account's username, if one was made.
    pub fn name(&self) -> Result<Option<String>, String> {
        Ok(self
            .db()?
            .query("select name from account", &[])?
            .first()
            .map(|r| r.text(0).to_owned()))
    }

    fn salt(&self) -> Option<String> {
        if !self.folder.join("account.db").exists() {
            return None;
        }
        let rows = self.db().ok()?.query("select salt from account", &[]).ok()?;
        rows.first().map(|r| r.text(0).to_owned())
    }

    /// Make the account; returns a session.
    pub fn create(&self, from: IpAddr, name: &str, password: &str, code: &str) -> Result<String, String> {
        let _one = held(&self.hashing);
        if self.name()?.is_some() {
            return Err("There is already an account. Sign in instead.".into());
        }
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 64 {
            return Err("Choose a username.".into());
        }
        if password.chars().count() < 10 || password.len() > 256 {
            return Err("The password needs at least 10 characters.".into());
        }
        self.try_once(from)?;
        let right = fs::read_to_string(self.code_file()).unwrap_or_default();
        if right.trim().is_empty() || !same(code.trim().as_bytes(), right.trim().as_bytes()) {
            return Err("That setup code is not right.".into());
        }
        let salt = random_hex(16)?;
        let hash = hex(&derive(password.as_bytes(), salt.as_bytes(), ROUNDS).ok_or("cannot hash the password")?);
        self.db()?.query(
            "insert into account values(1, ?, ?, ?, ?)",
            &[name.into(), (&salt).into(), (&hash).into(), i64::from(ROUNDS).into()],
        )?;
        let _ = fs::remove_file(self.code_file());
        self.forget(from);
        // Nothing made under an earlier account carries over to this one.
        held(&self.sessions).clear();
        for name in ["sync-key", "history-key"] {
            let _ = fs::remove_file(self.folder.join(name));
        }
        self.begin()
    }

    pub fn sign_in(&self, from: IpAddr, name: &str, password: &str) -> Result<String, String> {
        // Counted before the work, so many tries at once cannot slip past the limit.
        self.try_once(from)?;
        let _one = held(&self.hashing);
        let rows = self.db()?.query("select name, salt, hash, rounds from account", &[])?;
        // The email on the profile works as well as the username.
        let email = self.profile()?.1.trim().to_lowercase();
        let right = password.len() <= 256
            && rows.first().is_some_and(|r| {
                let hash = derive(password.as_bytes(), r.text(1).as_bytes(), r.int(3) as u32).map(|h| hex(&h));
                // Both are always compared, so the time does not tell which was wrong.
                let password_right = hash.is_some_and(|h| same(h.as_bytes(), r.text(2).as_bytes()));
                let by_name = same(name.trim().as_bytes(), r.text(0).as_bytes());
                let by_email = !email.is_empty() && same(name.trim().to_lowercase().as_bytes(), email.as_bytes());
                (by_name | by_email) & password_right
            });
        if !right {
            return Err("Wrong username or password.".into());
        }
        self.forget(from);
        self.begin()
    }

    fn try_once(&self, from: IpAddr) -> Result<(), String> {
        let mut tries = held(&self.tries);
        tries.retain(|(_, at)| at.elapsed() < WAIT);
        if tries.iter().filter(|t| t.0 == from).count() >= TRIES || tries.len() >= 100 * TRIES {
            return Err("Too many tries. Wait a few minutes.".into());
        }
        tries.push((from, Instant::now()));
        Ok(())
    }

    fn forget(&self, from: IpAddr) {
        held(&self.tries).retain(|(who, _)| *who != from);
    }

    fn begin(&self) -> Result<String, String> {
        let token = random_hex(32)?;
        let account = self.salt().ok_or("there is no account")?;
        let mut sessions = held(&self.sessions);
        sessions.retain(|_, s| s.live());
        if sessions.len() >= SESSIONS {
            if let Some(oldest) = sessions.iter().min_by_key(|s| s.1.used).map(|s| s.0.clone()) {
                sessions.remove(&oldest);
            }
        }
        sessions.insert(
            token.clone(),
            Session {
                began: Instant::now(),
                used: Instant::now(),
                account,
                id: random_hex(8)?,
                agent: String::new(),
                from: String::new(),
                since: clock(),
                seen: clock(),
            },
        );
        Ok(token)
    }

    /// Whether this session is signed in; using it keeps it alive.
    pub fn signed_in(&self, token: &str) -> bool {
        let Some(account) = self.salt() else { return false };
        let mut sessions = held(&self.sessions);
        match sessions.get_mut(token) {
            Some(session) if session.live() && session.account == account => {
                session.used = Instant::now();
                session.seen = clock();
                true
            }
            _ => false,
        }
    }

    /// Say what signed in and from where, right after it did.
    pub fn note(&self, token: &str, agent: &str, from: IpAddr) {
        if let Some(session) = held(&self.sessions).get_mut(token) {
            session.agent = agent.chars().take(256).collect();
            session.from = from.to_string();
        }
    }

    /// Every signed-in browser, the one asking first.
    pub fn devices(&self, token: &str) -> Vec<Device> {
        let salt = self.salt().unwrap_or_default();
        let mut list: Vec<Device> = held(&self.sessions)
            .iter()
            .filter(|(_, s)| s.live() && s.account == salt)
            .map(|(t, s)| Device {
                id: s.id.clone(),
                agent: s.agent.clone(),
                from: s.from.clone(),
                since: s.since,
                seen: s.seen,
                current: t == token,
            })
            .collect();
        list.sort_by_key(|d| (!d.current, std::cmp::Reverse(d.seen)));
        list
    }

    /// Sign another browser out by its id, or every other one with an empty id.
    pub fn end_others(&self, token: &str, id: &str) {
        held(&self.sessions).retain(|t, s| t == token || !(id.is_empty() || s.id == id));
    }

    /// Change the password, knowing the old one. This browser stays in, all others are out.
    pub fn change_password(&self, from: IpAddr, token: &str, current: &str, new: &str) -> Result<(), String> {
        if new.chars().count() < 10 || new.len() > 256 {
            return Err("The password needs at least 10 characters.".into());
        }
        self.try_once(from)?;
        let _one = held(&self.hashing);
        let rows = self.db()?.query("select salt, hash, rounds from account", &[])?;
        let right = current.len() <= 256
            && rows.first().is_some_and(|r| {
                derive(current.as_bytes(), r.text(0).as_bytes(), r.int(2) as u32)
                    .is_some_and(|h| same(hex(&h).as_bytes(), r.text(1).as_bytes()))
            });
        if !right {
            return Err("The current password is not right.".into());
        }
        let salt = random_hex(16)?;
        let hash = hex(&derive(new.as_bytes(), salt.as_bytes(), ROUNDS).ok_or("cannot hash the password")?);
        self.db()?.query(
            "update account set salt = ?, hash = ?, rounds = ?",
            &[(&salt).into(), (&hash).into(), i64::from(ROUNDS).into()],
        )?;
        self.forget(from);
        let mut sessions = held(&self.sessions);
        sessions.retain(|t, _| t == token);
        if let Some(session) = sessions.get_mut(token) {
            session.account = salt;
        }
        Ok(())
    }

    /// The name to show and the email, both only for the person's own eyes.
    pub fn profile(&self) -> Result<(String, String), String> {
        let rows = self.db()?.query("select display, email from profile", &[])?;
        Ok(rows
            .first()
            .map_or_else(Default::default, |r| (r.text(0).to_owned(), r.text(1).to_owned())))
    }

    pub fn set_profile(&self, display: &str, email: &str) -> Result<(), String> {
        let fine = |t: &str, most: usize| t.chars().count() <= most && !t.chars().any(char::is_control);
        if !fine(display, 64) || !fine(email, 128) {
            return Err("That name or email is too long.".into());
        }
        self.db()?.query(
            "insert or replace into profile values(1, ?, ?)",
            &[display.trim().into(), email.trim().into()],
        )?;
        Ok(())
    }

    pub fn end(&self, token: &str) {
        held(&self.sessions).remove(token);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_system_derives_the_published_value() {
        assert_eq!(
            hex(&derive(b"password", b"salt", 1).unwrap()),
            "120fb6cffcf8b32c43e7225256c4f837a86548c92ccc35480805987cb70be17b"
        );
    }

    #[test]
    fn an_account_needs_its_code_and_password() {
        let folder = std::env::temp_dir().join(format!("auth-{}", std::process::id()));
        let auth = Auth::new(folder.clone()).unwrap();
        let code = fs::read_to_string(auth.code_file()).unwrap();
        let here: IpAddr = "127.0.0.1".parse().unwrap();
        let other: IpAddr = "10.0.0.9".parse().unwrap();
        assert!(!auth.signed_in(""));
        assert!(auth.create(here, "me", "long enough", "nope").is_err());
        assert!(auth.create(here, "me", "short", &code).is_err());
        let session = auth.create(here, "me", "long enough", &code).unwrap();
        assert!(auth.signed_in(&session) && !auth.signed_in("other") && !auth.code_file().exists());
        assert!(auth.create(here, "you", "long enough", &code).is_err());
        assert!(auth.sign_in(here, "you", "long enough").is_err());
        auth.end(&session);
        assert!(!auth.signed_in(&session));
        // A new password keeps this browser in and puts the others out.
        let mine = auth.sign_in(here, "me", "long enough").unwrap();
        let theirs = auth.sign_in(here, "me", "long enough").unwrap();
        assert_eq!(auth.devices(&mine).len(), 2);
        assert!(auth
            .change_password(here, &mine, "wrong one!", "another long one")
            .is_err());
        auth.change_password(here, &mine, "long enough", "another long one")
            .unwrap();
        assert!(auth.signed_in(&mine) && !auth.signed_in(&theirs));
        auth.change_password(here, &mine, "another long one", "long enough")
            .unwrap();
        auth.set_profile("Me", "me@example.test").unwrap();
        assert!(auth.sign_in(here, "Me@Example.test", "long enough").is_ok());
        assert_eq!(auth.profile().unwrap(), ("Me".to_owned(), "me@example.test".to_owned()));
        auth.end(&mine);
        // Someone guessing is stopped, even with the right password; others are not.
        for _ in 0..TRIES {
            assert!(auth.sign_in(other, "me", "wrong one!").is_err());
        }
        assert!(auth
            .sign_in(other, "me", "long enough")
            .unwrap_err()
            .starts_with("Too many"));
        assert!(auth.sign_in(here, "me", "long enough").is_ok());
        // A reset from the command line ends sessions and keys, also in a running app.
        let old = auth.sign_in(here, "me", "long enough").unwrap();
        let code = fs::read_to_string(Auth::reset(&folder).unwrap()).unwrap();
        assert!(!auth.signed_in(&old));
        let history = auth.new_history_key().unwrap();
        auth.create(here, "me", "long enough", &code).unwrap();
        assert!(!auth.signed_in(&old) && !auth.history_key_is(&history));
        fs::remove_dir_all(folder).unwrap();
    }
}
