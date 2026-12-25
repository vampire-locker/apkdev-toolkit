//! The reviewed log is immutable. Store one compressed copy per distinct log,
//! independently of how many sessions use it.
use crate::{
    i18n::{tr, tr_owned},
    privacy,
};
use flate2::{read::ZlibDecoder, write::ZlibEncoder, Compression};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{Read, Write},
    path::Path,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

type Error = Box<dyn std::error::Error + Send + Sync>;
type Result<T> = std::result::Result<T, Error>;

#[derive(Serialize, Deserialize, Clone, Default)]
pub struct Counts {
    pub total: u64,
    pub unknown: bool,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Turn {
    pub question: String,
    pub answer: String,
    pub usage: Option<crate::models::stream::Usage>,
}

#[derive(Serialize, Deserialize, Default)]
pub struct Dialogue {
    pub turns: Vec<Turn>,
    pub counts: Counts,
    pub report: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub endpoint: Option<String>,
}

pub struct Saved {
    pub path: String,
    pub provider: String,
    pub model: String,
    pub log: String,
    pub dialogue: Dialogue,
}

#[derive(Serialize)]
pub struct Entry {
    id: i64,
    title: String,
    filename: String,
    model: String,
    created: i64,
    updated: i64,
}

#[derive(Serialize)]
pub struct Summary {
    entries: Vec<Entry>,
    bytes: i64,
    logs: i64,
}

pub struct Store(Connection);

impl Store {
    pub fn open() -> Result<Self> {
        let base = privacy::home()?;
        fs::create_dir_all(&base)?;
        let file = base.join("history.sqlite3");
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            fs::OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(false)
                .mode(0o600)
                .open(&file)?;
        }
        Self::connect(&file)
    }

    fn connect(path: &Path) -> Result<Self> {
        let db = Connection::open(path)?;
        db.busy_timeout(Duration::from_secs(3))?;
        db.execute_batch("PRAGMA foreign_keys=ON; PRAGMA secure_delete=ON;
            CREATE TABLE IF NOT EXISTS logs(id INTEGER PRIMARY KEY, size INTEGER NOT NULL, content BLOB NOT NULL);
            CREATE INDEX IF NOT EXISTS by_size ON logs(size);
            CREATE TABLE IF NOT EXISTS chats(
              id INTEGER PRIMARY KEY AUTOINCREMENT, title TEXT NOT NULL, path TEXT NOT NULL,
              provider TEXT NOT NULL, model TEXT NOT NULL, created INTEGER NOT NULL, updated INTEGER NOT NULL,
              log_id INTEGER NOT NULL REFERENCES logs(id), dialogue TEXT NOT NULL);
            CREATE INDEX IF NOT EXISTS by_log ON chats(log_id);")?;
        Ok(Self(db))
    }

    pub fn save(
        &mut self,
        id: Option<i64>,
        path: &Path,
        provider: &str,
        model: &str,
        log: &str,
        dialogue: &Dialogue,
    ) -> Result<i64> {
        let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis() as i64;
        let data = serde_json::to_string(dialogue)?;
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::fast());
        encoder.write_all(log.as_bytes())?;
        let bytes = encoder.finish()?;
        let title = dialogue
            .turns
            .first()
            .ok_or_else(|| tr("没有已完成的问答。", "No completed conversation turns."))?
            .question
            .chars()
            .take(56)
            .collect::<String>()
            .replace(['\r', '\n'], " ");
        let tx = self
            .0
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let existing: Option<i64> = tx
            .query_row(
                "SELECT id FROM logs WHERE size=?1 AND content=?2",
                params![bytes.len() as i64, bytes],
                |r| r.get(0),
            )
            .optional()?;
        let key = match existing {
            Some(key) => key,
            None => {
                tx.execute(
                    "INSERT INTO logs(size,content) VALUES(?1,?2)",
                    params![bytes.len() as i64, bytes],
                )?;
                tx.last_insert_rowid()
            }
        };
        if let Some(id) = id {
            if tx.execute(
                "UPDATE chats SET dialogue=?1,updated=?2,log_id=?3 WHERE id=?4",
                params![data, now, key, id],
            )? == 0
            {
                return Err(tr(
                    "该会话已从历史移除，请新建对话以保存。",
                    "This session was removed from history. Start a new chat to save it.",
                )
                .into());
            }
            tx.execute(
                "DELETE FROM logs WHERE NOT EXISTS(SELECT 1 FROM chats WHERE log_id=logs.id)",
                [],
            )?;
            tx.commit()?;
            return Ok(id);
        }
        tx.execute(
            "INSERT INTO chats(title,path,provider,model,created,updated,log_id,dialogue)
                    VALUES(?1,?2,?3,?4,?5,?5,?6,?7)",
            params![
                title,
                path.to_string_lossy(),
                provider,
                model,
                now,
                key,
                data
            ],
        )?;
        let id = tx.last_insert_rowid();
        tx.commit()?;
        Ok(id)
    }

    pub fn load(&self, id: i64) -> Result<Saved> {
        let (path,provider,model,text,blob):(String,String,String,String,Vec<u8>)=self.0.query_row(
            "SELECT path,provider,model,dialogue,content FROM chats JOIN logs ON logs.id=chats.log_id WHERE chats.id=?1",
            [id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?)))?;
        let mut log = String::new();
        ZlibDecoder::new(blob.as_slice()).read_to_string(&mut log)?;
        Ok(Saved {
            path,
            provider,
            model,
            log,
            dialogue: serde_json::from_str(&text)?,
        })
    }

    fn list(&self) -> Result<Summary> {
        let mut stmt = self.0.prepare(
            "SELECT id,title,path,model,created,updated FROM chats ORDER BY updated DESC,id DESC",
        )?;
        let entries = stmt
            .query_map([], |r| {
                let path: String = r.get(2)?;
                Ok(Entry {
                    id: r.get(0)?,
                    title: r.get(1)?,
                    filename: path.rsplit(['/', '\\']).next().unwrap_or("").into(),
                    model: r.get(3)?,
                    created: r.get(4)?,
                    updated: r.get(5)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let bytes = self.0.query_row(
            "SELECT page_count*page_size FROM pragma_page_count(),pragma_page_size()",
            [],
            |r| r.get(0),
        )?;
        let logs = self
            .0
            .query_row("SELECT count(*) FROM logs", [], |r| r.get(0))?;
        Ok(Summary {
            entries,
            bytes,
            logs,
        })
    }

    fn rename(&self, id: i64, title: &str) -> Result<()> {
        let title = title.trim();
        if title.is_empty() || title.chars().count() > 100 {
            return Err(tr(
                "标题请输入 1 至 100 个字符。",
                "Title must be between 1 and 100 characters.",
            )
            .into());
        }
        if self
            .0
            .execute("UPDATE chats SET title=?1 WHERE id=?2", params![title, id])?
            == 0
        {
            return Err(tr("找不到该会话。", "Conversation not found.").into());
        }
        Ok(())
    }

    fn delete(&mut self, id: Option<i64>) -> Result<()> {
        let tx = self.0.transaction()?;
        tx.execute("DELETE FROM chats WHERE ?1 IS NULL OR id=?1", [id])?;
        tx.execute(
            "DELETE FROM logs WHERE NOT EXISTS(SELECT 1 FROM chats WHERE log_id=logs.id)",
            [],
        )?;
        tx.commit()?;
        self.0.execute_batch("VACUUM")?;
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "lowercase")]
pub enum Action {
    List,
    Rename { id: i64, title: String },
    Delete { id: i64 },
    Clear,
}

#[tauri::command]
pub async fn manage_history(
    app: tauri::AppHandle,
    request: Action,
) -> std::result::Result<Summary, String> {
    use tauri::Manager;
    tauri::async_runtime::spawn_blocking(move || -> Result<Summary> {
        let mut db = Store::open()?;
        match request {
            Action::List => {}
            Action::Rename { id, title } => db.rename(id, &title)?,
            Action::Delete { id } => {
                db.delete(Some(id))?;
                app.state::<crate::analysis::AnalysisState>()
                    .pause_history(Some(id));
            }
            Action::Clear => {
                db.delete(None)?;
                app.state::<crate::analysis::AnalysisState>()
                    .pause_history(None);
            }
        }
        db.list()
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| {
        tr_owned(
            format!("无法管理本地历史。{e}"),
            format!("Unable to manage local history: {e}"),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_survives_restart_without_source_and_collects_only_unused_logs() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("history.sqlite3");
        let source = tmp.path().join("应用.txt");
        fs::write(&source, "never store the original").unwrap();
        let mut db = Store::connect(&path).unwrap();
        let mut d = Dialogue::default();
        d.turns.push(Turn {
            question: "问题".into(),
            answer: "回答".into(),
            usage: None,
        });
        let log = "uid=[用户_1]\n".repeat(10000);
        let insert = |db: &mut Store| {
            db.save(None, &source, "deepseek", "deepseek-flash", &log, &d)
                .unwrap()
        };
        let a = insert(&mut db);
        let b = insert(&mut db);
        db.rename(a, "游戏登录").unwrap();
        d.counts.total = 120;
        db.save(Some(a), &source, "deepseek", "deepseek-flash", &log, &d)
            .unwrap();
        drop(db);
        fs::remove_file(&source).unwrap();
        let mut db = Store::connect(&path).unwrap();
        let list = db.list().unwrap();
        assert_eq!(list.logs, 1);
        assert!(list
            .entries
            .iter()
            .any(|e| e.id == a && e.title == "游戏登录"));
        assert!(list.bytes < log.len() as i64);
        let saved = db.load(a).unwrap();
        assert_eq!(saved.dialogue.counts.total, 120);
        assert_eq!(saved.log, log);
        db.delete(Some(a)).unwrap();
        assert!(db.load(a).is_err());
        assert!(db
            .save(Some(a), &source, "deepseek", "deepseek-flash", &log, &d)
            .is_err());
        assert_eq!(db.load(b).unwrap().dialogue.turns[0].answer, "回答");
        db.delete(None).unwrap();
        assert_eq!(db.list().unwrap().logs, 0);
        assert!(db.list().unwrap().entries.is_empty());
    }
}
