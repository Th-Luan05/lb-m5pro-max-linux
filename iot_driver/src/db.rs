use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;

/// Thread-safe cache of `sled::Db` instances keyed by `dbPath`.
pub struct DbManager {
    dbs: Mutex<HashMap<String, sled::Db>>,
}

impl DbManager {
    pub fn new() -> Self {
        Self {
            dbs: Mutex::new(HashMap::new()),
        }
    }

    fn open_db(&self, db_path: &str) -> Result<sled::Db, String> {
        let mut map = self.dbs.lock().map_err(|e| format!("db lock error: {e}"))?;
        if let Some(db) = map.get(db_path) {
            return Ok(db.clone());
        }
        if let Some(parent) = Path::new(db_path).parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("failed to create db parent dir: {e}"))?;
            }
        }
        let db = sled::open(db_path).map_err(|e| format!("failed to open sled db: {e}"))?;
        map.insert(db_path.to_string(), db.clone());
        Ok(db)
    }

    pub fn insert(&self, db_path: &str, key: &[u8], value: &[u8]) -> Result<(), String> {
        let db = self.open_db(db_path)?;
        db.insert(key, value)
            .map_err(|e| format!("sled insert error: {e}"))?;
        db.flush().map_err(|e| format!("sled flush error: {e}"))?;
        Ok(())
    }

    pub fn delete(&self, db_path: &str, key: &[u8]) -> Result<(), String> {
        let db = self.open_db(db_path)?;
        db.remove(key)
            .map_err(|e| format!("sled remove error: {e}"))?;
        db.flush().map_err(|e| format!("sled flush error: {e}"))?;
        Ok(())
    }

    pub fn get(&self, db_path: &str, key: &[u8]) -> Result<Vec<u8>, String> {
        let db = self.open_db(db_path)?;
        match db.get(key).map_err(|e| format!("sled get error: {e}"))? {
            Some(v) => Ok(v.to_vec()),
            None => Err("not found".to_string()),
        }
    }

    pub fn get_all_keys(&self, db_path: &str) -> Result<Vec<Vec<u8>>, String> {
        let db = self.open_db(db_path)?;
        let mut keys = Vec::new();
        for item in db.iter() {
            let (k, _) = item.map_err(|e| format!("sled iter error: {e}"))?;
            keys.push(k.to_vec());
        }
        Ok(keys)
    }

    pub fn get_all_values(&self, db_path: &str) -> Result<Vec<Vec<u8>>, String> {
        let db = self.open_db(db_path)?;
        let mut vals = Vec::new();
        for item in db.iter() {
            let (_, v) = item.map_err(|e| format!("sled iter error: {e}"))?;
            vals.push(v.to_vec());
        }
        Ok(vals)
    }
}
