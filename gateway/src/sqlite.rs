//! The few calls needed from the system's SQLite (which has full text search).
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::path::Path;

// The server has the library but not its development link, so it is named in full there.
#[cfg_attr(target_os = "linux", link(name = "libsqlite3.so.0", modifiers = "+verbatim"))]
#[cfg_attr(not(target_os = "linux"), link(name = "sqlite3"))]
extern "C" {
    fn sqlite3_open_v2(name: *const c_char, db: *mut *mut c_void, flags: c_int, vfs: *const c_char) -> c_int;
    fn sqlite3_close(db: *mut c_void) -> c_int;
    fn sqlite3_busy_timeout(db: *mut c_void, ms: c_int) -> c_int;
    fn sqlite3_errmsg(db: *mut c_void) -> *const c_char;
    fn sqlite3_exec(
        db: *mut c_void,
        sql: *const c_char,
        cb: *const c_void,
        arg: *const c_void,
        err: *const c_void,
    ) -> c_int;
    fn sqlite3_prepare_v2(
        db: *mut c_void,
        sql: *const c_char,
        len: c_int,
        stmt: *mut *mut c_void,
        tail: *mut *const c_char,
    ) -> c_int;
    fn sqlite3_finalize(stmt: *mut c_void) -> c_int;
    fn sqlite3_reset(stmt: *mut c_void) -> c_int;
    fn sqlite3_step(stmt: *mut c_void) -> c_int;
    fn sqlite3_bind_text(stmt: *mut c_void, i: c_int, text: *const c_char, len: c_int, free: isize) -> c_int;
    fn sqlite3_bind_int64(stmt: *mut c_void, i: c_int, value: i64) -> c_int;
    fn sqlite3_column_count(stmt: *mut c_void) -> c_int;
    fn sqlite3_column_type(stmt: *mut c_void, i: c_int) -> c_int;
    fn sqlite3_column_int64(stmt: *mut c_void, i: c_int) -> i64;
    fn sqlite3_column_text(stmt: *mut c_void, i: c_int) -> *const u8;
    fn sqlite3_column_bytes(stmt: *mut c_void, i: c_int) -> c_int;
}

const ROW: c_int = 100;
const DONE: c_int = 101;
const TRANSIENT: isize = -1; // SQLite copies the text before we drop it

pub enum Value<'a> {
    Int(i64),
    Text(&'a str),
}

impl<'a> From<&'a str> for Value<'a> {
    fn from(v: &'a str) -> Self {
        Value::Text(v)
    }
}
impl<'a> From<&'a String> for Value<'a> {
    fn from(v: &'a String) -> Self {
        Value::Text(v)
    }
}
impl From<i64> for Value<'_> {
    fn from(v: i64) -> Self {
        Value::Int(v)
    }
}

/// One row of an answer. A null reads as "" or 0.
pub struct Row(Vec<(String, i64)>);

impl Row {
    pub fn text(&self, i: usize) -> &str {
        &self.0[i].0
    }
    pub fn int(&self, i: usize) -> i64 {
        self.0[i].1
    }
}

pub struct Db(*mut c_void);

impl Db {
    fn open_with(name: &str, flags: c_int) -> Result<Db, String> {
        let name = CString::new(name).map_err(|e| e.to_string())?;
        let mut db = Db(std::ptr::null_mut());
        // SAFETY: the name is a C string and `db` receives the handle, closed on drop.
        let code = unsafe { sqlite3_open_v2(name.as_ptr(), &mut db.0, flags, std::ptr::null()) };
        if code != 0 {
            return Err(db.message());
        }
        Ok(db)
    }

    /// Open for reading and writing, creating it if needed.
    pub fn open(path: &Path) -> Result<Db, String> {
        Self::open_with(path.to_str().ok_or("bad path")?, 0x2 | 0x4)
    }

    pub fn read_only(path: &Path) -> Result<Db, String> {
        Self::open_with(path.to_str().ok_or("bad path")?, 0x1)
    }

    pub fn memory() -> Result<Db, String> {
        Self::open_with(":memory:", 0x2 | 0x4)
    }

    fn message(&self) -> String {
        // SAFETY: errmsg returns a C string owned by SQLite, copied at once.
        unsafe { CStr::from_ptr(sqlite3_errmsg(self.0)).to_string_lossy().into_owned() }
    }

    pub fn wait(&self, ms: i32) {
        // SAFETY: a live handle.
        unsafe { sqlite3_busy_timeout(self.0, ms) };
    }

    /// Run statements that give no rows.
    pub fn batch(&self, sql: &str) -> Result<(), String> {
        let sql = CString::new(sql).map_err(|e| e.to_string())?;
        let none = std::ptr::null();
        // SAFETY: a live handle and a C string; no callback.
        match unsafe { sqlite3_exec(self.0, sql.as_ptr(), none, none, none) } {
            0 => Ok(()),
            _ => Err(self.message()),
        }
    }

    pub fn prepare(&self, sql: &str) -> Result<Statement<'_>, String> {
        let sql = CString::new(sql).map_err(|e| e.to_string())?;
        let mut stmt = std::ptr::null_mut();
        // SAFETY: a live handle and a C string; `stmt` is finalized on drop.
        match unsafe { sqlite3_prepare_v2(self.0, sql.as_ptr(), -1, &mut stmt, std::ptr::null_mut()) } {
            0 => Ok(Statement { db: self, stmt }),
            _ => Err(self.message()),
        }
    }

    pub fn query(&self, sql: &str, values: &[Value]) -> Result<Vec<Row>, String> {
        self.prepare(sql)?.query(values)
    }
}

impl Drop for Db {
    fn drop(&mut self) {
        // SAFETY: statements borrow the handle, so none is left.
        unsafe { sqlite3_close(self.0) };
    }
}

pub struct Statement<'a> {
    db: &'a Db,
    stmt: *mut c_void,
}

impl Statement<'_> {
    pub fn query(&mut self, values: &[Value]) -> Result<Vec<Row>, String> {
        let stmt = self.stmt;
        // SAFETY: `stmt` is live; bound text is copied by SQLite; column pointers are
        // read and copied before the next step.
        unsafe {
            sqlite3_reset(stmt);
            for (i, value) in values.iter().enumerate() {
                let code = match value {
                    Value::Int(v) => sqlite3_bind_int64(stmt, i as c_int + 1, *v),
                    Value::Text(v) => {
                        let len = c_int::try_from(v.len()).map_err(|_| "text too long")?;
                        sqlite3_bind_text(stmt, i as c_int + 1, v.as_ptr().cast(), len, TRANSIENT)
                    }
                };
                if code != 0 {
                    return Err(self.db.message());
                }
            }
            let mut rows = Vec::new();
            loop {
                match sqlite3_step(stmt) {
                    ROW => rows.push(Row((0..sqlite3_column_count(stmt))
                        .map(|i| {
                            if sqlite3_column_type(stmt, i) == 5 {
                                return (String::new(), 0);
                            }
                            let number = sqlite3_column_int64(stmt, i);
                            let text = sqlite3_column_text(stmt, i);
                            let len = sqlite3_column_bytes(stmt, i) as usize;
                            let bytes = if text.is_null() {
                                &[][..]
                            } else {
                                std::slice::from_raw_parts(text, len)
                            };
                            (String::from_utf8_lossy(bytes).into_owned(), number)
                        })
                        .collect())),
                    DONE => break,
                    _ => {
                        let message = self.db.message();
                        sqlite3_reset(stmt);
                        return Err(message);
                    }
                }
            }
            sqlite3_reset(stmt);
            Ok(rows)
        }
    }
}

impl Drop for Statement<'_> {
    fn drop(&mut self) {
        // SAFETY: prepared once, finalized once.
        unsafe { sqlite3_finalize(self.stmt) };
    }
}
